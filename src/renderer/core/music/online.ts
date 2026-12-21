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
  getLyricQualityTier,
  hasLyricTranslation,
  isLyricBetter,
} from './utils'
import { getLyricRank } from './lyricProvider'
import { LruCache } from '@renderer/utils/lruCache'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'

const builtLyricRamCache = new LruCache<string, LX.Player.LyricInfo>(8)
const attemptedTier2UpgradeKeys = new Set<string>()
onForegroundMemoryTrim(() => {
  builtLyricRamCache.trim(4)
})
onWindowDeepSleep(() => {
  builtLyricRamCache.clear()
  attemptedTier2UpgradeKeys.clear()
})

export const invalidateBuiltLyricRamCache = (musicInfo?: { source: string, id: string }) => {
  if (musicInfo) {
    const key = `${musicInfo.source}:${musicInfo.id}`
    builtLyricRamCache.delete(key)
    attemptedTier2UpgradeKeys.delete(key)
  } else {
    builtLyricRamCache.clear()
    attemptedTier2UpgradeKeys.clear()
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
export const getLyricInfo = async({ musicInfo, isRefresh, allowToggleSource = true, onToggleSource = () => {}, onLyricUpdate }: {
  musicInfo: LX.Music.MusicInfoOnline
  isRefresh: boolean
  allowToggleSource?: boolean
  onToggleSource?: (musicInfo?: LX.Music.MusicInfoOnline) => void
  onLyricUpdate?: (lyricInfo: LX.Player.LyricInfo) => void
}): Promise<LX.Player.LyricInfo> => {
  let isSettled = false
  let progressiveSeq = 0
  let progressiveEmittedLyric: LX.Music.LyricInfo | LX.Player.LyricInfo | null = null
  const handleProgressive = (progressiveLyric: LX.Music.LyricInfo) => {
    const emit = onLyricUpdate
    if (isSettled || !emit) return
    const canEmit = !progressiveEmittedLyric ||
      isLyricBetter(progressiveLyric, progressiveEmittedLyric) ||
      (
        !hasLyricTranslation(progressiveEmittedLyric) &&
        hasLyricTranslation(progressiveLyric) &&
        getLyricRank(progressiveLyric) >= getLyricRank(progressiveEmittedLyric)
      )
    if (!canEmit) return
    progressiveEmittedLyric = progressiveLyric
    const seq = ++progressiveSeq
    void buildLyricInfo(progressiveLyric).then(built => {
      if (isSettled || seq !== progressiveSeq) return
      emit(built)
    })
  }

  if (!isRefresh) {
    const ramKey = `${musicInfo.source}:${musicInfo.id}`
    const ramHit = builtLyricRamCache.get(ramKey)
    if (ramHit) {
      const tier = getLyricQualityTier(ramHit)
      if (ramHit.isOverride || tier >= 3) {
        isSettled = true
        return ramHit
      }
    }
    const cachedLyric = await getCachedLyricInfo(musicInfo)
    if (cachedLyric) {
      if (cachedLyric.isOverride) {
        const built = await buildLyricInfo(cachedLyric)
        builtLyricRamCache.set(ramKey, built)
        isSettled = true
        return built
      }

      const tier = getLyricQualityTier(cachedLyric)
      // Tier 3: Word-synced lyric already cached. Return immediately (<5ms).
      if (tier >= 3) {
        const built = await buildLyricInfo(cachedLyric)
        builtLyricRamCache.set(ramKey, built)
        isSettled = true
        return built
      }

      // Tier 2: Line-synced lyric already cached.
      if (tier >= 2) {
        const isPreferredProvider = cachedLyric.provider === 'apple' || cachedLyric.provider === 'amll'
        // Apple / AMLL lyric or already attempted upgrade this session: return immediately (<5ms).
        if (isPreferredProvider || attemptedTier2UpgradeKeys.has(ramKey)) {
          const built = await buildLyricInfo(cachedLyric)
          builtLyricRamCache.set(ramKey, built)
          isSettled = true
          return built
        }

        // Non-Apple/non-AMLL Tier-2 cache not yet checked this session: avoid flashing the stale
        // domestic lyric before Apple Music arrives, but keep a fallback timer for slow/offline networks.
        attemptedTier2UpgradeKeys.add(ramKey)
        if (attemptedTier2UpgradeKeys.size > 200) {
          const oldestKey = attemptedTier2UpgradeKeys.values().next().value
          if (oldestKey !== undefined) attemptedTier2UpgradeKeys.delete(oldestKey)
        }

        let fallbackTimer: ReturnType<typeof setTimeout> | null = setTimeout(() => {
          fallbackTimer = null
          if (!isSettled && !progressiveEmittedLyric) handleProgressive(cachedLyric)
        }, 1600)

        try {
          const { lyricInfo: newLyricInfo, isFromCache } = await handleGetOnlineLyricInfo({
            musicInfo,
            onToggleSource,
            isRefresh: false,
            allowToggleSource,
            onProgressiveLyric: handleProgressive,
          })
          if (!isFromCache && isLyricBetter(newLyricInfo, cachedLyric)) {
            void saveLyric(musicInfo, newLyricInfo)
            const built = await buildLyricInfo(newLyricInfo)
            builtLyricRamCache.set(ramKey, built)
            isSettled = true
            return built
          }
        } catch {
          // 网络失败时回退到 cachedLyric
        } finally {
          if (fallbackTimer) {
            clearTimeout(fallbackTimer)
            fallbackTimer = null
          }
        }

        const built = await buildLyricInfo(cachedLyric)
        builtLyricRamCache.set(ramKey, built)
        isSettled = true
        return built
      }
    }
  } else {
    const ramKey = `${musicInfo.source}:${musicInfo.id}`
    builtLyricRamCache.delete(ramKey)
    attemptedTier2UpgradeKeys.delete(ramKey)
  }

  // lrcRequest = music[musicInfo.source].getLyric(musicInfo)
  return handleGetOnlineLyricInfo({
    musicInfo,
    onToggleSource,
    isRefresh,
    allowToggleSource,
    onProgressiveLyric: handleProgressive,
  }).then(async({ lyricInfo, musicInfo: targetMusicInfo, isFromCache }) => {
    // lrcRequest = null
    if (isFromCache) {
      isSettled = true
      return buildLyricInfo(lyricInfo)
    }
    if (targetMusicInfo.id == musicInfo.id) void saveLyric(musicInfo, lyricInfo)
    else void saveLyric(targetMusicInfo, lyricInfo)

    const built = await buildLyricInfo(lyricInfo)
    builtLyricRamCache.set(`${musicInfo.source}:${musicInfo.id}`, built)
    isSettled = true
    return built
  })
}

export const prefetchCachedLyricToRam = async(musicInfo: LX.Music.MusicInfoOnline) => {
  const ramKey = `${musicInfo.source}:${musicInfo.id}`
  if (builtLyricRamCache.has(ramKey)) return
  const cachedLyric = await getCachedLyricInfo(musicInfo)
  if (!cachedLyric) return
  const built = await buildLyricInfo(cachedLyric)
  builtLyricRamCache.set(ramKey, built)
}
