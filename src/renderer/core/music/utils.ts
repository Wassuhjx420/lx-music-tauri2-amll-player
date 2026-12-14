import { qualityList } from '@renderer/store'
import { assertApiSupport } from '@renderer/store/utils'
import musicSdk from '@renderer/utils/musicSdk'
import {
  // getOtherSource as getOtherSourceFromStore,
  // saveOtherSource as saveOtherSourceFromStore,
  getMusicUrl as getStoreMusicUrl,
  getPlayerLyric as getStoreLyric,
} from '@renderer/utils/ipc'
import { appSetting } from '@renderer/store/setting'
import { langS2T, toNewMusicInfo, toOldMusicInfo } from '@renderer/utils'
import { requestMsg } from '@renderer/utils/message'
import { apis } from '@renderer/utils/musicSdk/api-source'
import {
  getAutomaticLyric,
  getLyricQueryFromMusicInfo,
  hasWordSyncedLyric,
  hasLineSyncedLyric,
  hasAnyLyric,
  hasLyricTranslation,
  lyricProviderPriority,
  getLyricQualityTier,
  isLyricBetter,
} from './lyricProvider'
import { removeLrcDisplayMetadata } from './lyricMetadata'
import { LruCache } from '@renderer/utils/lruCache'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'


const getOtherSourcePromises = new Map()
const otherSourceCache = new LruCache<string, LX.Music.MusicInfoOnline[]>(8)
onForegroundMemoryTrim(() => {
  otherSourceCache.trim(3)
})
onWindowDeepSleep(() => {
  otherSourceCache.clear()
})
export const existTimeExp = /\[\d{1,2}:.*\d{1,4}\]/

export {
  hasWordSyncedLyric,
  hasLineSyncedLyric,
  hasAnyLyric,
  hasLyricTranslation,
  getLyricQualityTier,
  isLyricBetter,
}

export const hasPlayableLyric = (lyricInfo?: Partial<LX.Player.LyricInfo> | null) => {
  return hasAnyLyric(lyricInfo)
}

export const getOtherSource = async(musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, isRefresh = false): Promise<LX.Music.MusicInfoOnline[]> => {
  // if (!isRefresh && musicInfo.id) {
  //   const cachedInfo = await getOtherSourceFromStore(musicInfo.id)
  //   if (cachedInfo.length) return cachedInfo
  // }
  let key: string
  let searchMusicInfo: {
    name: string
    singer: string
    source: string
    albumName: string
    interval: string
  }
  if ('progress' in musicInfo) {
    key = `local_${musicInfo.id}`
    searchMusicInfo = {
      name: musicInfo.metadata.musicInfo.name,
      singer: musicInfo.metadata.musicInfo.singer,
      source: musicInfo.metadata.musicInfo.source,
      albumName: musicInfo.metadata.musicInfo.meta.albumName,
      interval: musicInfo.metadata.musicInfo.interval ?? '',
    }
  } else {
    key = `${musicInfo.source}_${musicInfo.id}`
    searchMusicInfo = {
      name: musicInfo.name,
      singer: musicInfo.singer,
      source: musicInfo.source,
      albumName: musicInfo.meta.albumName,
      interval: musicInfo.interval ?? '',
    }
  }
  if (isRefresh) otherSourceCache.delete(key)
  else if (otherSourceCache.has(key)) return otherSourceCache.get(key)!
  if (getOtherSourcePromises.has(key)) return getOtherSourcePromises.get(key)

  const promise = new Promise<LX.Music.MusicInfoOnline[]>((resolve, reject) => {
    let timeout: null | NodeJS.Timeout = setTimeout(() => {
      timeout = null
      reject(new Error('find music timeout'))
    }, 15_000)
    musicSdk.findMusic(searchMusicInfo).then((otherSource) => {
      const source = otherSource.map(toNewMusicInfo) as LX.Music.MusicInfoOnline[]
      otherSourceCache.set(key, source)
      resolve(source)
    }).catch(reject).finally(() => {
      if (timeout) clearTimeout(timeout)
    })
  }).then((otherSource) => {
    // if (otherSource.length) void saveOtherSourceFromStore(musicInfo.id, otherSource)
    return otherSource
  }).finally(() => {
    if (getOtherSourcePromises.has(key)) getOtherSourcePromises.delete(key)
  })
  getOtherSourcePromises.set(key, promise)
  return promise
}


