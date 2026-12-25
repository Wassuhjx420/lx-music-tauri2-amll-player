import { deduplicationList, toNewMusicInfo } from '@renderer/utils'
import musicSdk from '@renderer/utils/musicSdk'
import { markRaw, markRawList } from '@common/utils/vueTools'
import { LruCache } from '@renderer/utils/lruCache'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { singerDetailInfo, isVisibleSingerDetail } from './state'
import type { SingerInfo } from './state'
import type { ListInfoItem } from '@renderer/store/songList/state'
import router from '@renderer/router'

// 「热门 50 首」是页面的契约。不能只靠给 SDK 传 limit：
// mg 的搜索结果是嵌套数组，50 个结果组能展开出 90 多首，必须在这里统一截断。
const HOT_SONG_LIMIT = 50

const infoCache = new LruCache<string, SingerInfo>(12)
const songCache = new LruCache<string, LX.Music.MusicInfoOnline[]>(10)
const albumCache = new LruCache<string, { list: ListInfoItem[], total: number, limit: number }>(10)
// 歌手名 → id。music info 里没有歌手 id，每次进页面都要解析一次，
// 缓存住免得同一个歌手反复打搜索接口。
const idCache = new LruCache<string, string>(30)

const trimSingerDetailListIfOffRoute = () => {
  if (router.currentRoute.value.path === '/singer/detail') return
  if (!isVisibleSingerDetail.value) {
    clearSingerDetail()
  } else {
    if (singerDetailInfo.songList.length) singerDetailInfo.songList = []
    if (singerDetailInfo.songExplicitIds.size) singerDetailInfo.songExplicitIds = new Set()
    if (singerDetailInfo.albumInfo.list.length) singerDetailInfo.albumInfo.list = []
  }
}
const trimSingerForeground = () => {
  infoCache.trim(3)
  songCache.trim(2)
  albumCache.trim(2)
  idCache.trim(10)
  trimSingerDetailListIfOffRoute()
}
const trimSingerDeepSleep = () => {
  const keep = router.currentRoute.value.path === '/singer/detail' ? 1 : 0
  infoCache.trim(keep)
  songCache.trim(keep)
  albumCache.trim(keep)
  idCache.trim(5)
  trimSingerDetailListIfOffRoute()
}
onWindowDeepSleep(trimSingerDeepSleep)
onForegroundMemoryTrim(trimSingerForeground)

/**
 * 把歌手名解析成该源的歌手 id。
 *
 * 同名/近名歌手不少（kg 搜「周杰伦」会返回「情敌周杰伦」「十分想见周杰伦」），
 * 所以优先取名字完全相等的那一条，没有完全相等的才退回第一条。
 */
const resolveSingerId = async(source: LX.OnlineSource, name: string): Promise<string> => {
  const cacheKey = `${source}__${name}`
  const cached = idCache.get(cacheKey)
  if (cached != null) return cached

  const result = await musicSdk[source]?.singer?.search(name, 1, 20)
  const list = result?.list ?? []
  const item = list.find((i: ListInfoItem) => i.name == name) ?? list[0]
  if (!item?.id) throw new Error('singer not found')

  idCache.set(cacheKey, String(item.id))
  return String(item.id)
}

export const clearSingerDetail = () => {
  singerDetailInfo.id = ''
  singerDetailInfo.name = ''
  singerDetailInfo.source = 'kw'
  singerDetailInfo.key = null
  singerDetailInfo.info = {}
  singerDetailInfo.songList = []
  singerDetailInfo.songNoItemLabel = ''
  singerDetailInfo.albumInfo.list = []
  singerDetailInfo.albumInfo.total = 0
  singerDetailInfo.albumInfo.page = 1
  singerDetailInfo.albumInfo.key = null
  singerDetailInfo.albumInfo.noItemLabel = ''
}

const getSingerInfo = async(source: LX.OnlineSource, id: string, name: string, isRefresh: boolean): Promise<SingerInfo> => {
  const key = `sginfo__${source}__${id}`
  if (!isRefresh && infoCache.has(key)) return infoCache.get(key)!

  const result = await musicSdk[source]?.singer?.getInfo(id, name)
  const info: SingerInfo = result?.info ?? {}
  infoCache.set(key, info)
  return info
}

