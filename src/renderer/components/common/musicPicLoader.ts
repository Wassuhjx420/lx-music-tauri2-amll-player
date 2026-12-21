import { getPicPath } from '@renderer/core/music'
import { updateListMusics } from '@renderer/store/list/action'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'

/**
 * 列表行封面的解析器。
 *
 * 列表数据里的 meta.picUrl 是懒加载的，首次渲染时基本都是空的，所以每一行都得自己去解析。
 * 一屏十几行同时解析、外加滚动，很容易把请求打爆，因此这里统一做四件事：
 * 内存缓存（含失败的负缓存）、同曲请求去重、并发上限、以及批量写库。
 */

type PicTarget = LX.Music.MusicInfo | LX.Download.ListItem

const MAX_CONCURRENT = 10
const PERSIST_FLUSH_DELAY = 1000
const PERSIST_MAX_BATCH = 100
const MAX_URL_CACHE = 2400
const FOREGROUND_URL_CACHE_KEEP = 1200
const DEEP_SLEEP_URL_CACHE_KEEP = 8
const MAX_DATA_URI_CACHE = 10

// 值为 null 表示解析失败，用作负缓存，避免同一首歌反复重试
const urlPicCache = new Map<string, string | null>()
const dataUriPicCache = new Map<string, string>()
// 同一首歌可能同时出现在多个列表里，用它做请求去重
const pending = new Map<string, Promise<string | null>>()

const touchCacheEntry = <V>(cache: Map<string, V>, key: string, value: V) => {
  cache.delete(key)
  cache.set(key, value)
}

const getPicFromCache = (key: string): string | null | undefined => {
  const dataUriVal = dataUriPicCache.get(key)
  if (dataUriVal !== undefined) {
    touchCacheEntry(dataUriPicCache, key, dataUriVal)
    return dataUriVal
  }
  if (urlPicCache.has(key)) {
    const urlVal = urlPicCache.get(key) ?? null
    touchCacheEntry(urlPicCache, key, urlVal)
    return urlVal
  }
  return undefined
}

const setPicToCache = (key: string, value: string | null) => {
  if (typeof value == 'string' && value.startsWith('data:')) {
    urlPicCache.delete(key)
    touchCacheEntry(dataUriPicCache, key, value)
    while (dataUriPicCache.size > MAX_DATA_URI_CACHE) {
      const oldestKey = dataUriPicCache.keys().next().value
      if (oldestKey === undefined) break
      dataUriPicCache.delete(oldestKey)
    }
    return
  }

  dataUriPicCache.delete(key)
  touchCacheEntry(urlPicCache, key, value)
  while (urlPicCache.size > MAX_URL_CACHE) {
    const oldestKey = urlPicCache.keys().next().value
    if (oldestKey === undefined) break
    urlPicCache.delete(oldestKey)
  }
}

const trimUrlPicCache = (limit: number) => {
  dataUriPicCache.clear()
  while (urlPicCache.size > limit) {
    const oldestKey = urlPicCache.keys().next().value
    if (oldestKey === undefined) break
    urlPicCache.delete(oldestKey)
  }
}

onWindowDeepSleep(() => {
  trimUrlPicCache(DEEP_SLEEP_URL_CACHE_KEEP)
})

onForegroundMemoryTrim(() => {
  trimUrlPicCache(FOREGROUND_URL_CACHE_KEEP)
})

const queue: Array<() => void> = []
let running = 0

/**
 * 列表/卡片缩略图地址转换（仅影响展示，不改写原始 meta.picUrl）。
 * 对支持尺寸裁剪参数的 CDN（网易云 / QQ 音乐 / 酷狗）请求小图以加快下载与解码。
 */
export const toThumbPicUrl = (url: string, size = 150): string => {
  if (!url || !/^https?:\/\//.test(url)) return url
  if (/^https?:\/\/p\d+\.music\.126\.net\//.test(url)) {
    if (/param=\d+y\d+/.test(url)) return url.replace(/param=\d+y\d+/, `param=${size}y${size}`)
    return url.includes('?') ? url : `${url}?param=${size}y${size}`
  }
  if (/^https?:\/\/y\.gtimg\.cn\/music\/photo_new\/T00[12]R\d+x\d+M000/.test(url)) {
    return url.replace(/R\d+x\d+M000/, `R${size}x${size}M000`)
  }
  if (/^https?:\/\/imge\.kugou\.com\/stdmusic\/(?:\{size\}|\d+)\//.test(url)) {
    const bucket = size <= 150 ? '150' : size <= 240 ? '240' : '400'
    return url.replace(/^https?:\/\/imge\.kugou\.com\/stdmusic\/(?:\{size\}|\d+)\//, match => {
      return match.replace(/(?:\{size\}|\d+)\/$/, `${bucket}/`)
    })
  }
  return url
}

