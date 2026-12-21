import { watch } from '@common/utils/vueTools'
import {
  freqs,
  setBiquadBands,
  getBiquadFilter,
  setConvolver,
  setPannerSoundR,
  setPannerSpeed,
  startPanner,
  stopPanner,
  setConvolverMainGain,
  setConvolverSendGain,
  setPitchShifter,
} from '@renderer/plugins/player'

import { appSetting } from '@renderer/store/setting'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'

const IR_CACHE_LIMIT = 2
const cache = new Map<string, Uint8Array>()
// Insert with LRU eviction: the oldest entry sits at the head of Map iteration order
const setCacheEntry = (key: string, value: Uint8Array) => {
  if (cache.has(key)) cache.delete(key)
  while (cache.size >= IR_CACHE_LIMIT) {
    const oldestKey = cache.keys().next().value
    if (oldestKey === undefined) break
    cache.delete(oldestKey)
  }
  cache.set(key, value)
}
const clearUnusedSoundEffectCache = (keepFileName?: string) => {
  if (!keepFileName) {
    cache.clear()
    return
  }
  for (const key of cache.keys()) {
    if (key !== keepFileName) cache.delete(key)
  }
}
const handleTrimSoundEffectCache = () => {
  clearUnusedSoundEffectCache(appSetting['player.soundEffect.convolution.fileName'] || undefined)
}
onForegroundMemoryTrim(handleTrimSoundEffectCache)
onWindowDeepSleep(handleTrimSoundEffectCache)

const loadBuffer = async(name: string): Promise<Uint8Array> => {
  const cached = cache.get(name)
  if (cached) {
    // Refresh recency so the hit entry becomes the most recently used
    cache.delete(name)
    cache.set(name, cached)
    return cached
  }
  // eslint-disable-next-line @typescript-eslint/no-var-requires
  const path = require('@renderer/assets/medias/filters/' + name) as string
  const res = await fetch(path)
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} loading convolution IR: ${path}`)
  }
  const buf = await res.arrayBuffer()
  if (!buf || buf.byteLength === 0) {
    throw new Error('empty audio data: ' + path)
  }
  const bytes = new Uint8Array(buf)
  setCacheEntry(name, bytes)
  return bytes
}

export default () => {
  // console.log(appSetting['player.soundEffect.panner.enable'])
  if (appSetting['player.soundEffect.panner.enable']) startPanner()
  setPannerSoundR(appSetting['player.soundEffect.panner.soundR'] / 10)
  setPannerSpeed(2 * (appSetting['player.soundEffect.panner.speed'] / 10))
  if (freqs.some(v => appSetting[`player.soundEffect.biquadFilter.hz${v}`] != 0)) {
    setBiquadBands(freqs.map(item => appSetting[`player.soundEffect.biquadFilter.hz${item}`]))
  }
  if (appSetting['player.soundEffect.convolution.fileName']) {
    void loadBuffer(appSetting['player.soundEffect.convolution.fileName']).then((buffer) => {
      setConvolver(buffer, appSetting['player.soundEffect.convolution.mainGain'] / 10, appSetting['player.soundEffect.convolution.sendGain'] / 10)
    }).catch((err) => {
      console.error('load convolution IR failed:', err)
    })
  }
  if (appSetting['player.soundEffect.pitchShifter.playbackRate'] != 1) {
    setPitchShifter(appSetting['player.soundEffect.pitchShifter.playbackRate'])
  }


  watch(() => appSetting['player.soundEffect.panner.enable'], (enable) => {
    if (enable) {
      startPanner()
    } else {
      stopPanner()
    }
  })
  watch(() => appSetting['player.soundEffect.panner.soundR'], (soundR) => {
    setPannerSoundR(soundR / 10)
  })
  watch(() => appSetting['player.soundEffect.panner.speed'], (speed) => {
    setPannerSpeed(2 * (speed / 10))
  })
  watch(() => appSetting['player.soundEffect.convolution.fileName'], (fileName) => {
    setTimeout(() => {
      if (fileName) {
        void loadBuffer(fileName).then((buffer) => {
          setConvolver(buffer, appSetting['player.soundEffect.convolution.mainGain'] / 10, appSetting['player.soundEffect.convolution.sendGain'] / 10)
        })
      } else {
        setConvolver(null, 0, 0)
        cache.clear()
      }
    })
  })
  watch(() => appSetting['player.soundEffect.convolution.mainGain'], (mainGain) => {
    if (!appSetting['player.soundEffect.convolution.fileName']) return
    setConvolverMainGain(mainGain / 10)
  })
  watch(() => appSetting['player.soundEffect.convolution.sendGain'], (sendGain) => {
    if (!appSetting['player.soundEffect.convolution.fileName']) return
    setConvolverSendGain(sendGain / 10)
  })
  for (const item of freqs) {
    const key = `hz${item}` as const
    watch(() => appSetting[`player.soundEffect.biquadFilter.${key}`], (val) => {
      const bfs = getBiquadFilter()
      bfs.get(key)!.gain.value = val
    })
  }

  watch(() => appSetting['player.soundEffect.pitchShifter.playbackRate'], (playbackRate) => {
    setPitchShifter(playbackRate)
  })


  // window.key_event.on(HOTKEY_PLAYER.volume_up.action, hotkeyVolumeUp)
  // window.key_event.on(HOTKEY_PLAYER.volume_down.action, hotkeyVolumeDown)
  // window.app_event.on('setPlaybackRate', handleSetPlaybackRate)

  // onBeforeUnmount(() => {
  //   // window.key_event.off(HOTKEY_PLAYER.volume_up.action, hotkeyVolumeUp)
  //   // window.key_event.off(HOTKEY_PLAYER.volume_down.action, hotkeyVolumeDown)
  //   window.app_event.off('setPlaybackRate', handleSetPlaybackRate)
  // })
}
