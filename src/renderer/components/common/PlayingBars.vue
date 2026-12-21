<template>
  <span ref="wrapRef" :class="$style.bars" :style="wrapStyle" aria-hidden="true">
    <i
      v-for="idx in BAR_COUNT"
      :key="idx"
      ref="barRefs"
      :class="$style.bar"
    />
  </span>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { isPlay, isPlayerDetailCovered } from '@renderer/store/player/state'
import { isViewHibernated } from '@renderer/core/windowLifecycle'
import { isMotionEnabled, onMotionPreferenceChange } from '@renderer/utils/springMotion'

const BAR_COUNT = 6
const BEAT_INTERVAL_MS = 160
const PLAY_OMEGA = 8.95 / 0.325
const PLAY_ZETA = 0.83
const PAUSE_OMEGA = 8.95 / 0.60
const PAUSE_ZETA = 1.0
const SETTLE_POS = 0.0008
const SETTLE_VEL = 0.0016

const props = withDefaults(defineProps<{
  playing?: boolean
  size?: number
  rest?: number
  inPlayDetail?: boolean
}>(), {
  playing: undefined,
  size: 16,
  rest: 0.18,
  inPlayDetail: false,
})

const wrapRef = ref<HTMLElement | null>(null)
const isInViewport = ref(true)
const isDocVisible = ref(typeof document === 'undefined' ? true : !document.hidden)

const isVisibleActive = computed(() => {
  if (!isDocVisible.value || !isInViewport.value) return false
  if (!props.inPlayDetail && (isPlayerDetailCovered.value || isViewHibernated.value)) return false
  return true
})

const effectivePlaying = computed(() => (props.playing ?? isPlay.value) && isVisibleActive.value)
const wrapStyle = computed(() => ({
  width: `${props.size}px`,
  height: `${props.size}px`,
}))

const barRefs = ref<HTMLElement[]>([])

const levels = new Float64Array(BAR_COUNT)
const vels = new Float64Array(BAR_COUNT)
const targets = new Float64Array(BAR_COUNT)

let rafId = 0
let lastTime = 0
let beatTick = 0
let beatAccum = 0
let disposeMotionListener: (() => void) | null = null
let intersectionObserver: IntersectionObserver | null = null

const handleVisibilityChange = () => {
  isDocVisible.value = !document.hidden
}

const stepBarSpring = (
  pos: number,
  vel: number,
  target: number,
  dt: number,
  omega: number,
  zeta: number,
): [number, number] => {
  const disp = pos - target
  if (zeta >= 0.999) {
    const decay = Math.exp(-omega * dt)
    const k = vel + omega * disp
    return [
      target + decay * (disp + k * dt),
      decay * (vel - omega * k * dt),
    ]
  }
  const alpha = zeta * omega
  const wd = omega * Math.sqrt(1 - zeta * zeta)
  const decay = Math.exp(-alpha * dt)
  const cos = Math.cos(wd * dt)
  const sin = Math.sin(wd * dt)
  const b = (vel + alpha * disp) / wd
  return [
    target + decay * (disp * cos + b * sin),
    decay * (vel * cos - (alpha * b + wd * disp) * sin),
  ]
}

const computeBeatTargets = (tick: number) => {
  for (let i = 0; i < BAR_COUNT; i++) {
    const raw = Math.abs(0.6 * Math.sin(tick * 1.7 + i * 2.1) + 0.4 * Math.sin(tick * 0.9 + i * 1.3))
    targets[i] = 0.24 + 0.76 * raw
  }
}

const paintBars = () => {
  const els = barRefs.value
  for (let i = 0; i < BAR_COUNT; i++) {
    const el = els[i]
    if (!el) continue
    const lvl = Math.min(1, Math.max(0, levels[i]))
    const sy = 0.14 + 0.86 * lvl
    const sx = 1 + 0.145 * lvl
    el.style.transform = `scale3d(${sx.toFixed(3)}, ${sy.toFixed(3)}, 1)`
  }
}

