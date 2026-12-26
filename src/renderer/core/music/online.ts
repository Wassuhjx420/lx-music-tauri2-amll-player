import { updateListMusics } from '@renderer/store/list/action'
import { appSetting } from '@renderer/store/setting'
import {
  saveLyric,
  saveMusicUrl,
  getMusicUrl as getStoreMusicUrl,
  registerLyricRamCacheInvalidator,
} from '@renderer/utils/ipc'
import {
  buildLyricInfo,
  getPlayQuality,
  handleGetOnlineLyricInfo,
  handleGetOnlineMusicUrl,
  handleGetOnlinePicUrl,
  getCachedLyricInfo,
} from './utils'
import {
  getAutomaticLyric,
  getLyricQualityTier,
  getLyricQueryFromMusicInfo,
  getLyricRank,
  getProviderMaxRank,
  hasAnyLyric,
  hasLyricTranslation,
  hasWordSyncedLyric,
  isAppleMusicConfigured,
  isLyricBetter,
  searchableProviderIds,
  type SearchableProviderId,
} from './lyricProvider'
import { LruCache } from '@renderer/utils/lruCache'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'

const builtLyricRamCache = new LruCache<string, LX.Player.LyricInfo>(8)
const inFlightLyricPromises = new Map<string, Promise<LX.Player.LyricInfo>>()
const inFlightPrefetchPromises = new Map<string, Promise<void>>()
// Per-track set of higher-priority providers that already returned no lyric
// during this session, so we do not keep silently retrying them.
const checkedUpgradeProviders = new Map<string, Set<string>>()
const MAX_CHECKED_UPGRADE_KEYS = 200
const TRIM_CHECKED_UPGRADE_KEYS = 100
onForegroundMemoryTrim(() => {
  builtLyricRamCache.trim(4)
  while (checkedUpgradeProviders.size > TRIM_CHECKED_UPGRADE_KEYS) {
    const oldestKey = checkedUpgradeProviders.keys().next().value
    if (oldestKey === undefined) break
    checkedUpgradeProviders.delete(oldestKey)
  }
})
onWindowDeepSleep(() => {
  builtLyricRamCache.clear()
  inFlightLyricPromises.clear()
  inFlightPrefetchPromises.clear()
  checkedUpgradeProviders.clear()
})

export const invalidateBuiltLyricRamCache = (musicInfo?: { source: string, id: string }) => {
  if (musicInfo) {
    const key = `${musicInfo.source}:${musicInfo.id}`
    builtLyricRamCache.delete(key)
    checkedUpgradeProviders.delete(key)
  } else {
    builtLyricRamCache.clear()
    checkedUpgradeProviders.clear()
  }
}
registerLyricRamCacheInvalidator(invalidateBuiltLyricRamCache)

/* export const setMusicUrl = ({ musicInfo, type, url }: {
  musicInfo: LX.Music.MusicInfo
  type: LX.Quality
  url: string
}) => {
  saveMusicUrl(musicInfo, type, url)
}

export const setPic = (datas: {
  listId: string
  musicInfo: LX.Music.MusicInfo
  url: string
}) => {
  datas.musicInfo.img = datas.url
  updateMusicInfo({
    listId: datas.listId,
    id: datas.musicInfo.songmid,
    data: { img: datas.url },
    musicInfo: datas.musicInfo,
  })
}
 */


