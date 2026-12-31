import { onBeforeUnmount, watch } from '@common/utils/vueTools'
import { parsePlayTimeInterval } from '@common/utils/common'
import { onTimeupdate, getCurrentTime, preloadNextAudio, clearPreloadNextAudio, updateNextVocalSpans } from '@renderer/plugins/player'
import { playProgress } from '@renderer/store/player/playProgress'
import { autoMixState, isPlay, musicInfo, playMusicInfo, playerList, playerListRevision, tempPlayList, playInfo } from '@renderer/store/player/state'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
// import { getList } from '@renderer/store/utils'
import { getNextPlayMusicInfo, resetRandomNextMusicInfo } from '@renderer/core/player'
import { isGaplessTransitioning } from '@renderer/core/player/action'
import { getMusicUrl, getLyricInfo } from '@renderer/core/music'
import { getCachedLyricInfo } from '@renderer/core/music/utils'
import { appSetting } from '@renderer/store/setting'
import { isRemoteAudioUrl, prefetchAudioProxyUrl } from '@renderer/utils/audioProxy'
import { extractLyricVocalSpans } from '@renderer/utils/lyricVocalSpans'
import { checkPath } from '@common/utils/nodejs'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const isAutoMixing = () => autoMixState.phase === 'mixing'

let audio: HTMLAudioElement
let isReleasing = false
const initAudio = () => {
  if (audio) return
  audio = new Audio()
  audio.controls = false
  audio.preload = 'auto'
  audio.crossOrigin = 'anonymous'
  audio.muted = true
  audio.volume = 0
  audio.autoplay = true
  audio.addEventListener('playing', () => {
    audio.pause()
  })
}
const releasePreloadBuffer = () => {
  if (!audio) return
  if (!audio.hasAttribute('src') && !audio.currentSrc) return
  isReleasing = true
  try {
    audio.pause()
    audio.removeAttribute('src')
    audio.load()
  } finally {
    isReleasing = false
  }
}
const checkMusicUrl = async(url: string): Promise<boolean> => {
  if (!url) return false
  if (hasTauri()) {
    if (isRemoteAudioUrl(url)) {
      return prefetchAudioProxyUrl(url)
    }
    const localPath = url.startsWith('file://')
      ? decodeURIComponent(url.replace(/^file:\/\/\/?/i, ''))
      : url
    return checkPath(localPath)
  }
  initAudio()
  return new Promise((resolve) => {
    const clear = () => {
      audio.removeEventListener('error', handleErr)
      audio.removeEventListener('canplay', handlePlay)
    }
    const handleErr = () => {
      if (isReleasing) return
      clear()
      const errCode = audio?.error?.code
      releasePreloadBuffer()
      if (errCode !== 1) {
        resolve(false)
      } else {
        resolve(true)
      }
    }
    const handlePlay = () => {
      clear()
      releasePreloadBuffer()
      resolve(true)
    }
    audio.addEventListener('error', handleErr)
    audio.addEventListener('canplay', handlePlay)
    audio.src = url
  })
}

const stagedGaplessTargets = new Map<number, { info: LX.Player.PlayMusicInfo, url: string }>()
let preloadGeneration = 0
let latestAudibleEpoch = 0

export const consumeStagedGaplessTarget = (toEpoch: number): LX.Player.PlayMusicInfo | null => {
  const target = stagedGaplessTargets.get(toEpoch)
  if (!target) return null
  latestAudibleEpoch = Math.max(latestAudibleEpoch, toEpoch)
  const { info } = target
  for (const epoch of stagedGaplessTargets.keys()) {
    if (epoch <= toEpoch) stagedGaplessTargets.delete(epoch)
  }
  return info
}

export const clearStagedGaplessTarget = async(): Promise<void> => {
  const pendingEpochs = new Set(stagedGaplessTargets.keys())
  const audibleEpoch = await clearPreloadNextAudio()
  // A failed IPC cannot prove that a handoff was cancelled. Keep bounded targets.
  if (audibleEpoch == null || audibleEpoch < latestAudibleEpoch) return
  latestAudibleEpoch = audibleEpoch
  for (const epoch of stagedGaplessTargets.keys()) {
    if (epoch < audibleEpoch || (pendingEpochs.has(epoch) && epoch !== audibleEpoch)) {
      stagedGaplessTargets.delete(epoch)
    }
  }
}

const stageGaplessTarget = (epoch: number, info: LX.Player.PlayMusicInfo, url: string) => {
  stagedGaplessTargets.set(epoch, { info, url })
  if (stagedGaplessTargets.size > 8) {
    stagedGaplessTargets.delete(Math.min(...stagedGaplessTargets.keys()))
  }
}