interface LyricInfoInput extends Partial<LX.Music.LyricInfo> {
  rawlrcInfo?: Partial<LX.Music.LyricInfo> | null
  isOverride?: boolean
}

const toMusicLyricInfo = (info: Partial<LX.Music.LyricInfo>): LX.Music.LyricInfo => ({
  lyric: info.lyric ?? '',
  tlyric: info.tlyric ?? '',
  rlyric: info.rlyric ?? '',
  lxlyric: info.lxlyric ?? '',
  ttml: info.ttml ?? null,
  provider: info.provider,
})

const removeNonAppleDisplayMetadata = (lyricInfo: LX.Music.LyricInfo): LX.Music.LyricInfo => ({
  ...lyricInfo,
  lyric: removeLrcDisplayMetadata(lyricInfo.lyric) ?? '',
  tlyric: removeLrcDisplayMetadata(lyricInfo.tlyric) ?? '',
  rlyric: removeLrcDisplayMetadata(lyricInfo.rlyric) ?? '',
  lxlyric: removeLrcDisplayMetadata(lyricInfo.lxlyric) ?? '',
})

const convertLyricInfoToTraditional = async(lyricInfo: LX.Music.LyricInfo): Promise<LX.Music.LyricInfo> => {
  const [lyric, tlyric, rlyric, lxlyric] = await Promise.all([
    lyricInfo.lyric ? langS2T(lyricInfo.lyric) : Promise.resolve(lyricInfo.lyric ?? ''),
    lyricInfo.tlyric ? langS2T(lyricInfo.tlyric) : Promise.resolve(lyricInfo.tlyric ?? ''),
    lyricInfo.rlyric ? langS2T(lyricInfo.rlyric) : Promise.resolve(lyricInfo.rlyric ?? ''),
    lyricInfo.lxlyric ? langS2T(lyricInfo.lxlyric) : Promise.resolve(lyricInfo.lxlyric ?? ''),
  ])

  return {
    ...lyricInfo,
    lyric,
    tlyric,
    rlyric,
    lxlyric,
  }
}

export const buildLyricInfo = async(input: LyricInfoInput): Promise<LX.Player.LyricInfo> => {
  let lyricInfo = toMusicLyricInfo(input)
  const isOverride = input.isOverride ?? false
  const hasSeparateRaw = Boolean(
    input.rawlrcInfo &&
    (Boolean(input.rawlrcInfo.lyric) || Boolean(input.rawlrcInfo.tlyric) || Boolean(input.rawlrcInfo.rlyric) || Boolean(input.rawlrcInfo.lxlyric) || Boolean(input.rawlrcInfo.ttml)),
  )
  let rawlrcInfo: LX.Music.LyricInfo | null = (isOverride || hasSeparateRaw)
    ? (input.rawlrcInfo ? toMusicLyricInfo(input.rawlrcInfo) : { ...lyricInfo })
    : null
  const hasTtml = Boolean(lyricInfo.ttml?.trim())
  const rawHasTtml = Boolean(rawlrcInfo?.ttml?.trim())

  // Apple lyrics stay as their original TTML. All other LRC sources get a
  // display-only cleanup pass so header credits do not become lyric lines.
  if (!hasTtml && lyricInfo.provider != 'apple') {
    lyricInfo = removeNonAppleDisplayMetadata(lyricInfo)
  }
  if (rawlrcInfo && !rawHasTtml && rawlrcInfo.provider != 'apple') {
    rawlrcInfo = removeNonAppleDisplayMetadata(rawlrcInfo)
  }

  const emptyRawInfo: LX.Music.LyricInfo = { lyric: '', provider: lyricInfo.provider }

  // TTML contains XML structure and timed spans. Never run it through text conversion.
  if (!appSetting['player.isS2t'] || hasTtml) {
    return {
      ...lyricInfo,
      ttml: lyricInfo.ttml ?? null,
      rawlrcInfo: rawlrcInfo
        ? {
            ...rawlrcInfo,
            ttml: rawlrcInfo.ttml ?? null,
          }
        : emptyRawInfo,
      isOverride,
    }
  }

  const [convertedLyricInfo, convertedRawLyricInfo] = await Promise.all([
    convertLyricInfoToTraditional(lyricInfo),
    rawlrcInfo ? (rawHasTtml ? Promise.resolve(rawlrcInfo) : convertLyricInfoToTraditional(rawlrcInfo)) : Promise.resolve(null),
  ])

  return {
    ...convertedLyricInfo,
    ttml: null,
    rawlrcInfo: convertedRawLyricInfo ?? emptyRawInfo,
    isOverride,
  }
}