export const getMusicUrl = async({ musicInfo, quality, isRefresh, allowToggleSource = true, onToggleSource = () => {} }: {
  musicInfo: LX.Music.MusicInfoOnline
  quality?: LX.Quality
  isRefresh: boolean
  allowToggleSource?: boolean
  onToggleSource?: (musicInfo?: LX.Music.MusicInfoOnline) => void
}): Promise<string> => {
  // if (!musicInfo._types[type]) {
  //   // 兼容旧版酷我源搜索列表过滤128k音质的bug
  //   if (!(musicInfo.source == 'kw' && type == '128k')) throw new Error('该歌曲没有可播放的音频')

  //   // return Promise.reject(new Error('该歌曲没有可播放的音频'))
  // }
  const targetQuality = quality ?? getPlayQuality(appSetting['player.playQuality'], musicInfo)
  const cachedUrl = await getStoreMusicUrl(musicInfo, targetQuality)
  if (cachedUrl && !isRefresh) return cachedUrl

  return handleGetOnlineMusicUrl({ musicInfo, quality, onToggleSource, isRefresh, allowToggleSource }).then(({ url, quality: targetQuality, musicInfo: targetMusicInfo, isFromCache }) => {
    if (targetMusicInfo.id != musicInfo.id && !isFromCache) void saveMusicUrl(targetMusicInfo, targetQuality, url)
    void saveMusicUrl(musicInfo, targetQuality, url)
    return url
  })
}

export const getPicUrl = async({ musicInfo, listId, isRefresh, allowToggleSource = true, onToggleSource = () => {} }: {
  musicInfo: LX.Music.MusicInfoOnline
  listId?: string | null
  isRefresh: boolean
  allowToggleSource?: boolean
  onToggleSource?: (musicInfo?: LX.Music.MusicInfoOnline) => void
}): Promise<string> => {
  if (musicInfo.meta.picUrl && !isRefresh) return musicInfo.meta.picUrl
  return handleGetOnlinePicUrl({ musicInfo, onToggleSource, isRefresh, allowToggleSource }).then(({ url, musicInfo: targetMusicInfo, isFromCache }) => {
    // picRequest = null
    if (listId) {
      musicInfo.meta.picUrl = url
      void updateListMusics([{ id: listId, musicInfo }])
    }
    // savePic({ musicInfo, url, listId })
    return url
  })
}
const pickCachedLyric = (
  ramHit: LX.Player.LyricInfo | null,
  storedLyric: LX.Player.LyricInfo | null,
): LX.Player.LyricInfo | null => {
  if (!ramHit) return storedLyric
  if (!storedLyric) return ramHit
  return getLyricRank(storedLyric) > getLyricRank(ramHit)
    ? storedLyric
    : ramHit
}

const TRANSLATION_ENRICH_PROVIDERS: SearchableProviderId[] = ['amll', 'apple', 'tx', 'wy']

const getUpgradeCandidateProviders = (
  cachedLyric?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null,
): SearchableProviderId[] => {
  const cachedRank = getLyricRank(cachedLyric)
  const cachedProvider = cachedLyric?.provider ?? null
  const wantsTranslationEnrich = Boolean(
    cachedLyric &&
    appSetting['lyric.autoMatchTranslation'] &&
    hasWordSyncedLyric(cachedLyric) &&
    !hasLyricTranslation(cachedLyric),
  )
  return searchableProviderIds.filter(providerId => {
    if (providerId == 'apple' && !isAppleMusicConfigured()) return false
    // Never re-fetch the provider that produced the cached lyric.
    if (providerId === cachedProvider) return false
    if (getProviderMaxRank(providerId) > cachedRank) return true
    return wantsTranslationEnrich && TRANSLATION_ENRICH_PROVIDERS.includes(providerId)
  })
}

const writeLatePriorityLyricToCache = (
  musicInfo: LX.Music.MusicInfoOnline,
  ramKey: string,
  lyricInfo: LX.Music.LyricInfo,
) => {
  if (!hasAnyLyric(lyricInfo)) return
  const current = builtLyricRamCache.get(ramKey)
  if (current?.isOverride) return
  if (current && !isLyricBetter(lyricInfo, current)) return
  void buildLyricInfo(lyricInfo).then(built => {
    const latest = builtLyricRamCache.get(ramKey)
    if (latest?.isOverride) return
    if (latest && !isLyricBetter(lyricInfo, latest)) return
    builtLyricRamCache.set(ramKey, built)
    void saveLyric(musicInfo, lyricInfo)
  }).catch(() => {})
}