const preloadMusicInfo = {
  isLoading: false,
  preProgress: 0,
  info: null as LX.Player.PlayMusicInfo | null,
}
const resetPreloadInfo = (clearNative = true) => {
  preloadGeneration++
  if (clearNative) void clearStagedGaplessTarget()
  preloadMusicInfo.preProgress = 0
  preloadMusicInfo.info = null
  preloadMusicInfo.isLoading = false
  releasePreloadBuffer()
}
const isConsecutiveSameAlbum = (current: LX.Music.MusicInfo | LX.Download.ListItem | null, next: LX.Player.PlayMusicInfo): boolean => {
  if (!current || playMusicInfo.isTempPlay || next.isTempPlay ||
    appSetting['player.togglePlayMethod'] === 'random' || appSetting['player.togglePlayMethod'] === 'singleLoop') return false

  const curTrack = 'progress' in current ? current.metadata.musicInfo : current
  const nextTrack = 'progress' in next.musicInfo ? next.musicInfo.metadata.musicInfo : next.musicInfo
  if (curTrack.id === nextTrack.id) return false

  const curIdx = playerList.findIndex(item => item.id === current.id)
  if (curIdx < 0 || playerList[curIdx + 1]?.id !== next.musicInfo.id) return false

  const normalizeId = (value: unknown): string => {
    if (typeof value !== 'string' && typeof value !== 'number') return ''
    const text = String(value).trim()
    return text && text !== '0' ? text : ''
  }
  const getAlbumId = (track: LX.Music.MusicInfo): string => {
    const albumId = 'albumId' in track.meta ? normalizeId(track.meta.albumId) : ''
    const albumMid = 'albumMid' in track.meta ? normalizeId(track.meta.albumMid) : ''
    return albumId || albumMid
  }
  const curAlbumId = getAlbumId(curTrack)
  const nextAlbumId = getAlbumId(nextTrack)
  if (curAlbumId && nextAlbumId) return curAlbumId === nextAlbumId

  const curAlbumName = (curTrack.meta.albumName ?? '').trim().toLowerCase()
  const nextAlbumName = (nextTrack.meta.albumName ?? '').trim().toLowerCase()
  return curAlbumName !== '' && curAlbumName === nextAlbumName
}

const getNextVocalSpans = async(info: LX.Player.PlayMusicInfo, isCurrent: () => boolean): Promise<Array<[number, number]>> => {
  const nextTrack = 'progress' in info.musicInfo ? info.musicInfo.metadata.musicInfo : info.musicInfo
  let lyricInfo = await getCachedLyricInfo(nextTrack).catch(() => null)
  if (!isCurrent()) return []
  if (!lyricInfo) {
    let timeout: ReturnType<typeof setTimeout> | undefined
    try {
      lyricInfo = await Promise.race([
        getLyricInfo({ musicInfo: info.musicInfo }).catch(() => null),
        new Promise<null>((resolve) => { timeout = setTimeout(() => { resolve(null) }, 1200) }),
      ])
    } finally {
      if (timeout != null) clearTimeout(timeout)
    }
    if (!isCurrent()) return []
  }
  return lyricInfo ? extractLyricVocalSpans({ ttml: lyricInfo.ttml, lxlrc: lyricInfo.lxlyric, lrc: lyricInfo.lyric }, 0, 50, 48) : []
}

