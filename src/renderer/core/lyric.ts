import Lyric from '@common/utils/lyric-font-player'
import { getCurrentTime as getPlayerCurrentTime } from '@renderer/plugins/player'
import { lyric, setLines, setOffset, setTempOffset, setText } from '@renderer/store/player/lyric'
import { isPlay, musicInfo } from '@renderer/store/player/state'
import { setStatusText } from '@renderer/store/player/action'
import { markRawList } from '@common/utils/vueTools'
import { invoke } from '@tauri-apps/api/core'
import { appSetting } from '@renderer/store/setting'
import { onWindowSleep, onWindowWake } from '@renderer/core/windowLifecycle'
import { convertTtmlToLrc } from '@renderer/core/music/lyricProvider'

const getCurrentTime = () => {
  return getPlayerCurrentTime() * 1000
}

let lrc: Lyric

export const init = () => {
  lrc = new Lyric({
    shadowContent: false,
    onPlay(line, text) {
      setText(text, Math.max(line, 0))
      setStatusText(text)
      window.app_event.lyricLinePlay(text, line)
      // console.log(line, text)
    },
    onSetLyric(lines, offset) { // listening lyrics seting event
      // console.log(lines) // lines is array of all lyric text
      setLines(markRawList([...lines]))
      setText(lines[0]?.text ?? '', 0)
      setOffset(offset) // 歌词延迟
      setTempOffset(0) // 重置临时延迟
    },
    onUpdateLyric(lines) {
      setLines(markRawList([...lines]))
      setText(lines[0]?.text ?? '', 0)
    },
    rate: appSetting['player.playbackRate'],
    // offset: 80,
  })
  lrc.setLyric('')

  onWindowSleep(() => {
    if (!appSetting['player.isShowStatusBarLyric'] && !appSetting['openAPI.enable']) {
      lrc.pause()
    }
  })

  onWindowWake(() => {
    if (isPlay.value) {
      lrc.play(getCurrentTime())
    }
  })
}

let pendingOffsetSave: { id: string, offsetMs: number } | null = null
let lyricOffsetSaveTimer: ReturnType<typeof setTimeout> | null = null
const flushPendingOffsetSave = () => {
  if (lyricOffsetSaveTimer != null) {
    clearTimeout(lyricOffsetSaveTimer)
    lyricOffsetSaveTimer = null
  }
  const pending = pendingOffsetSave
  pendingOffsetSave = null
  if (!pending) return
  void invoke('lyric_offset_set', { id: pending.id, offsetMs: pending.offsetMs }).catch(() => {})
}
const persistLyricOffset = (id: string, offsetMs: number) => {
  if (pendingOffsetSave && pendingOffsetSave.id !== id) {
    // 切歌前把上一首尚未写入的偏移立即落库
    flushPendingOffsetSave()
  } else if (lyricOffsetSaveTimer != null) {
    clearTimeout(lyricOffsetSaveTimer)
    lyricOffsetSaveTimer = null
  }
  pendingOffsetSave = { id, offsetMs }
  lyricOffsetSaveTimer = setTimeout(flushPendingOffsetSave, 300)
}

export const setLyricOffset = (offset: number) => {
  const tempOffset = offset - lyric.offset
  setTempOffset(tempOffset)
  lrc.setOffset(tempOffset)
  if (musicInfo.id) persistLyricOffset(musicInfo.id, Math.round(tempOffset))

  if (isPlay.value) {
    const targetId = musicInfo.id
    setTimeout(() => {
      if (!isPlay.value || musicInfo.id !== targetId) return
      const time = getCurrentTime()
      lrc.play(time)
    })
  }
}

export const setPlaybackRate = (rate: number) => {
  lrc.setPlaybackRate(rate)

  if (isPlay.value) {
    const targetId = musicInfo.id
    setTimeout(() => {
      if (!isPlay.value || musicInfo.id !== targetId) return
      const time = getCurrentTime()
      lrc.play(time)
    })
  }
}

const findLineIndexAt = (timeMs: number): number => {
  const lines = lyric.lines
  if (!lines.length) return -1
  if (timeMs < lines[0].time) return -1
  let low = 0
  let high = lines.length - 1
  let result = -1
  while (low <= high) {
    const mid = (low + high) >> 1
    if (lines[mid].time <= timeMs) {
      result = mid
      low = mid + 1
    } else {
      high = mid - 1
    }
  }
  return result
}

const syncLineToTime = (timeMs: number) => {
  const effective = timeMs + (lyric.offset || 0) + (lyric.tempOffset || 0)
  const idx = findLineIndexAt(effective)
  setText(idx >= 0 ? (lyric.lines[idx]?.text ?? '') : '', Math.max(idx, 0))
}

export const setLyric = () => {
  if (!musicInfo.id) return
  const extendedLyrics = []
  if (appSetting['player.isShowLyricRoma'] && musicInfo.rlrc) extendedLyrics.push(musicInfo.rlrc)
  if (appSetting['player.isShowLyricTranslation'] && musicInfo.tlrc) extendedLyrics.push(musicInfo.tlrc)
  if (appSetting['player.isSwapLyricTranslationAndRoma']) extendedLyrics.reverse()

  let primaryLrc = ''
  const rawTtml = musicInfo.ttml ?? ''
  if (rawTtml.trim()) primaryLrc = convertTtmlToLrc(rawTtml)
  if (!primaryLrc) {
    primaryLrc = appSetting['player.isPlayLxlrc'] && musicInfo.lxlrc ? musicInfo.lxlrc : (musicInfo.lrc || '')
  }

  if (primaryLrc) {
    lrc.setLyric(primaryLrc, extendedLyrics)
    const targetId = musicInfo.id
    void invoke<number>('lyric_offset_get', { id: targetId }).then(savedOffset => {
      if (musicInfo.id !== targetId) return
      if (typeof savedOffset === 'number' && Number.isFinite(savedOffset) && savedOffset !== 0) {
        setTempOffset(savedOffset)
        lrc.setOffset(savedOffset)
      }
      if (isPlay.value) {
        const time = getCurrentTime()
        lrc.play(time)
      } else {
        syncLineToTime(getCurrentTime())
      }
    }).catch(() => {})
  } else {
    lrc.setLyric('')
    setLines([])
    setText('', 0)
  }

  if (isPlay.value) {
    const targetId = musicInfo.id
    setTimeout(() => {
      if (!isPlay.value || musicInfo.id !== targetId) return
      const time = getCurrentTime()
      lrc.play(time)
    })
  } else {
    syncLineToTime(getCurrentTime())
  }
}

export const seek = (timeSec: number) => {
  const timeMs = Math.max(0, (Number.isFinite(timeSec) ? timeSec : 0) * 1000)
  if (isPlay.value) {
    lrc.play(timeMs)
  } else {
    syncLineToTime(timeMs)
  }
}

export const setDisabledAutoPause = (disabledAutoPause: boolean) => {
  lrc.setDisabledAutoPause(disabledAutoPause)
}

let sources = new Map<string, boolean>()
let prevDisabled = false
export const setDisableAutoPauseBySource = (disabled: boolean, source: string) => {
  sources.set(source, disabled)
  const currentDisabled = Array.from(sources.values()).some(e => e)
  if (prevDisabled == currentDisabled) return
  prevDisabled = currentDisabled
  setDisabledAutoPause(currentDisabled)
}


export const play = () => {
  // if (!musicInfo.lrc) return
  const currentTime = getCurrentTime()
  lrc.play(currentTime)
}

export const pause = () => {
  lrc.pause()
}

export const stop = () => {
  lrc.setLyric('')
  setLines([])
  setText('', 0)
}