const markCheckedUpgradeProviders = (key: string, providers: SearchableProviderId[]) => {
  if (!providers.length) return
  let set = checkedUpgradeProviders.get(key)
  if (!set) {
    set = new Set()
    checkedUpgradeProviders.set(key, set)
    while (checkedUpgradeProviders.size > MAX_CHECKED_UPGRADE_KEYS) {
      const oldestKey = checkedUpgradeProviders.keys().next().value
      if (oldestKey === undefined) break
      checkedUpgradeProviders.delete(oldestKey)
    }
  } else {
    checkedUpgradeProviders.delete(key)
    checkedUpgradeProviders.set(key, set)
  }
  for (const providerId of providers) set.add(providerId)
}

const UPGRADE_INTERACTIVE_DEADLINE_MS = 850
const UPGRADE_WORD_SYNC_GRACE_DEADLINE_MS = 1_500
const PLAYBACK_INTERACTIVE_DEADLINE_MS = 950
const PLAYBACK_WORD_SYNC_GRACE_DEADLINE_MS = 1_800
const REFRESH_INTERACTIVE_DEADLINE_MS = 2_000
const REFRESH_WORD_SYNC_GRACE_DEADLINE_MS = 2_500
const ONLINE_REQUEST_TIMEOUT_MS = 2_000