const isDownloadItem = (musicInfo: PicTarget): musicInfo is LX.Download.ListItem => 'progress' in musicInfo

export const getPicCacheKey = (musicInfo: PicTarget) => {
  // 下载任务的 id 与歌曲 id 不是一个体系，加前缀防止撞车
  return isDownloadItem(musicInfo) ? `dl_${musicInfo.id}` : musicInfo.id
}

/**
 * 同步取已知的封面链接。
 * 返回 undefined 表示还没解析过，null 表示解析过但失败了。
 */
export const getCachedPic = (musicInfo: PicTarget): string | null | undefined => {
  const key = getPicCacheKey(musicInfo)
  const cached = getPicFromCache(key)
  if (cached !== undefined) return cached
  const url = isDownloadItem(musicInfo)
    ? musicInfo.metadata.musicInfo.meta.picUrl
    : musicInfo.meta.picUrl
  // 空字符串也当作没有：部分音源适配层会给出 '' 而不是 null
  if (!url) return undefined
  return url
}

let pendingWrites: LX.List.ListActionMusicUpdate = []
let flushTimer: number | null = null

const flushWrites = () => {
  flushTimer = null
  if (!pendingWrites.length) return
  const batch = pendingWrites
  pendingWrites = []
  // updateListMusics 本来就收数组，攒一批走一趟 IPC，避免每首歌一次往返 + 一次写库
  void updateListMusics(batch)
}

/**
 * 只持久化在线歌曲的 http(s) 链接。
 *
 * 本地歌曲的封面是最大约 400KB 的 base64 data URI，或者 os.tmpdir() 下的临时文件路径
 * （见 src/renderer/worker/main/music.ts 的 getMusicFilePic）。前者写进 SQLite 会把库撑爆，
 * 后者重启即失效，两种都不该落库。
 */
const persist = (musicInfo: PicTarget, listId: string, url: string) => {
  if (isDownloadItem(musicInfo)) return
  if (musicInfo.source == 'local') return
  if (!/^https?:\/\//.test(url)) return

  musicInfo.meta.picUrl = url
  pendingWrites.push({ id: listId, musicInfo })

  if (pendingWrites.length >= PERSIST_MAX_BATCH) {
    if (flushTimer != null) clearTimeout(flushTimer)
    flushWrites()
    return
  }
  flushTimer ??= window.setTimeout(flushWrites, PERSIST_FLUSH_DELAY)
}

const resolvePic = async(musicInfo: PicTarget): Promise<string | null> => {
  if (!isDownloadItem(musicInfo) && musicInfo.source == 'local') {
    // 本地歌曲在列表里只读文件内嵌封面 + 已缓存的链接。
    // 不走 getPicPath 的本地分支：那条路在没有内嵌封面时会发起一次跨平台换源搜索，
    // 一屏十几行同时触发代价太大。播放器在真正播放某首歌时仍然走完整路径。
    const pic = await window.lx.worker.main.getMusicFilePic(musicInfo.meta.filePath)
    return pic || musicInfo.meta.picUrl || null
  }
  return getPicPath({ musicInfo }).then(url => url || null)
}

const drain = () => {
  while (running < MAX_CONCURRENT) {
    // 后进先出：滚动时最后入队的行才是当前屏幕上的行，优先服务它们
    const run = queue.pop()
    if (!run) return
    running++
    run()
  }
}

/**
 * 解析一首歌的封面。同一首歌重复调用只会真正解析一次。
 *
 * 传了 listId 才会把结果写回列表（并落库），所以搜索结果、在线歌单这类非用户列表
 * 不要传——它们只吃内存缓存。
 */
export const loadPic = async(musicInfo: PicTarget, listId?: string | null): Promise<string | null> => {
  const key = getPicCacheKey(musicInfo)
  const cached = getPicFromCache(key)
  if (cached !== undefined) return cached
  const inflight = pending.get(key)
  if (inflight) return inflight

  const task = new Promise<string | null>(resolve => {
    queue.push(() => {
      resolvePic(musicInfo).then(pic => {
        setPicToCache(key, pic)
        if (pic && !isDownloadItem(musicInfo) && musicInfo.source != 'local' && /^https?:\/\//.test(pic)) {
          // 线上列表未传 listId 时也写回内存字段，避免虚拟列表滚出卸载后再因缓存淘汰重新请求
          musicInfo.meta.picUrl = pic
          if (listId) persist(musicInfo, listId, pic)
        }
        resolve(pic)
      }).catch(() => {
        setPicToCache(key, null)
        resolve(null)
      }).finally(() => {
        pending.delete(key)
        running--
        drain()
      })
    })
  })
  pending.set(key, task)
  drain()
  return task
}