export const getCachedLyricInfo = async(musicInfo: LX.Music.MusicInfo): Promise<LX.Player.LyricInfo | null> => {
  const lrcInfo = await getStoreLyric(musicInfo)
  return hasAnyLyric(lrcInfo) ? lrcInfo : null
}

export const getOnlineOtherSourceMusicUrlByLocal = async(musicInfo: LX.Music.MusicInfoLocal, isRefresh: boolean): Promise<{
  url: string
  quality: LX.Quality
  isFromCache: boolean
}> => {
  if (!await window.lx.apiInitPromise[0]) throw new Error('source init failed')

  const quality = '128k'

  const cachedUrl = await getStoreMusicUrl(musicInfo, quality)
  if (cachedUrl && !isRefresh) return { url: cachedUrl, quality, isFromCache: true }

  let reqPromise
  try {
    reqPromise = apis('local').getMusicUrl(toOldMusicInfo(musicInfo), null).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }

  return reqPromise.then(({ url }: { url: string }) => {
    return { url, quality, isFromCache: false }
  })
}

export const getOnlineOtherSourceLyricByLocal = async(musicInfo: LX.Music.MusicInfoLocal, isRefresh: boolean): Promise<{
  lyricInfo: LX.Music.LyricInfo
  isFromCache: boolean
}> => {
  if (!await window.lx.apiInitPromise[0]) throw new Error('source init failed')

  const lyricInfo = await getCachedLyricInfo(musicInfo)
  if (lyricInfo && !isRefresh) return { lyricInfo, isFromCache: true }

  let reqPromise
  try {
    reqPromise = apis('local').getLyric(toOldMusicInfo(musicInfo)).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }

  return reqPromise.then((lyricInfo: LX.Music.LyricInfo) => {
    return { lyricInfo, isFromCache: false }
  })
}

export const getOnlineOtherSourcePicByLocal = async(musicInfo: LX.Music.MusicInfoLocal): Promise<{
  url: string
}> => {
  if (!await window.lx.apiInitPromise[0]) throw new Error('source init failed')

  let reqPromise
  try {
    reqPromise = apis('local').getPic(toOldMusicInfo(musicInfo)).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }

  return reqPromise.then((url: string) => {
    return { url }
  })
}

export const TRY_QUALITYS_LIST = ['flac24bit', 'flac', '320k'] as const
type TryQualityType = typeof TRY_QUALITYS_LIST[number]
export const getPlayQuality = (highQuality: LX.Quality, musicInfo: LX.Music.MusicInfoOnline): LX.Quality => {
  let type: LX.Quality = '128k'
  if (TRY_QUALITYS_LIST.includes(highQuality as TryQualityType)) {
    let list = qualityList.value[musicInfo.source]

    let t = TRY_QUALITYS_LIST
      .slice(TRY_QUALITYS_LIST.indexOf(highQuality as TryQualityType))
      .find(q => musicInfo.meta._qualitys[q] && list?.includes(q))

    if (t) type = t
  }
  return type
}