const loadLyricInfo = async({ musicInfo, isRefresh, allowToggleSource, onToggleSource, ramKey }: {
  musicInfo: LX.Music.MusicInfoOnline
  isRefresh: boolean
  allowToggleSource: boolean
  onToggleSource: (musicInfo?: LX.Music.MusicInfoOnline) => void
  ramKey: string
}): Promise<LX.Player.LyricInfo> => {
  const buildAndCache = async(
    lyricInfo: LX.Music.LyricInfo | LX.Player.LyricInfo,
    targetKey = ramKey,
  ): Promise<LX.Player.LyricInfo> => {
    const built = await buildLyricInfo(lyricInfo)
    builtLyricRamCache.set(targetKey, built)
    return built
  }

  if (!isRefresh) {
    const ramHit = builtLyricRamCache.get(ramKey) ?? null
    if (ramHit?.isOverride) return ramHit

    const storedLyric = await getCachedLyricInfo(musicInfo)
    if (storedLyric?.isOverride) return buildAndCache(storedLyric)

    const cachedLyric = pickCachedLyric(ramHit, storedLyric)
    if (cachedLyric) {
      const checkedProviders = checkedUpgradeProviders.get(ramKey)
      const pendingProviders = getUpgradeCandidateProviders(cachedLyric)
        .filter(providerId => !checkedProviders?.has(providerId))

      if (pendingProviders.length) {
        const cachedTier = getLyricQualityTier(cachedLyric)
        const cachedRank = getLyricRank(cachedLyric)
        const isWordSyncedCache = cachedTier >= 3
        const upgradeDeadlineMs = isWordSyncedCache
          ? UPGRADE_INTERACTIVE_DEADLINE_MS
          : UPGRADE_WORD_SYNC_GRACE_DEADLINE_MS
        const settledUpgradeProviders = new Set<SearchableProviderId>()
        // Silently check only providers that can strictly outrank cachedLyric
        // with a short interactive budget. On timeout return the existing cache
        // immediately and let late higher-ranked results write cache only.
        const upgradePromise = getAutomaticLyric(getLyricQueryFromMusicInfo(musicInfo), pendingProviders, {
          interactiveDeadlineMs: UPGRADE_INTERACTIVE_DEADLINE_MS,
          wordSyncGraceDeadlineMs: isWordSyncedCache ? undefined : UPGRADE_WORD_SYNC_GRACE_DEADLINE_MS,
          requestTimeoutMs: ONLINE_REQUEST_TIMEOUT_MS,
          minRankToSkipStage2: cachedRank,
          seedLyric: cachedLyric,
          onProviderSettled: (providerId) => {
            settledUpgradeProviders.add(providerId)
          },
          onLateHigherPriorityLyric: (lateLyric) => {
            writeLatePriorityLyricToCache(musicInfo, ramKey, lateLyric)
          },
        }).catch((): LX.Music.LyricInfo | null => null)

        let upgradeTimer: ReturnType<typeof setTimeout> | null = null
        const raceResult = await Promise.race([
          upgradePromise.then(lyric => ({ timedOut: false, lyric })),
          new Promise<{ timedOut: true, lyric: null }>(resolve => {
            upgradeTimer = setTimeout(() => {
              resolve({ timedOut: true, lyric: null })
            }, upgradeDeadlineMs)
          }),
        ])
        if (upgradeTimer) clearTimeout(upgradeTimer)

        if (raceResult.timedOut) {
          void upgradePromise.then(lateLyric => {
            if (lateLyric && hasAnyLyric(lateLyric) && isLyricBetter(lateLyric, cachedLyric)) {
              writeLatePriorityLyricToCache(musicInfo, ramKey, lateLyric)
            }
            markCheckedUpgradeProviders(ramKey, [...settledUpgradeProviders])
          })
          return cachedLyric === ramHit ? ramHit : buildAndCache(cachedLyric)
        }

        const upgradedLyric = raceResult.lyric
        markCheckedUpgradeProviders(ramKey, [...settledUpgradeProviders])
        if (upgradedLyric && hasAnyLyric(upgradedLyric) && isLyricBetter(upgradedLyric, cachedLyric)) {
          void saveLyric(musicInfo, upgradedLyric)
          return buildAndCache(upgradedLyric)
        }
      }

      return cachedLyric === ramHit ? ramHit : buildAndCache(cachedLyric)
    }
  } else {
    // A manual override always wins, even when a refresh was requested.
    const storedLyric = await getCachedLyricInfo(musicInfo)
    if (storedLyric?.isOverride) return buildAndCache(storedLyric)
  }

  return handleGetOnlineLyricInfo({
    musicInfo,
    onToggleSource,
    isRefresh,
    allowToggleSource,
    interactiveDeadlineMs: isRefresh ? REFRESH_INTERACTIVE_DEADLINE_MS : PLAYBACK_INTERACTIVE_DEADLINE_MS,
    wordSyncGraceDeadlineMs: isRefresh ? REFRESH_WORD_SYNC_GRACE_DEADLINE_MS : PLAYBACK_WORD_SYNC_GRACE_DEADLINE_MS,
    requestTimeoutMs: ONLINE_REQUEST_TIMEOUT_MS,
    bypassAmllBreaker: isRefresh,
    onLateHigherPriorityLyric: (lateLyric) => {
      writeLatePriorityLyricToCache(musicInfo, ramKey, lateLyric)
    },
  }).then(async({ lyricInfo, musicInfo: targetMusicInfo, isFromCache }) => {
    if (isFromCache) return buildAndCache(lyricInfo)
    if (targetMusicInfo.id == musicInfo.id) void saveLyric(musicInfo, lyricInfo)
    else void saveLyric(targetMusicInfo, lyricInfo)
    return buildAndCache(lyricInfo, `${targetMusicInfo.source}:${targetMusicInfo.id}`)
  })
}

export const getLyricInfo = async({ musicInfo, isRefresh, allowToggleSource = true, onToggleSource = () => {} }: {
  musicInfo: LX.Music.MusicInfoOnline
  isRefresh: boolean
  allowToggleSource?: boolean
  onToggleSource?: (musicInfo?: LX.Music.MusicInfoOnline) => void
}): Promise<LX.Player.LyricInfo> => {
  const ramKey = `${musicInfo.source}:${musicInfo.id}`
  if (isRefresh) {
    builtLyricRamCache.delete(ramKey)
    checkedUpgradeProviders.delete(ramKey)
    inFlightLyricPromises.delete(ramKey)
    return loadLyricInfo({ musicInfo, isRefresh, allowToggleSource, onToggleSource, ramKey })
  }

  const inFlight = inFlightLyricPromises.get(ramKey)
  if (inFlight) return inFlight

  const promise = loadLyricInfo({ musicInfo, isRefresh, allowToggleSource, onToggleSource, ramKey })
  inFlightLyricPromises.set(ramKey, promise)
  const cleanup = () => {
    if (inFlightLyricPromises.get(ramKey) === promise) inFlightLyricPromises.delete(ramKey)
  }
  void promise.then(cleanup, cleanup)
  return promise
}

