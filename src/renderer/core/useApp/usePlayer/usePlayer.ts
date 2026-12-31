import { onBeforeUnmount, watch } from '@common/utils/vueTools'
import { useI18n } from '@renderer/plugins/i18n'
import { setTitle } from '@renderer/utils'

import {
  getCurrentTime,
  getDuration,
  setPause, setStop,
  onGaplessTransition,
  onAutoMixState,
  onAutoMixTransition,
  setGaplessPlayback,
  setAutoMix,
  setReplayGain,
  type GaplessTransitionPayload,
} from '@renderer/plugins/player'

import useMediaSessionInfo from './useMediaSessionInfo'
import usePlayProgress from './usePlayProgress'
import usePlayEvent from './usePlayEvent'

import {
  autoMixState,
  musicInfo,
  playedList,
  playInfo,
  playMusicInfo,
  playerListRevision,
  tempPlayList,
} from '@renderer/store/player/state'
import { qualityList } from '@renderer/store'
import {
  setPlay,
  setAllStatus,
  clearPlayedList,
  // resetPlayerMusicInfo,
} from '@renderer/store/player/action'

import { appSetting } from '@renderer/store/setting'

import useLyric from './useLyric'
import useVolume from './useVolume'
import useWatchList from './useWatchList'
import { HOTKEY_PLAYER } from '@common/hotKey'
import { playNext, pause, playPrev, togglePlay, collectMusic, uncollectMusic, dislikeMusic, handleTogglePlayMethodChange, syncQueueToRust } from '@renderer/core/player'
import { applyGaplessTransition } from '@renderer/core/player/action'
import usePlaybackRate from './usePlaybackRate'
import useSoundEffect from './useSoundEffect'
import useMaxOutputChannelCount from './useMaxOutputChannelCount'
import usePreloadNextMusic, { consumeStagedGaplessTarget } from './usePreloadNextMusic'


