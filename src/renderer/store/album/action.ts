import { deduplicationList, toNewMusicInfo } from '@renderer/utils'
import musicSdk from '@renderer/utils/musicSdk'
import { resolveAlbumAcrossSources } from '@renderer/core/metadataResolver'
import { markRaw, markRawList } from '@common/utils/vueTools'
import { LruCache } from '@renderer/utils/lruCache'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { albumDetailInfo, isVisibleAlbumDetail } from './state'
import type { AlbumDetailInfo } from './state'
import { normalizeSongCount, saveLibraryAlbum, savedAlbums } from '@renderer/store/library'
import router from '@renderer/router'

const cache = new LruCache<string, any>(8)
const trimAlbumDetailListIfOffRoute = () => {
  if (router.currentRoute.value.path === '/album/detail') return
  if (!isVisibleAlbumDetail.value) {
    clearAlbumDetail()
  } else if (albumDetailInfo.list.length) {
    albumDetailInfo.list = []
    albumDetailInfo.explicitIds = new Set()
  }
}
const trimAlbumForeground = () => {
  cache.trim(2)
  trimAlbumDetailListIfOffRoute()
}
const trimAlbumDeepSleep = () => {
  const isDetailActive = router.currentRoute.value.path === '/album/detail'
  cache.trim(isDetailActive ? 1 : 0)
  trimAlbumDetailListIfOffRoute()
}
onWindowDeepSleep(trimAlbumDeepSleep)
onForegroundMemoryTrim(trimAlbumForeground)

/**
 * SDK 原始曲目 → 新版 music info，并顺手把 explicit 曲目的 id 摘出来。
 *
 * 必须在 deduplicationList 之前按下标一一对应地摘：`explicit` 是 SDK 私有字段，
 * toNewMusicInfo 不会带过去，去重又可能改变条数与顺序。
 */
const toListWithExplicit = (rawList: any[]) => {
  const news = rawList.map(m => toNewMusicInfo(m)) as LX.Music.MusicInfoOnline[]
  const explicitIds = new Set<string>()
  news.forEach((info, i) => {
    if (rawList[i]?.explicit) explicitIds.add(info.id)
  })
  return { list: markRawList(deduplicationList(news)), explicitIds }
}

export const setAlbumDetail = (result: AlbumDetailInfo, id: string, page: number) => {
  albumDetailInfo.list = markRaw([...result.list])
  albumDetailInfo.id = id
  albumDetailInfo.source = result.source
  // 源不报真实 total 时伪造一个，让分页器还能翻下一页
  if (page == 1 || (result.total && result.list.length)) albumDetailInfo.total = result.total
  else albumDetailInfo.total = result.limit * page
  albumDetailInfo.limit = result.limit
  albumDetailInfo.page = page
  albumDetailInfo.info = markRaw({ ...result.info })
  albumDetailInfo.explicitIds = markRaw(result.explicitIds ?? new Set())
  if (result.list.length) albumDetailInfo.noItemLabel = ''
  else if (page == 1) albumDetailInfo.noItemLabel = window.i18n.t('no_item')
}

export const clearAlbumDetail = () => {
  albumDetailInfo.list = []
  albumDetailInfo.id = ''
  albumDetailInfo.source = 'kw'
  albumDetailInfo.total = 0
  albumDetailInfo.limit = 30
  albumDetailInfo.page = 1
  albumDetailInfo.key = null
  albumDetailInfo.info = {}
  albumDetailInfo.explicitIds = new Set()
  albumDetailInfo.noItemLabel = ''
}

const syncSavedAlbumSongCountFromDetail = (id: string, source: LX.OnlineSource, result: AlbumDetailInfo) => {
  const albumId = String(id ?? '').trim()
  if (!albumId) return
  const songCount = normalizeSongCount(result.info?.songCount) ??
    normalizeSongCount(result.total) ??
    normalizeSongCount(result.list?.length ?? 0)
  if (songCount == null) return
  const saved = savedAlbums.value.find(album => (
    album.source === source && String(album.albumId ?? '').trim() === albumId
  ))
  if (!saved || normalizeSongCount(saved.songCount) != null) return
  // 静默回写已收藏专辑缺失的曲目数，保留原有全部字段并持久化到 SQLite。
  void saveLibraryAlbum({ ...saved, songCount }).catch(() => {})
}

/**
 * 获取专辑内单页歌曲
 * @param id 专辑id（tx 为 albumMid）
 * @param source 专辑源
 * @param isRefresh 是否跳过缓存
 */
export const getAlbumDetail = async(id: string, source: LX.OnlineSource, page: number, isRefresh = false): Promise<AlbumDetailInfo> => {
  let key = `adetail__${source}__${id}__${page}`
  if (!isRefresh && cache.has(key)) {
    const cached = cache.get(key) as AlbumDetailInfo
    syncSavedAlbumSongCountFromDetail(id, source, cached)
    return cached
  }

  return musicSdk[source]?.album.getAlbumDetail(id, page).then((result: AlbumDetailInfo) => {
    const { list, explicitIds } = toListWithExplicit(result.list)
    result.list = list
    result.explicitIds = explicitIds
    cache.set(key, result)
    syncSavedAlbumSongCountFromDetail(id, source, result)
    return result
  })
}