export const getOnlineOtherSourceMusicUrl = async({ musicInfos, quality, onToggleSource, isRefresh, retryedSource = [] }: {
  musicInfos: LX.Music.MusicInfoOnline[]
  quality?: LX.Quality
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  isRefresh: boolean
  retryedSource?: LX.OnlineSource[]
}): Promise<{
  url: string
  musicInfo: LX.Music.MusicInfoOnline
  quality: LX.Quality
  isFromCache: boolean
}> => {
  if (!await window.lx.apiInitPromise[0]) throw new Error('source init failed')

  let musicInfo: LX.Music.MusicInfoOnline | null = null
  let itemQuality: LX.Quality | null = null
  // eslint-disable-next-line no-cond-assign
  while (musicInfo = (musicInfos.shift()!)) {
    if (retryedSource.includes(musicInfo.source)) continue
    retryedSource.push(musicInfo.source)
    if (!assertApiSupport(musicInfo.source)) continue
    itemQuality = quality ?? getPlayQuality(appSetting['player.playQuality'], musicInfo)
    if (!musicInfo.meta._qualitys[itemQuality]) continue

    console.log('try toggle to: ', musicInfo.source, musicInfo.name, musicInfo.singer, musicInfo.interval)
    onToggleSource(musicInfo)
    break
  }
  if (!musicInfo || !itemQuality) throw new Error(window.i18n.t('toggle_source_failed'))

  const cachedUrl = await getStoreMusicUrl(musicInfo, itemQuality)
  if (cachedUrl && !isRefresh) return { url: cachedUrl, musicInfo, quality: itemQuality, isFromCache: true }

  let reqPromise
  try {
    reqPromise = musicSdk[musicInfo.source].getMusicUrl(toOldMusicInfo(musicInfo), itemQuality).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }
  // retryedSource.includes(musicInfo.source)
  // eslint-disable-next-line @typescript-eslint/promise-function-async
  return reqPromise.then(({ url, type }: { url: string, type: LX.Quality }) => {
    return { musicInfo, url, quality: type, isFromCache: false }
    // eslint-disable-next-line @typescript-eslint/promise-function-async
  }).catch((err: any) => {
    if (err.message == requestMsg.tooManyRequests) throw err
    console.log(err)
    return getOnlineOtherSourceMusicUrl({ musicInfos, quality, onToggleSource, isRefresh, retryedSource })
  })
}

/**
 * 获取在线音乐URL
 */
export const handleGetOnlineMusicUrl = async({ musicInfo, quality, onToggleSource, isRefresh, allowToggleSource }: {
  musicInfo: LX.Music.MusicInfoOnline
  quality?: LX.Quality
  isRefresh: boolean
  allowToggleSource: boolean
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
}): Promise<{
  url: string
  musicInfo: LX.Music.MusicInfoOnline
  quality: LX.Quality
  isFromCache: boolean
}> => {
  if (!await window.lx.apiInitPromise[0]) throw new Error('source init failed')
  // console.log(musicInfo.source)
  const targetQuality = quality ?? getPlayQuality(appSetting['player.playQuality'], musicInfo)

  let reqPromise
  try {
    reqPromise = musicSdk[musicInfo.source].getMusicUrl(toOldMusicInfo(musicInfo), targetQuality).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }
  return reqPromise.then(({ url, type }: { url: string, type: LX.Quality }) => {
    return { musicInfo, url, quality: type, isFromCache: false }
  }).catch(async(err: any) => {
    console.log(err)
    if (!allowToggleSource || err.message == requestMsg.tooManyRequests) throw err
    onToggleSource()
    // eslint-disable-next-line @typescript-eslint/promise-function-async
    return getOtherSource(musicInfo).then(otherSource => {
      console.log('find otherSource', otherSource)
      if (otherSource.length) {
        return getOnlineOtherSourceMusicUrl({
          musicInfos: [...otherSource],
          onToggleSource,
          quality,
          isRefresh,
          retryedSource: [musicInfo.source],
        })
      }
      throw err
    })
  })
}


export const getOnlineOtherSourcePicUrl = async({ musicInfos, onToggleSource, isRefresh, retryedSource = [] }: {
  musicInfos: LX.Music.MusicInfoOnline[]
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  isRefresh: boolean
  retryedSource?: LX.OnlineSource[]
}): Promise<{
  url: string
  musicInfo: LX.Music.MusicInfoOnline
  isFromCache: boolean
}> => {
  let musicInfo: LX.Music.MusicInfoOnline | null = null
  // eslint-disable-next-line no-cond-assign
  while (musicInfo = (musicInfos.shift()!)) {
    if (retryedSource.includes(musicInfo.source)) continue
    retryedSource.push(musicInfo.source)
    // if (!assertApiSupport(musicInfo.source)) continue
    console.log('try toggle to: ', musicInfo.source, musicInfo.name, musicInfo.singer, musicInfo.interval)
    onToggleSource(musicInfo)
    break
  }
  if (!musicInfo) throw new Error(window.i18n.t('toggle_source_failed'))

  if (musicInfo.meta.picUrl && !isRefresh) return { musicInfo, url: musicInfo.meta.picUrl, isFromCache: true }

  let reqPromise
  try {
    reqPromise = musicSdk[musicInfo.source].getPic(toOldMusicInfo(musicInfo))
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }
  // retryedSource.includes(musicInfo.source)
  return reqPromise.then((url: string) => {
    return { musicInfo, url, isFromCache: false }
    // eslint-disable-next-line @typescript-eslint/promise-function-async
  }).catch((err: any) => {
    console.log(err)
    return getOnlineOtherSourcePicUrl({ musicInfos, onToggleSource, isRefresh, retryedSource })
  })
}