const getSingerSongList = async(source: LX.OnlineSource, id: string, name: string, isRefresh: boolean): Promise<LX.Music.MusicInfoOnline[]> => {
  const key = `sgsong__${source}__${id}`
  if (!isRefresh && songCache.has(key)) return songCache.get(key)!

  const result = await musicSdk[source]?.singer?.getSongList(id, 1, HOT_SONG_LIMIT, name)
  const rawList = result?.list ?? []
  // 去重前从 SDK 原始数据截取 explicit 曲目的 id。toNewMusicInfo 不保留 explicit 字段，
  // 必须在它之前截图（和 store/album/action.ts 的 toListWithExplicit 同样的套路）。
  const news = rawList.map((m: any) => toNewMusicInfo(m)) as LX.Music.MusicInfoOnline[]
  const explicitIds = new Set<string>()
  news.forEach((info, i) => {
    if (rawList[i]?.explicit) explicitIds.add(info.id)
  })
  singerDetailInfo.songExplicitIds = explicitIds
  const deduped = deduplicationList(news)
  const list = markRawList(deduped.slice(0, HOT_SONG_LIMIT))
  songCache.set(key, list)
  return list
}

const getSingerAlbumList = async(source: LX.OnlineSource, id: string, name: string, page: number, isRefresh: boolean) => {
  const key = `sgalbum__${source}__${id}__${page}`
  if (!isRefresh && albumCache.has(key)) return albumCache.get(key)!

  const result = await musicSdk[source]?.singer?.getAlbumList(id, page, singerDetailInfo.albumInfo.limit, name)
  const data = {
    list: (result?.list ?? []) as ListInfoItem[],
    total: result?.total ?? 0,
    limit: result?.limit ?? singerDetailInfo.albumInfo.limit,
  }
  albumCache.set(key, data)
  return data
}

/**
 * 拉取并填充歌手页。
 *
 * 三段数据（信息 / 热门歌曲 / 专辑）各自独立落地，任何一段失败都只影响自己那一块。
 * 每段回来先比 key，请求期间用户切走的话直接丢弃这个过期响应。
 */
export const getAndSetSingerDetail = async(source: LX.OnlineSource, name: string, id?: string, isRefresh = false) => {
  const key = `sgdetail__${source}__${id ?? name}`
  if (!isRefresh && singerDetailInfo.key == key && singerDetailInfo.songList.length) return

  singerDetailInfo.key = key
  singerDetailInfo.source = source
  singerDetailInfo.name = name
  singerDetailInfo.id = id ?? ''
  // 上一个歌手的信息必须立刻清掉：从歌手页跳歌手页时新数据要等请求回来，
  // 留着旧的会让头部先闪一下上一个歌手的名字和头像
  singerDetailInfo.info = {}
  singerDetailInfo.songList = []
  singerDetailInfo.songExplicitIds = new Set()
  singerDetailInfo.albumInfo.list = []
  singerDetailInfo.albumInfo.total = 0
  singerDetailInfo.songNoItemLabel = window.i18n.t('list__loading')
  singerDetailInfo.albumInfo.noItemLabel = window.i18n.t('list__loading')
  singerDetailInfo.albumInfo.page = 1

  let singerId = id
  try {
    if (!singerId) singerId = await resolveSingerId(source, name)
    // 只有 id 没有名字时（比如手输 URL），反查一次名字，
    // kw/mg 的近似实现拿它做过滤，没有就没法工作
    if (!name) {
      const info = await getSingerInfo(source, singerId, '', isRefresh)
      if (info.name) singerDetailInfo.name = name = info.name
    }
  } catch (error) {
    if (key != singerDetailInfo.key) return
    singerDetailInfo.songNoItemLabel = window.i18n.t('singer__not_found')
    singerDetailInfo.albumInfo.noItemLabel = window.i18n.t('singer__not_found')
    console.log(error)
    return
  }
  if (key != singerDetailInfo.key) return
  singerDetailInfo.id = singerId

  const tasks = [
    getSingerInfo(source, singerId, name, isRefresh).then(info => {
      if (key != singerDetailInfo.key) return
      singerDetailInfo.info = markRaw({ ...info })
    }).catch((error: any) => {
      // 信息取不到不算致命，两个板块照样能显示
      console.log(error)
    }),

    getSingerSongList(source, singerId, name, isRefresh).then(list => {
      if (key != singerDetailInfo.key) return
      singerDetailInfo.songList = markRaw([...list])
      singerDetailInfo.songNoItemLabel = list.length ? '' : window.i18n.t('no_item')
    }).catch((error: any) => {
      if (key != singerDetailInfo.key) return
      singerDetailInfo.songList = []
      singerDetailInfo.songNoItemLabel = window.i18n.t('list__load_failed')
      console.log(error)
    }),

    setSingerAlbumList(source, singerId, name, 1, isRefresh, key),
  ]

  await Promise.all(tasks)
}