/**
 * 获取专辑内全部歌曲（播放全部 / 收藏用）
 * @param id 专辑id
 * @param source 专辑源
 * @param isRefresh 是否跳过缓存
 */
export const getAlbumDetailAll = async(id: string, source: LX.OnlineSource, isRefresh = false): Promise<LX.Music.MusicInfoOnline[]> => {
  // eslint-disable-next-line @typescript-eslint/promise-function-async
  const loadData = (id: string, page: number): Promise<AlbumDetailInfo> => {
    let key = `adetail__${source}__${id}__${page}`
    if (isRefresh && cache.has(key)) cache.delete(key)
    return cache.has(key)
      ? Promise.resolve(cache.get(key))
      : musicSdk[source]?.album.getAlbumDetail(id, page).then((result: AlbumDetailInfo) => {
        const { list, explicitIds } = toListWithExplicit(result.list)
        result.list = list
        result.explicitIds = explicitIds
        cache.set(key, result)
        return result
      }) ?? Promise.reject(new Error('source not found' + source))
  }
  // eslint-disable-next-line @typescript-eslint/promise-function-async
  return loadData(id, 1).then((result: AlbumDetailInfo) => {
    if (result.total <= result.limit) return result.list

    let maxPage = Math.ceil(result.total / result.limit)
    // eslint-disable-next-line @typescript-eslint/promise-function-async
    const loadDetail = (loadPage = 2): Promise<AlbumDetailInfo['list']> => {
      return loadPage == maxPage
        ? loadData(id, loadPage).then((result: AlbumDetailInfo) => result.list)
        // eslint-disable-next-line @typescript-eslint/promise-function-async
        : loadData(id, loadPage).then((result1: AlbumDetailInfo) => loadDetail(++loadPage).then((result2: AlbumDetailInfo['list']) => [...result1.list, ...result2]))
    }
    return loadDetail().then(result2 => [...result.list, ...result2])
  }).then((list: AlbumDetailInfo['list']) => deduplicationList(list))
}

/**
 * 获取并设置专辑内单页歌曲（全局统一主线：wy → tx → 原生源）。
 */
export const getAndSetAlbumDetail = async(
  id: string,
  source: LX.Source,
  page: number,
  isRefresh = false,
  meta?: { albumName?: string, singer?: string },
) => {
  const albumName = (meta?.albumName ?? '').trim()
  const singer = (meta?.singer ?? '').trim()
  const key = `adetail__${source}__${id || albumName}__${singer}__${page}`

  if (!isRefresh && albumDetailInfo.key == key && albumDetailInfo.list.length) return

  albumDetailInfo.key = key
  albumDetailInfo.noItemLabel = window.i18n.t('list__loading')

  const excluded: LX.OnlineSource[] = []

  const tryLoad = async(): Promise<void> => {
    const resolved = await resolveAlbumAcrossSources({
      albumName,
      singer,
      hintSource: source,
      hintId: id,
      skipCache: isRefresh,
      excludeSources: excluded,
    })
    if (key != albumDetailInfo.key) return
    if (!resolved) {
      clearAlbumDetail()
      albumDetailInfo.noItemLabel = window.i18n.t('list__load_failed')
      return
    }

    try {
      const result = await getAlbumDetail(resolved.id, resolved.source, page, isRefresh)
      if (key != albumDetailInfo.key) return
      if (!result.list.length && page === 1 && albumName) {
        excluded.push(resolved.source)
        const nextResolved = await resolveAlbumAcrossSources({
          albumName,
          singer,
          hintSource: source,
          hintId: id,
          skipCache: isRefresh,
          excludeSources: excluded,
        })
        if (key != albumDetailInfo.key) return
        if (nextResolved) {
          const fallbackResult = await getAlbumDetail(nextResolved.id, nextResolved.source, page, isRefresh)
          if (key != albumDetailInfo.key) return
          if (fallbackResult.list.length) {
            setAlbumDetail(fallbackResult, nextResolved.id, page)
            return
          }
        }
      }
      setAlbumDetail(result, resolved.id, page)
    } catch (error) {
      if (key != albumDetailInfo.key) return
      if (albumName && !excluded.includes(resolved.source)) {
        excluded.push(resolved.source)
        await tryLoad()
        return
      }
      clearAlbumDetail()
      albumDetailInfo.noItemLabel = window.i18n.t('list__load_failed')
      console.log(error)
      throw error
    }
  }

  return tryLoad()
}

export const setVisibleAlbumDetail = (visible: boolean) => {
  isVisibleAlbumDetail.value = visible
}
