<template>
  <div
    :class="[$style.fpsOverlay, { [$style.belowLeftControls]: hasLeftWindowControls }]"
    aria-hidden="true"
  >
    <div :class="$style.row">
      <span :class="[$style.dot, fpsToneClass]" />
      <span :class="$style.value">{{ fpsText }}</span>
      <span :class="$style.label">FPS</span>
    </div>
    <div :class="$style.row">
      <span :class="$style.label">LOW</span>
      <span :class="[$style.value, $style.lowValue, lowToneClass]">{{ lowFpsText }}</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useCssModule } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import { appSetting } from '@renderer/store/setting'
import { isWindowVisible, onWindowSleep, onWindowWake } from '@renderer/core/windowLifecycle'

const MAX_SAMPLES = 180
const REPORT_INTERVAL_MS = 500
const MAX_VALID_FRAME_MS = 1000

const cssModule = useCssModule()
const fps = ref<number | null>(null)
const lowFps = ref<number | null>(null)

const hasLeftWindowControls = computed(() => {
  return appSetting['common.controlBtnPosition'] == 'left' && !isFullscreen.value
})

const fpsText = computed(() => (fps.value == null ? '--' : String(fps.value)))
const lowFpsText = computed(() => (lowFps.value == null ? '--' : String(lowFps.value)))

const getToneClass = (value: number | null) => {
  if (value == null) return ''
  if (value >= 55) return cssModule.toneGood
  if (value >= 30) return cssModule.toneWarn
  return cssModule.toneBad
}

const fpsToneClass = computed(() => getToneClass(fps.value))
const lowToneClass = computed(() => getToneClass(lowFps.value))

const samples = new Float64Array(MAX_SAMPLES)
const sortScratch = new Float64Array(MAX_SAMPLES)
let sampleIndex = 0
let sampleCount = 0
let lastFrameTime = 0
let lastReportTime = 0
let windowFrames = 0
let windowElapsed = 0
let rafId = 0

const resetSamplingWindow = () => {
  sampleIndex = 0
  sampleCount = 0
  lastFrameTime = 0
  lastReportTime = 0
  windowFrames = 0
  windowElapsed = 0
}

const computeAndReport = () => {
  if (windowFrames <= 0 || windowElapsed <= 0 || sampleCount <= 0) return

  const currentFps = Math.min(999, Math.max(1, Math.round((windowFrames * 1000) / windowElapsed)))
  for (let i = 0; i < sampleCount; i++) {
    sortScratch[i] = samples[i]
  }
  sortScratch.subarray(0, sampleCount).sort()

  const lowCount = Math.max(1, Math.ceil(sampleCount * 0.01))
  let slowSum = 0
  for (let i = sampleCount - lowCount; i < sampleCount; i++) {
    slowSum += sortScratch[i]
  }
  const avgSlowMs = slowSum / lowCount
  const currentLowFps = Math.min(currentFps, Math.max(1, Math.round(1000 / avgSlowMs)))

  fps.value = currentFps
  lowFps.value = currentLowFps
}

const tick = (now: number) => {
  if (!isWindowVisible.value) {
    rafId = 0
    return
  }

  if (lastFrameTime > 0) {
    const dt = now - lastFrameTime
    if (dt > 0 && dt <= MAX_VALID_FRAME_MS) {
      samples[sampleIndex] = dt
      sampleIndex = (sampleIndex + 1) % MAX_SAMPLES
      if (sampleCount < MAX_SAMPLES) sampleCount++

      windowFrames++
      windowElapsed += dt

      if (lastReportTime === 0) {
        lastReportTime = now
      } else if (now - lastReportTime >= REPORT_INTERVAL_MS) {
        computeAndReport()
        windowFrames = 0
        windowElapsed = 0
        lastReportTime = now
      }
    } else if (dt > MAX_VALID_FRAME_MS) {
      resetSamplingWindow()
    }
  } else {
    lastReportTime = now
  }

  lastFrameTime = now
  rafId = window.requestAnimationFrame(tick)
}

const startLoop = () => {
  if (rafId || !isWindowVisible.value) return
  resetSamplingWindow()
  rafId = window.requestAnimationFrame(tick)
}

const stopLoop = () => {
  if (!rafId) return
  window.cancelAnimationFrame(rafId)
  rafId = 0
}

let removeSleepListener: (() => void) | null = null
let removeWakeListener: (() => void) | null = null

onMounted(() => {
  removeSleepListener = onWindowSleep(() => {
    stopLoop()
    resetSamplingWindow()
  })
  removeWakeListener = onWindowWake(() => {
    startLoop()
  })
  startLoop()
})

onBeforeUnmount(() => {
  stopLoop()
  if (removeSleepListener) {
    removeSleepListener()
    removeSleepListener = null
  }
  if (removeWakeListener) {
    removeWakeListener()
    removeWakeListener = null
  }
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.fpsOverlay {
  position: fixed;
  top: 10px;
  left: 10px;
  // Stay above PlayDetail (z-index 10) and its inner layers, below global toasts/menus (9400+).
  z-index: 2000;
  pointer-events: none;
  user-select: none;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 60px;
  padding: 4px 7px;
  border-radius: @radius-sm;
  background: rgba(16, 18, 22, 0.84);
  border: 1px solid rgba(255, 255, 255, 0.14);
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.24);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-variant-numeric: tabular-nums;
  line-height: 1.25;
  contain: layout style paint;
  transform: translateZ(0);
  will-change: transform;

  &.belowLeftControls {
    top: 42px;
  }
}

:global(html.transparent:not(.windowMaximized)) .fpsOverlay {
  top: 14px;
  left: 14px;

  &.belowLeftControls {
    top: 46px;
  }
}

.row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 5px;
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex: none;
  background-color: rgba(255, 255, 255, 0.45);

  &.toneGood {
    background-color: #34d399;
    box-shadow: 0 0 6px rgba(52, 211, 153, 0.6);
  }
  &.toneWarn {
    background-color: #fbbf24;
    box-shadow: 0 0 6px rgba(251, 191, 36, 0.6);
  }
  &.toneBad {
    background-color: #f87171;
    box-shadow: 0 0 6px rgba(248, 113, 113, 0.6);
  }
}

.value {
  font-size: 11px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.96);
}

.lowValue {
  font-weight: 600;
  color: rgba(226, 232, 240, 0.88);

  &.toneGood {
    color: #6ee7b7;
  }
  &.toneWarn {
    color: #fcd34d;
  }
  &.toneBad {
    color: #fca5a5;
  }
}

.label {
  font-size: 9px;
  font-weight: 600;
  letter-spacing: 0.4px;
  color: rgba(255, 255, 255, 0.56);
}
</style>