/**
 * 获取在线歌曲封面
 */
export const handleGetOnlinePicUrl = async({ musicInfo, isRefresh, onToggleSource, allowToggleSource }: {
  musicInfo: LX.Music.MusicInfoOnline
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  isRefresh: boolean
  allowToggleSource: boolean
}): Promise<{
  url: string
  musicInfo: LX.Music.MusicInfoOnline
  isFromCache: boolean
}> => {
  // console.log(musicInfo.source)
  let reqPromise
  try {
    reqPromise = musicSdk[musicInfo.source].getPic(toOldMusicInfo(musicInfo))
  } catch (err) {
    reqPromise = Promise.reject(err)
  }
  return reqPromise.then((url: string) => {
    return { musicInfo, url, isFromCache: false }
  }).catch(async(err: any) => {
    console.log(err)
    if (!allowToggleSource) throw err
    onToggleSource()
    // eslint-disable-next-line @typescript-eslint/promise-function-async
    return getOtherSource(musicInfo).then(otherSource => {
      console.log('find otherSource', otherSource)
      if (otherSource.length) {
        return getOnlineOtherSourcePicUrl({
          musicInfos: [...otherSource],
          onToggleSource,
          isRefresh,
          retryedSource: [musicInfo.source],
        })
      }
      throw err
    })
  })
}


export const getOnlineOtherSourceLyricInfo = async({ musicInfos, onToggleSource, isRefresh, retryedSource = [] }: {
  musicInfos: LX.Music.MusicInfoOnline[]
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  isRefresh: boolean
  retryedSource?: LX.OnlineSource[]
}): Promise<{
  lyricInfo: LX.Music.LyricInfo | LX.Player.LyricInfo
  musicInfo: LX.Music.MusicInfoOnline
  isFromCache: boolean
}> => {
  let musicInfo: LX.Music.MusicInfoOnline | null = null
  // eslint-disable-next-line no-cond-assign
  while (musicInfo = (musicInfos.shift()!)) {
    if (retryedSource.includes(musicInfo.source)) continue
    retryedSource.push(musicInfo.source)
    // if (!assertApiSupport(musicInfo.source)) continue
    console.log('try toggle to: ', musicInfo.source, musicInfo.name, musicInfo.singer, musicInfo.interval)
    onToggleSource(musicInfo)
    break
  }
  if (!musicInfo) throw new Error(window.i18n.t('toggle_source_failed'))

  if (!isRefresh) {
    const lyricInfo = await getCachedLyricInfo(musicInfo)
    if (lyricInfo) return { musicInfo, lyricInfo, isFromCache: true }
  }

  let reqPromise
  try {
    // TODO: remove any type
    reqPromise = (musicSdk[musicInfo.source].getLyric(toOldMusicInfo(musicInfo)) as any).promise
  } catch (err: any) {
    reqPromise = Promise.reject(err)
  }
  // retryedSource.includes(musicInfo.source)
  // eslint-disable-next-line @typescript-eslint/promise-function-async
  return reqPromise.then((lyricInfo: LX.Music.LyricInfo) => {
    return hasPlayableLyric(lyricInfo) ? {
      lyricInfo,
      musicInfo,
      isFromCache: false,
    } : Promise.reject(new Error('failed'))
    // eslint-disable-next-line @typescript-eslint/promise-function-async
  }).catch((err: any) => {
    console.log(err)
    return getOnlineOtherSourceLyricInfo({ musicInfos, onToggleSource, isRefresh, retryedSource })
  })
}

