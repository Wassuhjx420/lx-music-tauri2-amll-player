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

interface Props {
  album: string
  isPlaying: boolean
  hasLyric: boolean
  bgMode?: 'dynamic' | 'static'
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
let background: AmllIsolationBackground | null = null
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
  emit('ready', false)
  emit('error', error)
}

const isStaticBgMode = () => props.bgMode === 'static'

const sampleLowFreq = (): number => {
  if (!albumReady || !props.isPlaying || !isWindowVisible.value || isReducedMotion || isStaticBgMode()) {
    return 0
  }
  return currentLowFreq
}

const setAlbum = async() => {
  if (!background || !props.album || hasFailed) return
  albumAbortController?.abort()
  const controller = new AbortController()
  albumAbortController = controller
  const currentBackground = background
  const currentAlbum = props.album
  const currentLoadId = ++albumLoadId
  albumReady = false

  let image: HTMLImageElement | null = null
  let blobUrl: string | null = null
  try {
    const loaded = await loadAmllCover(currentAlbum, controller.signal)
    image = loaded.image
    blobUrl = loaded.blobUrl
    if (background !== currentBackground || currentLoadId !== albumLoadId || hasFailed || controller.signal.aborted) return
    await currentBackground.setAlbum(image, currentAlbum)
    if (background !== currentBackground || currentLoadId !== albumLoadId || hasFailed || controller.signal.aborted) return
    albumReady = true
    syncPlayingState()
    canvasVisible.value = true
    emit('ready', true)
  } catch (error) {
    if (controller.signal.aborted || background !== currentBackground || currentLoadId !== albumLoadId || hasFailed) return
    albumReady = false
    canvasVisible.value = false
    currentBackground.pause()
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
  if (!background || hasFailed) {
    setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
    currentLowFreq = 0
    return
  }
  if (!albumReady || !isWindowVisible.value) {
    setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
    currentLowFreq = 0
    background.pause()
    return
  }

  try {
    const lowPower = isStaticBgMode()
    const isStatic = isReducedMotion || !props.isPlaying || lowPower
    if (isStatic) currentLowFreq = 0
    setAudioSpectrumSubscription('amll_bg', { lowFreq: !isStatic })
    background.setLowPowerStatic(lowPower)
    background.setStaticMode(isStatic)
    background.resume()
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
  const bg = background
  background = null
  releasePooledBackground(bg, forceDispose)
  emit('ready', false)
}

const mountBackground = () => {
  if (background != null || hasFailed || !root.value) return
  try {
    isReducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
    background = acquirePooledBackground({
      sampleLowFreq,
      onError: fail,
    })
    background.setLowPowerStatic(isStaticBgMode())
    background.setStaticMode(true)
    background.setHasLyric(props.hasLyric)
    root.value.appendChild(background.canvas)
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
    })
    removeWindowSleepListener = onWindowSleep(() => {
      cancelPendingMount()
      currentLowFreq = 0
      setAudioSpectrumSubscription('amll_bg', { lowFreq: false })
      background?.pause()
    })
    removeWindowDeepSleepListener = onWindowDeepSleep(() => {
      cancelPendingMount()
      disposeBackground(true)
    })
    removeWindowWakeListener = onWindowWake(() => {
      if (hasFailed) return
      if (!background) {
        mountBackground()
      } else {
        syncPlayingState()
      }
    })
    removeHeavyPauseListener = onHeavyRenderPause(durationMs => {
      if (isStaticBgMode() || !background || hasFailed) return
      background.pause()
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

watch(() => [props.isPlaying, props.bgMode], syncPlayingState)
watch(() => props.hasLyric, hasLyric => {
  if (!background || hasFailed) return
  background.setHasLyric(hasLyric)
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
