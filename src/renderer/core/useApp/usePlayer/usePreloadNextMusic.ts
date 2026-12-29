import { onBeforeUnmount, watch } from '@common/utils/vueTools'
import { onTimeupdate, getCurrentTime, preloadNextAudio, clearPreloadNextAudio } from '@renderer/plugins/player'
import { playProgress } from '@renderer/store/player/playProgress'
import { isPlay, musicInfo, playMusicInfo, playerListRevision, tempPlayList, playInfo } from '@renderer/store/player/state'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
// import { getList } from '@renderer/store/utils'
import { getNextPlayMusicInfo, resetRandomNextMusicInfo } from '@renderer/core/player'
import { getMusicUrl } from '@renderer/core/music'
import { appSetting } from '@renderer/store/setting'
import { isRemoteAudioUrl, prefetchAudioProxyUrl } from '@renderer/utils/audioProxy'
import { checkPath } from '@common/utils/nodejs'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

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

let stagedGapless: { nextEpoch: number, info: LX.Player.PlayMusicInfo, url: string } | null = null
let preloadGeneration = 0

export const consumeStagedGaplessTarget = (toEpoch: number): LX.Player.PlayMusicInfo | null => {
  if (stagedGapless?.nextEpoch !== toEpoch) return null
  const { info } = stagedGapless
  stagedGapless = null
  return info
}

export const clearStagedGaplessTarget = () => {
  stagedGapless = null
  void clearPreloadNextAudio()
}

const preloadMusicInfo = {
  isLoading: false,
  preProgress: 0,
  info: null as LX.Player.PlayMusicInfo | null,
}
const resetPreloadInfo = () => {
  preloadGeneration++
  clearStagedGaplessTarget()
  preloadMusicInfo.preProgress = 0
  preloadMusicInfo.info = null
  preloadMusicInfo.isLoading = false
  releasePreloadBuffer()
}
const preloadNextMusicUrl = async(curTime: number) => {
  if (preloadMusicInfo.isLoading || curTime - preloadMusicInfo.preProgress < 3) return
  const generation = preloadGeneration
  const activeTrack = playMusicInfo.musicInfo
  const isCurrent = () => generation === preloadGeneration && activeTrack === playMusicInfo.musicInfo
  const canStageGapless = () => isCurrent() && appSetting['player.gaplessPlayback'] !== false && hasTauri()
  preloadMusicInfo.isLoading = true
  console.log('preload next music url')
  try {
    const info = await getNextPlayMusicInfo()
    if (!info || !isCurrent()) return
    preloadMusicInfo.info = info
    let url = await getMusicUrl({ musicInfo: info.musicInfo }).catch(() => '')
    if (!url || !isCurrent()) return
    console.log('preload url', url)
    if (!await checkMusicUrl(url)) {
      if (!isCurrent()) return
      url = await getMusicUrl({ musicInfo: info.musicInfo, isRefresh: true }).catch(() => '')
      if (!url || !isCurrent()) return
      console.log('preload url refresh', url)
      if (!await checkMusicUrl(url)) return
    }
    if (!canStageGapless()) return
    const nextEpoch = await preloadNextAudio(url)
    if (!canStageGapless()) {
      void clearPreloadNextAudio()
      return
    }
    if (nextEpoch != null) stagedGapless = { nextEpoch, info, url }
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
    resetPreloadInfo()
  }

  watch(() => appSetting['player.togglePlayMethod'], () => {
    resetRandomNextMusicInfo()
    resetPreloadInfo()
    preloadMusicInfo.preProgress = playProgress.nowPlayTime
  }, { flush: 'sync' })

  watch(() => appSetting['player.gaplessPlayback'], resetPreloadInfo, { flush: 'sync' })

  watch(
    [() => playerListRevision.value, () => tempPlayList.length, () => playInfo.playIndex],
    () => {
      if (preloadMusicInfo.info != null || preloadMusicInfo.isLoading || stagedGapless != null) resetPreloadInfo()
    },
    { flush: 'sync' },
  )

  window.app_event.on('setProgress', setProgress)
  window.app_event.on('musicToggled', handleSetPlayInfo)

  const rOnTimeupdate = onTimeupdate(() => {
    const time = getCurrentTime()
    const duration = playProgress.maxPlayTime
    if (duration > 10 && duration - time < 10 && !preloadMusicInfo.info) {
      void preloadNextMusicUrl(time)
    }
  })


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