const preloadNextMusicUrl = async(curTime: number, force = false) => {
  if (isAutoMixing() || preloadMusicInfo.isLoading || (!force && curTime - preloadMusicInfo.preProgress < 3)) return
  const generation = preloadGeneration
  const activeTrack = playMusicInfo.musicInfo
  const isCurrent = () => generation === preloadGeneration && activeTrack === playMusicInfo.musicInfo
  const canStageNext = () => isCurrent() && hasTauri() &&
    (appSetting['player.gaplessPlayback'] !== false || appSetting['player.autoMixEnabled'] === true)
  preloadMusicInfo.isLoading = true
  console.log('preload next music url')
  try {
    const info = await getNextPlayMusicInfo()
    if (!info || !isCurrent()) return
    preloadMusicInfo.info = info
    const autoMixEnabled = appSetting['player.autoMixEnabled'] === true
    const aVocalSpans = autoMixEnabled ? extractLyricVocalSpans({
      ttml: musicInfo.ttml,
      lxlrc: musicInfo.lxlrc,
      lrc: musicInfo.lrc,
    }, Math.max(0, playProgress.maxPlayTime - 50), playProgress.maxPlayTime || 600, 48) : []
    let bVocalSpans: Array<[number, number]> = []
    let stagedNextEpoch: number | null = null
    let bVocalSpansSent = false
    const updateStagedVocalSpans = () => {
      if (!canStageNext() || isAutoMixing() || stagedNextEpoch == null || !bVocalSpans.length || bVocalSpansSent) return
      bVocalSpansSent = true
      updateNextVocalSpans(stagedNextEpoch, bVocalSpans)
    }
    if (autoMixEnabled && hasTauri()) {
      // Best effort only: URL checks/native decoding never await lyric providers.
      void getNextVocalSpans(info, isCurrent).then((spans) => {
        if (!isCurrent()) return
        bVocalSpans = spans
        updateStagedVocalSpans()
      }).catch(() => {})
    }
    let url = await getMusicUrl({ musicInfo: info.musicInfo }).catch(() => '')
    if (!url || !isCurrent()) return
    console.log('preload url', url)
    const playable = await checkMusicUrl(url)
    if (!isCurrent()) return
    if (!playable) {
      url = await getMusicUrl({ musicInfo: info.musicInfo, isRefresh: true }).catch(() => '')
      if (!url || !isCurrent()) return
      console.log('preload url refresh', url)
      const refreshedPlayable = await checkMusicUrl(url)
      if (!isCurrent() || !refreshedPlayable) return
    }
    if (!canStageNext()) return
    // URL/lyric work may have yielded while the current overlap started.
    if (isAutoMixing()) {
      preloadMusicInfo.info = null
      return
    }
    const nextTrack = 'progress' in info.musicInfo ? info.musicInfo.metadata.musicInfo : info.musicInfo
    const durationHintSec = parsePlayTimeInterval(nextTrack.interval)
    const durationHintMs = durationHintSec > 0 ? Math.round(durationHintSec * 1000) : undefined
    bVocalSpansSent = bVocalSpans.length > 0
    const nextEpoch = await preloadNextAudio(url, {
      sameAlbum: isConsecutiveSameAlbum(activeTrack, info),
      durationHintMs,
      ...(aVocalSpans.length ? { aVocalSpans } : {}),
      ...(bVocalSpans.length ? { bVocalSpans } : {}),
    })
    stagedNextEpoch = nextEpoch
    // Remember even superseded requests until clear_next confirms the audible epoch.
    if (nextEpoch != null) stageGaplessTarget(nextEpoch, info, url)
    if (!canStageNext()) {
      void clearStagedGaplessTarget()
    } else {
      // Lyrics may have resolved while the preload IPC was returning its epoch.
      updateStagedVocalSpans()
    }
  } catch (err) {
    console.warn('[player] preload next music failed:', err)
  } finally {
    if (generation === preloadGeneration) preloadMusicInfo.isLoading = false
  }
}

export default () => {
  const setProgress = (time: number) => {
    if (!musicInfo.id) return
    resetPreloadInfo()
    preloadMusicInfo.preProgress = time
  }

  const handleSetPlayInfo = () => {
    resetPreloadInfo(!isGaplessTransitioning())
  }

  watch(() => appSetting['player.togglePlayMethod'], () => {
    resetRandomNextMusicInfo()
    resetPreloadInfo()
    preloadMusicInfo.preProgress = playProgress.nowPlayTime
  }, { flush: 'sync' })

  watch(() => appSetting['player.gaplessPlayback'], () => {
    resetPreloadInfo()
  }, { flush: 'sync' })

  watch(
    [() => appSetting['player.autoMixEnabled'], () => appSetting['player.autoMixStyle'], () => appSetting['player.autoMixSkipSameAlbum']],
    () => {
      resetPreloadInfo()
    },
    { flush: 'sync' },
  )

  watch(
    [() => playerListRevision.value, () => tempPlayList.length, () => playInfo.playIndex],
    () => {
      if (preloadMusicInfo.info != null || preloadMusicInfo.isLoading || stagedGaplessTargets.size > 0) {
        resetPreloadInfo(!isGaplessTransitioning())
      }
    },
    { flush: 'sync' },
  )

  window.app_event.on('setProgress', setProgress)
  window.app_event.on('musicToggled', handleSetPlayInfo)

  const tryPreloadNextMusic = (force = false) => {
    const time = getCurrentTime()
    const duration = playProgress.maxPlayTime
    const lookaheadSec = appSetting['player.autoMixEnabled']
      ? (appSetting['player.autoMixStyle'] === 'smooth' ? 35 : 55)
      : 10
    if (duration > 10 && duration - time < lookaheadSec && !preloadMusicInfo.info) {
      void preloadNextMusicUrl(time, force)
    }
  }
  const rOnTimeupdate = onTimeupdate(() => { tryPreloadNextMusic() })
  watch(() => autoMixState.phase, (phase, previous) => {
    if (previous === 'mixing' && phase === 'idle') tryPreloadNextMusic(true)
  }, { flush: 'sync' })


  const rOnDeepSleep = onWindowDeepSleep(() => {
    if (!isPlay.value) resetPreloadInfo()
  })

  onBeforeUnmount(() => {
    rOnDeepSleep()
    rOnTimeupdate()
    resetPreloadInfo()
    window.app_event.off('setProgress', setProgress)
    window.app_event.off('musicToggled', handleSetPlayInfo)
  })
}
