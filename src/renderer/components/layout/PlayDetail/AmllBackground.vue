<template>
  <div ref="root" :class="[$style.root, { [$style.visible]: canvasVisible }]" aria-hidden="true" />
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { onAudioLowFreq, setAudioSpectrumSubscription } from '@renderer/plugins/player'
import { isWindowVisible, onHeavyRenderPause, onWindowDeepSleep, onWindowSleep, onWindowWake } from '@renderer/core/windowLifecycle'
import {
  acquirePooledBackground,
  loadAmllCover,
  releasePooledBackground,
  type AmllIsolationBackground,
} from './amllIsolationBg'
import {
  acquirePooledTitaniumBackground,
  disposePooledTitaniumBackground,
  isTitaniumBackgroundSupported,
  releasePooledTitaniumBackground,
  type AmllTitaniumBackground,
} from './amllTitaniumBg'

type BgEngineKind = 'isolation' | 'titanium'

interface Props {
  album: string
  isPlaying: boolean
  hasLyric: boolean
  bgMode?: 'dynamic' | 'titanium' | 'static'
}

const props = withDefaults(defineProps<Props>(), {
  bgMode: 'dynamic',
})
const emit = defineEmits<{
  ready: [value: boolean]
  error: [error: unknown]
}>()

const root = ref<HTMLElement | null>(null)
const canvasVisible = ref(false)
let activeEngine: BgEngineKind | null = null
let isolationBg: AmllIsolationBackground | null = null
let titaniumBg: AmllTitaniumBackground | null = null
let hasFailed = false
let albumLoadId = 0
let albumAbortController: AbortController | null = null
let albumReady = false
let currentLowFreq = 0
let removeLowFreqListener: (() => void) | null = null
let isReducedMotion = false

const fail = (error: unknown) => {
  if (hasFailed) return
  hasFailed = true
  setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
  currentLowFreq = 0
  titaniumBg?.setLowFreqVolume(0)
  emit('ready', false)
  emit('error', error)
}

const isStaticBgMode = () => props.bgMode === 'static'

const resolveEngineKind = (): BgEngineKind => {
  return props.bgMode === 'titanium' && isTitaniumBackgroundSupported() ? 'titanium' : 'isolation'
}

const sampleLowFreq = (): number => {
  if (!albumReady || !props.isPlaying || !isWindowVisible.value || isReducedMotion || isStaticBgMode()) {
    return 0
  }
  return currentLowFreq
}

const pauseActiveEngine = () => {
  isolationBg?.pause()
  titaniumBg?.pause()
  titaniumBg?.setLowFreqVolume(0)
}

const setAlbum = async() => {
  const engine = activeEngine
  const currentIsolation = isolationBg
  const currentTitanium = titaniumBg
  if (engine === null || !props.album || hasFailed) return
  const currentBackground = engine === 'isolation' ? currentIsolation : currentTitanium
  if (!currentBackground) return

  albumAbortController?.abort()
  const controller = new AbortController()
  albumAbortController = controller
  const currentAlbum = props.album
  const currentLoadId = ++albumLoadId
  albumReady = false

  const isStale = () => {
    if (currentLoadId !== albumLoadId || hasFailed || controller.signal.aborted) return true
    if (activeEngine !== engine) return true
    return (engine === 'isolation' ? isolationBg : titaniumBg) !== currentBackground
  }

  let image: HTMLImageElement | null = null
  let blobUrl: string | null = null
  try {
    const loaded = await loadAmllCover(currentAlbum, controller.signal)
    image = loaded.image
    blobUrl = loaded.blobUrl
    if (isStale()) return
    await currentBackground.setAlbum(image, currentAlbum)
    if (isStale()) return
    albumReady = true
    syncPlayingState()
    canvasVisible.value = true
    emit('ready', true)
  } catch (error) {
    if (isStale()) return
    albumReady = false
    canvasVisible.value = false
    pauseActiveEngine()
    console.warn('[PlayDetail] AMLL cover load failed, using fallback background', error)
    emit('ready', false)
  } finally {
    if (albumAbortController === controller) albumAbortController = null
    if (image) {
      image.src = ''
      image.removeAttribute('src')
    }
    if (blobUrl) URL.revokeObjectURL(blobUrl)
  }
}

const syncPlayingState = () => {
  if (activeEngine === null || hasFailed) {
    setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
    currentLowFreq = 0
    titaniumBg?.setLowFreqVolume(0)
    return
  }
  if (!albumReady || !isWindowVisible.value) {
    setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
    currentLowFreq = 0
    pauseActiveEngine()
    return
  }

  try {
    const lowPower = isStaticBgMode()
    const isStatic = isReducedMotion || !props.isPlaying || lowPower
    if (isStatic) currentLowFreq = 0
    setAudioSpectrumSubscription('amll_bg', { lowFreq: !isStatic })
    if (isolationBg) {
      isolationBg.setLowPowerStatic(lowPower)
      isolationBg.setStaticMode(isStatic)
      isolationBg.resume()
    } else if (titaniumBg) {
      titaniumBg.setStaticMode(isStatic)
      titaniumBg.setLowFreqVolume(isStatic ? 0 : currentLowFreq)
      titaniumBg.resume()
    }
  } catch (error) {
    fail(error)
  }
}