const stopLoop = () => {
  if (rafId) {
    cancelAnimationFrame(rafId)
    rafId = 0
  }
  lastTime = 0
}

const applyStaticState = (active: boolean) => {
  const base = active ? 0.58 : props.rest
  for (let i = 0; i < BAR_COUNT; i++) {
    const silhouette = active ? base + ((i % 3) - 1) * 0.18 : props.rest
    levels[i] = Math.min(1, Math.max(0.12, silhouette))
    vels[i] = 0
    targets[i] = levels[i]
  }
  paintBars()
}

const tick = (now: number) => {
  if (!isMotionEnabled()) {
    stopLoop()
    applyStaticState(effectivePlaying.value)
    return
  }

  const dtMs = lastTime > 0 ? Math.min(50, Math.max(1, now - lastTime)) : 16.67
  lastTime = now
  const dt = dtMs / 1000
  const playing = effectivePlaying.value

  if (playing) {
    beatAccum += dtMs
    if (beatAccum >= BEAT_INTERVAL_MS) {
      beatAccum %= BEAT_INTERVAL_MS
      beatTick++
      computeBeatTargets(beatTick)
    }
  } else {
    for (let i = 0; i < BAR_COUNT; i++) targets[i] = props.rest
  }

  const omega = playing ? PLAY_OMEGA : PAUSE_OMEGA
  const zeta = playing ? PLAY_ZETA : PAUSE_ZETA
  let settled = !playing

  for (let i = 0; i < BAR_COUNT; i++) {
    const [nextPos, nextVel] = stepBarSpring(levels[i], vels[i], targets[i], dt, omega, zeta)
    levels[i] = nextPos
    vels[i] = nextVel
    if (Math.abs(nextPos - targets[i]) > SETTLE_POS || Math.abs(nextVel) > SETTLE_VEL) {
      settled = false
    }
  }

  paintBars()

  if (settled) {
    for (let i = 0; i < BAR_COUNT; i++) {
      levels[i] = targets[i]
      vels[i] = 0
    }
    paintBars()
    stopLoop()
    return
  }

  rafId = requestAnimationFrame(tick)
}

const ensureRunning = () => {
  if (!isMotionEnabled()) {
    stopLoop()
    applyStaticState(effectivePlaying.value)
    return
  }
  if (effectivePlaying.value) {
    computeBeatTargets(beatTick)
  }
  if (!rafId) {
    lastTime = 0
    rafId = requestAnimationFrame(tick)
  }
}

watch([effectivePlaying, isVisibleActive], ([, visible]) => {
  if (!visible) {
    stopLoop()
    return
  }
  ensureRunning()
})

onMounted(() => {
  applyStaticState(false)
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', handleVisibilityChange)
  }
  if (typeof IntersectionObserver !== 'undefined' && wrapRef.value) {
    intersectionObserver = new IntersectionObserver((entries) => {
      isInViewport.value = entries[0]?.isIntersecting ?? true
    }, { threshold: 0.01 })
    intersectionObserver.observe(wrapRef.value)
  }
  if (effectivePlaying.value) {
    beatTick = Math.floor(Math.random() * 12)
    ensureRunning()
  }
  disposeMotionListener = onMotionPreferenceChange(() => {
    ensureRunning()
  })
})

onBeforeUnmount(() => {
  stopLoop()
  if (typeof document !== 'undefined') {
    document.removeEventListener('visibilitychange', handleVisibilityChange)
  }
  intersectionObserver?.disconnect()
  intersectionObserver = null
  disposeMotionListener?.()
  disposeMotionListener = null
})
</script>

<style lang="less" module>
.bars {
  display: inline-flex;
  align-items: center;
  justify-content: space-between;
  gap: 1.5px;
  vertical-align: middle;
  pointer-events: none;
  contain: layout style;
}

.bar {
  display: block;
  width: 2px;
  height: 100%;
  border-radius: 999px;
  background-color: currentColor;
  transform-origin: center center;
  backface-visibility: hidden;
  will-change: transform;
}
</style>