/**
 * 获取在线歌词信息
 */
const automaticLyricProviderIds = ['amll', 'apple', 'tx', 'wy', 'kg', 'kw', 'mg'] as const
const wordLyricProviderIds: ReadonlyArray<typeof automaticLyricProviderIds[number]> = ['amll', 'apple', 'tx', 'wy']

export const getPrioritizedLyricInfo = async({ musicInfo, isRefresh, onProgressiveLyric }: {
  musicInfo: LX.Music.MusicInfo
  isRefresh: boolean
  onProgressiveLyric?: (lyricInfo: LX.Music.LyricInfo) => void
}): Promise<{
  lyricInfo: LX.Music.LyricInfo | LX.Player.LyricInfo
  isFromCache: boolean
}> => {
  const cachedLyric = await getCachedLyricInfo(musicInfo)
  if (cachedLyric?.isOverride) return { lyricInfo: cachedLyric, isFromCache: true }

  const cachedTier = getLyricQualityTier(cachedLyric)
  const cachedProvider = cachedLyric?.provider ?? 'legacy'
  const cachedPriority = lyricProviderPriority.indexOf(cachedProvider)
  const cachedHasTrans = hasLyricTranslation(cachedLyric)

  // If cached lyric already has word timing and translation, return it immediately when not refreshing.
  if (!isRefresh && cachedLyric && cachedTier == 3 && cachedHasTrans) {
    return { lyricInfo: cachedLyric, isFromCache: true }
  }

  let providersToTry: Array<typeof automaticLyricProviderIds[number]>
  if (isRefresh || cachedTier <= 1 || !cachedHasTrans) {
    // When refreshing, when the cached lyric has NO timestamps (untimed),
    // or when the cached lyric LACKS translation, try all providers to find a complete lyric with translation.
    providersToTry = [...automaticLyricProviderIds]
  } else if (cachedTier == 3) {
    // Cached has word timing (e.g. from apple or tx). Only higher providers can beat it.
    providersToTry = automaticLyricProviderIds.filter(provider => {
      return lyricProviderPriority.indexOf(provider) < cachedPriority && wordLyricProviderIds.includes(provider)
    })
  } else {
    // Cached has line timing (tier 2).
    // Candidates that can beat it:
    // 1) Any higher-priority provider
    // 2) Any provider that could provide word timing (wordLyricProviderIds)
    providersToTry = automaticLyricProviderIds.filter(provider => {
      return lyricProviderPriority.indexOf(provider) < cachedPriority ||
        (provider != cachedProvider && wordLyricProviderIds.includes(provider))
    })
  }

  if (!providersToTry.length) {
    if (cachedLyric && cachedTier > 0) return { lyricInfo: cachedLyric, isFromCache: true }
    providersToTry = [...automaticLyricProviderIds]
  }

  const lyricInfo = await getAutomaticLyric(getLyricQueryFromMusicInfo(musicInfo), providersToTry, onProgressiveLyric)
  if (lyricInfo && (!cachedLyric || isLyricBetter(lyricInfo, cachedLyric))) {
    return { lyricInfo, isFromCache: false }
  }
  if (cachedLyric && cachedTier > 0) {
    return { lyricInfo: cachedLyric, isFromCache: true }
  }
  if (lyricInfo) {
    return { lyricInfo, isFromCache: false }
  }
  throw new Error('failed to get lyric from every provider')
}

export const handleGetOnlineLyricInfo = async({ musicInfo, onToggleSource, isRefresh, allowToggleSource, onProgressiveLyric }: {
  musicInfo: LX.Music.MusicInfoOnline
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  isRefresh: boolean
  allowToggleSource: boolean
  onProgressiveLyric?: (lyricInfo: LX.Music.LyricInfo) => void
}): Promise<{
  musicInfo: LX.Music.MusicInfoOnline
  lyricInfo: LX.Music.LyricInfo | LX.Player.LyricInfo
  isFromCache: boolean
}> => {
  void onToggleSource
  void allowToggleSource
  return getPrioritizedLyricInfo({ musicInfo, isRefresh, onProgressiveLyric }).then(result => ({
    musicInfo,
    ...result,
  }))
}