const disposeBackground = (forceDispose = false) => {
  albumLoadId++
  albumAbortController?.abort()
  albumAbortController = null
  albumReady = false
  canvasVisible.value = false
  currentLowFreq = 0
  setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
  const iso = isolationBg
  const ti = titaniumBg
  isolationBg = null
  titaniumBg = null
  activeEngine = null
  if (iso) releasePooledBackground(iso, forceDispose)
  if (ti) releasePooledTitaniumBackground(ti, forceDispose)
  if (forceDispose) disposePooledTitaniumBackground()
  emit('ready', false)
}

const mountBackground = () => {
  if (activeEngine !== null || hasFailed || !root.value) return
  try {
    isReducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
    if (resolveEngineKind() === 'titanium') {
      let acquiredTi: AmllTitaniumBackground | null = null
      try {
        const bg = acquirePooledTitaniumBackground()
        acquiredTi = bg
        titaniumBg = bg
        activeEngine = 'titanium'
        bg.pause()
        bg.setLowFreqVolume(0)
        bg.setStaticMode(true)
        bg.setHasLyric(props.hasLyric)
        root.value.appendChild(bg.canvas)
        void setAlbum()
        return
      } catch (error) {
        console.warn('[PlayDetail] Titanium background unavailable, falling back to isolation background', error)
        if (acquiredTi) releasePooledTitaniumBackground(acquiredTi, true)
        titaniumBg = null
        activeEngine = null
      }
    }
    const bg = acquirePooledBackground({
      sampleLowFreq,
      onError: fail,
    })
    isolationBg = bg
    activeEngine = 'isolation'
    bg.setLowPowerStatic(isStaticBgMode())
    bg.setStaticMode(true)
    bg.setHasLyric(props.hasLyric)
    root.value.appendChild(bg.canvas)
    void setAlbum()
  } catch (error) {
    fail(error)
  }
}

let removeWindowSleepListener: (() => void) | null = null
let removeWindowDeepSleepListener: (() => void) | null = null
let removeWindowWakeListener: (() => void) | null = null
let removeHeavyPauseListener: (() => void) | null = null
let heavyResumeTimer: ReturnType<typeof setTimeout> | null = null
let mountRafId = 0

const cancelPendingMount = () => {
  if (mountRafId) {
    cancelAnimationFrame(mountRafId)
    mountRafId = 0
  }
}

onMounted(() => {
  try {
    if (!root.value) throw new Error('AMLL background root is unavailable')
    removeLowFreqListener = onAudioLowFreq((value) => {
      currentLowFreq = value
      if (titaniumBg && albumReady && props.isPlaying && isWindowVisible.value && !isReducedMotion) {
        titaniumBg.setLowFreqVolume(value)
      }
    })
    removeWindowSleepListener = onWindowSleep(() => {
      cancelPendingMount()
      currentLowFreq = 0
      setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
      pauseActiveEngine()
    })
    removeWindowDeepSleepListener = onWindowDeepSleep(() => {
      cancelPendingMount()
      disposeBackground(true)
    })
    removeWindowWakeListener = onWindowWake(() => {
      if (hasFailed) return
      if (activeEngine === null) {
        mountBackground()
      } else {
        syncPlayingState()
      }
    })
    removeHeavyPauseListener = onHeavyRenderPause(durationMs => {
      if (isStaticBgMode() || activeEngine === null || hasFailed) return
      currentLowFreq = 0
      pauseActiveEngine()
      if (heavyResumeTimer) clearTimeout(heavyResumeTimer)
      heavyResumeTimer = setTimeout(() => {
        heavyResumeTimer = null
        syncPlayingState()
      }, durationMs)
    })
    // Let AmllLyricPlayer render the first lyric frame before compiling WebGL shaders.
    mountRafId = requestAnimationFrame(() => {
      mountRafId = 0
      mountBackground()
    })
  } catch (error) {
    fail(error)
  }
})

watch(() => props.album, () => {
  void setAlbum()
})

watch(() => props.isPlaying, syncPlayingState)
watch(() => props.bgMode, () => {
  const nextEngine = resolveEngineKind()
  if (nextEngine === activeEngine && !hasFailed) {
    if (activeEngine !== null) syncPlayingState()
    return
  }
  if (activeEngine === null && !hasFailed) return
  // Switching renderer kinds: fully dispose the old engine so we never hold 2 WebGL contexts.
  disposeBackground(true)
  hasFailed = false
  mountBackground()
})
watch(() => props.hasLyric, hasLyric => {
  if (hasFailed) return
  if (isolationBg) isolationBg.setHasLyric(hasLyric)
  else titaniumBg?.setHasLyric(hasLyric)
})

onBeforeUnmount(() => {
  cancelPendingMount()
  setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
  if (removeLowFreqListener) {
    removeLowFreqListener()
    removeLowFreqListener = null
  }
  if (removeWindowSleepListener) {
    removeWindowSleepListener()
    removeWindowSleepListener = null
  }
  if (removeWindowDeepSleepListener) {
    removeWindowDeepSleepListener()
    removeWindowDeepSleepListener = null
  }
  if (removeWindowWakeListener) {
    removeWindowWakeListener()
    removeWindowWakeListener = null
  }
  if (removeHeavyPauseListener) {
    removeHeavyPauseListener()
    removeHeavyPauseListener = null
  }
  if (heavyResumeTimer) {
    clearTimeout(heavyResumeTimer)
    heavyResumeTimer = null
  }
  disposeBackground()
})
</script>

<style lang="less" module>
.root {
  position: absolute;
  inset: 0;
  z-index: 1;
  overflow: hidden;
  contain: strict;
  pointer-events: none;
  opacity: 0;
  transition: opacity .38s ease;

  &.visible {
    opacity: 1;
  }

  :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }
}
</style>