const prefetchOnlineLyricInner = async(musicInfo: LX.Music.MusicInfoOnline): Promise<void> => {
  try {
    const ramKey = `${musicInfo.source}:${musicInfo.id}`
    const ramHit = builtLyricRamCache.get(ramKey) ?? null
    if (ramHit?.isOverride) return
    const storedLyric = await getCachedLyricInfo(musicInfo)
    if (storedLyric?.isOverride) return

    const cachedLyric = pickCachedLyric(ramHit, storedLyric)
    const checkedProviders = checkedUpgradeProviders.get(ramKey)
    const providersToTry = cachedLyric
      ? getUpgradeCandidateProviders(cachedLyric).filter(providerId => !checkedProviders?.has(providerId))
      : [...searchableProviderIds]

    if (!providersToTry.length) {
      if (!ramHit && cachedLyric) {
        const built = await buildLyricInfo(cachedLyric)
        builtLyricRamCache.set(ramKey, built)
      }
      return
    }

    // No interactiveDeadlineMs: background prefetch silently waits for the
    // full quality-ranked result and never triggers UI callbacks.
    const settledPrefetchProviders = new Set<SearchableProviderId>()
    const lyricInfo = await getAutomaticLyric(getLyricQueryFromMusicInfo(musicInfo), providersToTry, {
      requestTimeoutMs: ONLINE_REQUEST_TIMEOUT_MS,
      minRankToSkipStage2: cachedLyric ? getLyricRank(cachedLyric) : undefined,
      seedLyric: cachedLyric,
      onProviderSettled: (providerId) => {
        settledPrefetchProviders.add(providerId)
      },
    })
    if (cachedLyric) markCheckedUpgradeProviders(ramKey, [...settledPrefetchProviders])
    if (!lyricInfo || !hasAnyLyric(lyricInfo)) return

    const current = builtLyricRamCache.get(ramKey)
    if (current?.isOverride) return
    if (current && !isLyricBetter(lyricInfo, current)) return
    const bestCached = pickCachedLyric(current ?? null, storedLyric)
    if (bestCached && !isLyricBetter(lyricInfo, bestCached)) return

    const built = await buildLyricInfo(lyricInfo)
    const latest = builtLyricRamCache.get(ramKey)
    if (latest?.isOverride) return
    if (latest && !isLyricBetter(lyricInfo, latest)) return
    builtLyricRamCache.set(ramKey, built)
    void saveLyric(musicInfo, lyricInfo)
  } catch {}
}

export const prefetchOnlineLyric = async(musicInfo: LX.Music.MusicInfoOnline): Promise<void> => {
  const ramKey = `${musicInfo.source}:${musicInfo.id}`
  const pendingLoad = inFlightLyricPromises.get(ramKey)
  if (pendingLoad) {
    await pendingLoad.catch(() => {})
    return
  }
  const inFlight = inFlightPrefetchPromises.get(ramKey)
  if (inFlight) return inFlight
  const promise = prefetchOnlineLyricInner(musicInfo)
  inFlightPrefetchPromises.set(ramKey, promise)
  const cleanup = () => {
    if (inFlightPrefetchPromises.get(ramKey) === promise) inFlightPrefetchPromises.delete(ramKey)
  }
  void promise.then(cleanup, cleanup)
  return promise
}

export const prefetchCachedLyricToRam = async(musicInfo: LX.Music.MusicInfoOnline) => {
  const ramKey = `${musicInfo.source}:${musicInfo.id}`
  if (builtLyricRamCache.has(ramKey)) return
  const cachedLyric = await getCachedLyricInfo(musicInfo)
  if (!cachedLyric) return
  const built = await buildLyricInfo(cachedLyric)
  builtLyricRamCache.set(ramKey, built)
}
