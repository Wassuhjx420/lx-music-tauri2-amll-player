import { onBeforeUnmount, watch } from '@common/utils/vueTools'
import { formatPlayTime2, getRandom, parsePlayTimeInterval } from '@common/utils/common'
import { throttle } from '@common/utils'
import { savePlayInfo } from '@renderer/utils/ipc'
import { isWindowVisible, onWindowWake } from '@renderer/core/windowLifecycle'
import { onTimeupdate, getCurrentTime, getDuration, setCurrentTime, isLoaded, onVisibilityChange } from '@renderer/plugins/player'
import { playProgress, setNowPlayTime, setMaxplayTime } from '@renderer/store/player/playProgress'
import { musicInfo, playMusicInfo, playInfo } from '@renderer/store/player/state'
// import { getList } from '@renderer/store/utils'
import { appSetting } from '@renderer/store/setting'
import { playNext } from '@renderer/core/player'
import { isGaplessTransitioning, getSeamlessTransitionStartTime } from '@renderer/core/player/action'
import { updateListMusics } from '@renderer/store/list/action'

const delaySavePlayInfo = throttle(savePlayInfo, 10000)

export default () => {
  let restorePlayTime = 0
  const mediaBuffer: {
    timeout: NodeJS.Timeout | null
    playTime: number
  } = {
    timeout: null,
    playTime: 0,
  }

  // const updateMusicInfo = useCommit('list', 'updateMusicInfo')

  const startBuffering = () => {
    console.log('start t')
    if (mediaBuffer.timeout) return
    mediaBuffer.timeout = setTimeout(() => {
      mediaBuffer.timeout = null
      if (window.lx.isPlayedStop) return
      const currentTime = getCurrentTime()

      mediaBuffer.playTime ||= currentTime
      let skipTime = currentTime + getRandom(3, 6)
      if (skipTime > playProgress.maxPlayTime) skipTime = (playProgress.maxPlayTime - currentTime) / 2
      if (skipTime - mediaBuffer.playTime < 1 || playProgress.maxPlayTime - skipTime < 1) {
        mediaBuffer.playTime = 0
        if (appSetting['player.autoSkipOnError']) {
          console.warn('buffering end')
          void playNext(true)
        }
        return
      }
      startBuffering()
      setCurrentTime(skipTime)
      console.log(mediaBuffer.playTime)
      console.log(currentTime)
    }, 3000)
  }
  const clearBufferTimeout = () => {
    console.log('clear t')
    if (!mediaBuffer.timeout) return
    clearTimeout(mediaBuffer.timeout)
    mediaBuffer.timeout = null
    mediaBuffer.playTime = 0
  }

  const setProgress = (time: number, maxTime?: number) => {
    if (!musicInfo.id) return
    const safeTime = Number.isFinite(time) && time > 0 ? time : 0
    if (maxTime != null && Number.isFinite(maxTime)) {
      setMaxplayTime(Math.max(0, maxTime))
    }
    console.log('setProgress', safeTime, maxTime)
    // Only defer seek via restorePlayTime when audio hasn't loaded yet (e.g. startup restore);
    // once loaded, setCurrentTime executes immediately and keeping restorePlayTime would cause stale backward jumps.
    restorePlayTime = !isLoaded() && safeTime > 0 ? safeTime : 0
    if (mediaBuffer.playTime || mediaBuffer.timeout) {
      clearBufferTimeout()
    }
    setNowPlayTime(safeTime)
    setCurrentTime(safeTime)
  }

  const handlePause = () => {
    clearBufferTimeout()
  }

  const handleStop = () => {
    restorePlayTime = 0
    clearBufferTimeout()
    setNowPlayTime(0)
    setMaxplayTime(0)
  }

  const handleError = () => {
    restorePlayTime ||= getCurrentTime() // 记录出错的播放时间
    console.log('handleError')
  }

  const handleLoadeddata = () => {
    const rawDuration = getDuration()
    const infoInterval = playMusicInfo.musicInfo && 'interval' in playMusicInfo.musicInfo
      ? parsePlayTimeInterval(playMusicInfo.musicInfo.interval)
      : 0
    setMaxplayTime(rawDuration > 0 ? rawDuration : infoInterval)

    if (playMusicInfo.musicInfo && 'source' in playMusicInfo.musicInfo && !playMusicInfo.musicInfo.interval && playProgress.maxPlayTime > 0) {
      // console.log(formatPlayTime2(playProgress.maxPlayTime))

      if (playMusicInfo.listId) {
        void updateListMusics([{
          id: playMusicInfo.listId,
          musicInfo: {
            ...playMusicInfo.musicInfo,
            interval: formatPlayTime2(playProgress.maxPlayTime),
          },
        }])
      }
    }
  }

  const handlePlaying = () => {
    console.log('handlePlaying', mediaBuffer.playTime, restorePlayTime)
    clearBufferTimeout()
    if (mediaBuffer.playTime) {
      let playTime = mediaBuffer.playTime
      mediaBuffer.playTime = 0
      setCurrentTime(playTime)
    } else if (restorePlayTime) {
      setCurrentTime(restorePlayTime)
      restorePlayTime = 0
    }
  }
  const handleWating = () => {
    startBuffering()
  }

  const handleEmpied = () => {
    restorePlayTime = 0
    mediaBuffer.playTime = 0
    clearBufferTimeout()
  }

  const handleSetPlayInfo = () => {
    if (isGaplessTransitioning()) {
      // Rust has already advanced; discard pending seeks without touching native playback.
      restorePlayTime = 0
      mediaBuffer.playTime = 0
      clearBufferTimeout()
      setNowPlayTime(getSeamlessTransitionStartTime())
    } else {
      const savedTime = playProgress.nowPlayTime > 0 ? playProgress.nowPlayTime : 0
      restorePlayTime = savedTime
      setCurrentTime(savedTime)
      handlePause()
    }
    if (!playMusicInfo.isTempPlay && playMusicInfo.listId) {
      delaySavePlayInfo({
        time: playProgress.nowPlayTime,
        maxTime: playProgress.maxPlayTime,
        listId: playMusicInfo.listId,
        index: playInfo.playIndex,
      })
    }
  }

  watch(() => playProgress.nowPlayTime, (newValue, oldValue) => {
    if (Math.abs(newValue - oldValue) > 2) window.app_event.activePlayProgressTransition()
    if (appSetting['player.isSavePlayTime'] && !playMusicInfo.isTempPlay) {
      delaySavePlayInfo({
        time: newValue,
        maxTime: playProgress.maxPlayTime,
        listId: playMusicInfo.listId as string,
        index: playInfo.playIndex,
      })
    }
  })
  watch(() => playProgress.maxPlayTime, maxPlayTime => {
    if (!playMusicInfo.isTempPlay) {
      delaySavePlayInfo({
        time: playProgress.nowPlayTime,
        maxTime: maxPlayTime,
        listId: playMusicInfo.listId as string,
        index: playInfo.playIndex,
      })
    }
  })

  // window.app_event.on('play', handlePlay)
  window.app_event.on('pause', handlePause)
  window.app_event.on('stop', handleStop)
  window.app_event.on('error', handleError)
  window.app_event.on('setProgress', setProgress)
  // window.app_event.on(eventPlayerNames.restorePlay, handleRestorePlay)
  window.app_event.on('playerLoadeddata', handleLoadeddata)
  window.app_event.on('playerPlaying', handlePlaying)
  window.app_event.on('playerWaiting', handleWating)
  window.app_event.on('playerEmptied', handleEmpied)
  window.app_event.on('musicToggled', handleSetPlayInfo)

  const syncDurationFromPlayer = () => {
    const dur = getDuration()
    if (dur > 0 && Math.abs(dur - playProgress.maxPlayTime) > 0.25) {
      setMaxplayTime(dur)
    }
  }

  let lastBgProgressSyncTime = 0
  const rOnTimeupdate = onTimeupdate(() => {
    if (!isWindowVisible.value) {
      const now = performance.now()
      if (now - lastBgProgressSyncTime < 1500) return
      lastBgProgressSyncTime = now
    }
    syncDurationFromPlayer()
    setNowPlayTime(getCurrentTime())
  })

  const rOnWindowWake = onWindowWake(() => {
    lastBgProgressSyncTime = 0
    syncDurationFromPlayer()
    setNowPlayTime(getCurrentTime())
  })

  let currentPlayTime = 0
  const rVisibilityChange = onVisibilityChange(() => {
    if (document.hidden) {
      currentPlayTime = playProgress.nowPlayTime
    } else {
      if (Math.abs(playProgress.nowPlayTime - currentPlayTime) > 2) {
        window.app_event.activePlayProgressTransition()
      }
    }
  })

  onBeforeUnmount(() => {
    rOnTimeupdate()
    rVisibilityChange()
    rOnWindowWake()
    // window.app_event.off('play', handlePlay)
    window.app_event.off('pause', handlePause)
    window.app_event.off('stop', handleStop)
    window.app_event.off('error', handleError)
    window.app_event.off('setProgress', setProgress)
    // window.app_event.off(eventPlayerNames.restorePlay, handleRestorePlay)
    window.app_event.off('playerLoadeddata', handleLoadeddata)
    window.app_event.off('playerPlaying', handlePlaying)
    window.app_event.off('playerWaiting', handleWating)
    window.app_event.off('playerEmptied', handleEmpied)
    window.app_event.off('musicToggled', handleSetPlayInfo)
  })
}