/**
 * 填充专辑板块的某一页。翻页时单独调用，不重新拉信息和歌曲。
 */
export const setSingerAlbumList = async(source: LX.OnlineSource, id: string, name: string, page: number, isRefresh = false, detailKey?: string) => {
  const key = detailKey ?? singerDetailInfo.key
  const albumKey = `sgalbum__${source}__${id}__${page}`
  singerDetailInfo.albumInfo.key = albumKey
  singerDetailInfo.albumInfo.noItemLabel = window.i18n.t('list__loading')

  return getSingerAlbumList(source, id, name, page, isRefresh).then(data => {
    if (key != singerDetailInfo.key || albumKey != singerDetailInfo.albumInfo.key) return
    singerDetailInfo.albumInfo.list = markRaw([...data.list])
    singerDetailInfo.albumInfo.page = page
    singerDetailInfo.albumInfo.limit = data.limit
    // 源不报真实 total 时伪造一个，让分页器还能翻下一页
    if (page == 1 || (data.total && data.list.length)) singerDetailInfo.albumInfo.total = data.total
    else singerDetailInfo.albumInfo.total = data.limit * page
    singerDetailInfo.albumInfo.noItemLabel = data.list.length ? '' : window.i18n.t('no_item')
  }).catch((error: any) => {
    if (key != singerDetailInfo.key || albumKey != singerDetailInfo.albumInfo.key) return
    singerDetailInfo.albumInfo.list = []
    singerDetailInfo.albumInfo.noItemLabel = window.i18n.t('list__load_failed')
    console.log(error)
  })
}

let appendingAlbumKey: string | null = null

/**
 * 横向专辑行翻页到末尾时无感追加下一页，保持已有滚动位置不重置。
 */
export const appendSingerAlbumPage = async(source: LX.OnlineSource, id: string, name: string): Promise<boolean> => {
  const detailKey = singerDetailInfo.key
  if (!detailKey || !id) return false
  const currentCount = singerDetailInfo.albumInfo.list.length
  const total = singerDetailInfo.albumInfo.total
  if (total > 0 && currentCount >= total) return false

  const nextPage = singerDetailInfo.albumInfo.page + 1
  const reqKey = `${detailKey}__p${nextPage}`
  if (appendingAlbumKey === reqKey) return false
  appendingAlbumKey = reqKey

  try {
    const data = await getSingerAlbumList(source, id, name, nextPage, false)
    if (detailKey != singerDetailInfo.key) return false
    const existingIds = new Set(singerDetailInfo.albumInfo.list.map(item => item.id))
    const appended = data.list.filter(item => !existingIds.has(item.id))
    if (!appended.length) {
      singerDetailInfo.albumInfo.total = singerDetailInfo.albumInfo.list.length
      return false
    }
    singerDetailInfo.albumInfo.list = markRaw([...singerDetailInfo.albumInfo.list, ...appended])
    singerDetailInfo.albumInfo.page = nextPage
    singerDetailInfo.albumInfo.limit = data.limit
    if (data.total > 0) {
      singerDetailInfo.albumInfo.total = Math.max(data.total, singerDetailInfo.albumInfo.list.length)
    }
    return true
  } catch (error: any) {
    console.log(error)
    return false
  } finally {
    if (appendingAlbumKey === reqKey) appendingAlbumKey = null
  }
}

export const setVisibleSingerDetail = (visible: boolean) => {
  isVisibleSingerDetail.value = visible
}