export default () => {
  const t = useI18n()

  usePlayProgress()
  useMediaSessionInfo()
  usePlayEvent()
  useLyric()
  useVolume()
  useMaxOutputChannelCount()
  useSoundEffect()
  usePlaybackRate()
  useWatchList()
  usePreloadNextMusic()

  const applyNativeTransition = (payload: GaplessTransitionPayload, startTimeSec = 0) => {
    const target = consumeStagedGaplessTarget(payload.toEpoch)
    if (target) applyGaplessTransition(target, payload.durationMs > 0 ? payload.durationMs / 1000 : undefined, startTimeSec)
  }
  const offGapless = onGaplessTransition((payload) => { applyNativeTransition(payload) })

  const offAutoMixState = onAutoMixState((payload) => {
    autoMixState.phase = payload.phase
    autoMixState.strategy = payload.strategy
    autoMixState.fromBpm = payload.fromBpm
    autoMixState.toBpm = payload.toBpm
    autoMixState.mixDurationMs = payload.mixDurationMs
  })

  const offAutoMixTransition = onAutoMixTransition((payload) => {
    applyNativeTransition(payload, payload.positionMs > 0 ? payload.positionMs / 1000 : 0)
  })

  watch(() => appSetting['player.gaplessPlayback'], val => {
    void setGaplessPlayback(val !== false)
  }, { immediate: true })

  watch(
    [() => appSetting['player.autoMixEnabled'], () => appSetting['player.autoMixStyle'], () => appSetting['player.autoMixSkipSameAlbum']],
    ([enabled, style, skipSameAlbum]) => {
      void setAutoMix(Boolean(enabled), style ?? 'auto', skipSameAlbum !== false)
    },
    { immediate: true },
  )

  watch(
    [() => appSetting['player.replayGainMode'], () => appSetting['player.replayGainPreAmp']],
    ([mode, preAmp]) => {
      void setReplayGain(mode ?? 'off', Number(preAmp) || 0, true)
    },
    { immediate: true },
  )

  const handlePlayNext = () => {
    void playNext()
  }
  const handlePlayPrev = () => {
    void playPrev()
  }

  const setPlayStatus = () => {
    setPlay(true)
  }
  const setPauseStatus = () => {
    setPlay(false)
    if (window.lx.isPlayedStop) pause()
  }

  const handleUpdatePlayInfo = () => {
    setTitle(musicInfo.id ? `${musicInfo.name} - ${musicInfo.singer}` : null)
  }

  watch(
    [() => musicInfo.id, () => musicInfo.name, () => musicInfo.singer],
    handleUpdatePlayInfo,
    { immediate: true },
  )

  const handleCanplay = () => {
    if (window.lx.isPlayedStop) {
      setPause()
    }
  }
  const handleEnded = () => {
    // setTimeout(() => {
    setAllStatus(t('player__end'))
    if (window.lx.isPlayedStop) {
      console.log('played stop')
      return
    }
    // resetPlayerMusicInfo()
    // window.app_event.stop()
    void playNext(true)
    // })
  }

  const setProgress = (time: number) => {
    window.app_event.setProgress(time)
  }
  const handleSeekforward = () => {
    const seekOffset = 5
    const curTime = getCurrentTime()
    const time = Math.min(getCurrentTime() + seekOffset, getDuration())
    if (Math.trunc(curTime) == Math.trunc(time)) return
    setProgress(time)
  }
  const handleSeekbackward = () => {
    const seekOffset = 5
    const curTime = getCurrentTime()
    const time = Math.max(getCurrentTime() - seekOffset, 0)
    if (Math.trunc(curTime) == Math.trunc(time)) return
    setProgress(time)
  }

  const setStopStatus = () => {
    setPlay(false)
    setTitle(null)
    setAllStatus('')
    setStop()
  }

  watch(() => appSetting['player.togglePlayMethod'], (newValue, oldValue) => {
    // setLoopPlay(newValue == 'singleLoop')
    if (playedList.length) clearPlayedList()
    handleTogglePlayMethodChange(newValue, oldValue)
  })

  let queueSyncScheduled = false
  const scheduleQueueSync = () => {
    if (queueSyncScheduled) return
    queueSyncScheduled = true
    queueMicrotask(() => {
      queueSyncScheduled = false
      syncQueueToRust()
    })
  }
  watch(
    [
      () => playerListRevision.value,
      () => playInfo.playerListId,
      () => playInfo.playerPlayIndex,
      () => playInfo.playIndex,
      () => tempPlayList.length,
      () => playMusicInfo.musicInfo?.id,
      () => playMusicInfo.listId,
      () => playMusicInfo.isTempPlay,
      () => musicInfo.pic,
      () => appSetting['player.togglePlayMethod'],
      () => appSetting['player.playQuality'],
      () => qualityList.value,
    ],
    scheduleQueueSync,
  )

  // setLoopPlay(appSetting['player.togglePlayMethod'] == 'singleLoop')


  window.key_event.on(HOTKEY_PLAYER.next.action, handlePlayNext)
  window.key_event.on(HOTKEY_PLAYER.prev.action, handlePlayPrev)
  window.key_event.on(HOTKEY_PLAYER.toggle_play.action, togglePlay)
  window.key_event.on(HOTKEY_PLAYER.music_love.action, collectMusic)
  window.key_event.on(HOTKEY_PLAYER.music_unlove.action, uncollectMusic)
  window.key_event.on(HOTKEY_PLAYER.music_dislike.action, dislikeMusic)
  window.key_event.on(HOTKEY_PLAYER.seekbackward.action, handleSeekbackward)
  window.key_event.on(HOTKEY_PLAYER.seekforward.action, handleSeekforward)

  window.app_event.on('play', setPlayStatus)
  window.app_event.on('pause', setPauseStatus)
  window.app_event.on('error', setPauseStatus)
  window.app_event.on('stop', setStopStatus)
  window.app_event.on('musicToggled', handleUpdatePlayInfo)
  window.app_event.on('playerCanplay', handleCanplay)

  window.app_event.on('playerEnded', handleEnded)


  onBeforeUnmount(() => {
    offGapless()
    offAutoMixState()
    offAutoMixTransition()
    // eslint-disable-next-line @typescript-eslint/no-misused-promises
    window.key_event.off(HOTKEY_PLAYER.next.action, handlePlayNext)
    // eslint-disable-next-line @typescript-eslint/no-misused-promises
    window.key_event.off(HOTKEY_PLAYER.prev.action, handlePlayPrev)
    window.key_event.off(HOTKEY_PLAYER.toggle_play.action, togglePlay)
    window.key_event.off(HOTKEY_PLAYER.music_love.action, collectMusic)
    window.key_event.off(HOTKEY_PLAYER.music_unlove.action, uncollectMusic)
    window.key_event.off(HOTKEY_PLAYER.music_dislike.action, dislikeMusic)
    window.key_event.off(HOTKEY_PLAYER.seekbackward.action, handleSeekbackward)
    window.key_event.off(HOTKEY_PLAYER.seekforward.action, handleSeekforward)


    window.app_event.off('play', setPlayStatus)
    window.app_event.off('pause', setPauseStatus)
    window.app_event.off('error', setPauseStatus)
    window.app_event.off('stop', setStopStatus)
    window.app_event.off('musicToggled', handleUpdatePlayInfo)
    window.app_event.off('playerCanplay', handleCanplay)

    window.app_event.off('playerEnded', handleEnded)
  })
}
