<template>
  <div
    ref="trackRef"
    :class="[$style.scrubber, { [$style.dragging]: isDragging }]"
    role="slider"
    aria-label="时间轴快速定位"
    :aria-valuemin="0"
    :aria-valuemax="100"
    :aria-valuenow="Math.round(clampedRatio * 100)"
    @pointerdown="handlePointerDown"
    @pointermove="handlePointerMove"
    @pointerup="handlePointerUp"
    @pointercancel="handlePointerUp"
  >
    <div :class="$style.ruler">
      <div
        :class="$style.pointerArrow"
        :style="{ transform: `translate3d(0, ${pointerY}px, 0)` }"
        aria-hidden="true"
      />

      <div :class="$style.ticksCol" aria-hidden="true">
        <span
          v-for="tick in ticks"
          :key="tick.index"
          :class="[$style.tick, { [$style.tickActive]: tick.isActive }]"
          :style="{
            width: `${tick.width}px`,
            opacity: tick.opacity,
          }"
        />
      </div>

      <div :class="$style.markersCol">
        <button
          v-for="m in visibleMarkers"
          :key="m.key"
          type="button"
          :class="$style.markerLabel"
          :style="{ transform: `translate3d(0, ${m.y}px, 0)` }"
          @pointerdown.stop
          @click.stop="emit('scrub', m.ratio)"
        >
          {{ m.label }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from '@common/utils/vueTools'

export interface ScrubberMarker {
  label: string
  ratio: number
}

const TICK_COUNT = 56
const TICK_STEP = 8 // 2px tick + 6px gap = 8px per tick (total ~448px)
const RULER_HEIGHT = (TICK_COUNT - 1) * TICK_STEP

const props = withDefaults(defineProps<{
  markers?: ScrubberMarker[]
  scrollRatio?: number
}>(), {
  markers: () => [],
  scrollRatio: 0,
})

const emit = defineEmits<{
  scrub: [ratio: number]
}>()

const trackRef = ref<HTMLElement | null>(null)
const isDragging = ref(false)
let activePointerId: number | null = null
let rafId: number | null = null
let pendingRatio: number | null = null

const clampedRatio = computed(() => {
  const r = Number(props.scrollRatio)
  if (!Number.isFinite(r)) return 0
  return Math.max(0, Math.min(1, r))
})

const activeTickIndex = computed(() => clampedRatio.value * (TICK_COUNT - 1))
const pointerY = computed(() => Math.round(activeTickIndex.value * TICK_STEP * 10) / 10)

const ticks = computed(() => {
  const active = activeTickIndex.value
  const list: Array<{ index: number, width: number, opacity: number, isActive: boolean }> = []
  for (let i = 0; i < TICK_COUNT; i++) {
    const d = (i - active) * TICK_STEP
    const gauss = Math.exp(-(d * d) / (2 * 26 * 26))
    const width = Math.round((5 + 12 * gauss) * 10) / 10
    const isActive = Math.abs(i - active) < 0.6
    const opacity = isActive ? 0.98 : Math.round((0.26 + 0.56 * gauss) * 100) / 100
    list.push({ index: i, width, opacity, isActive })
  }
  return list
})

const visibleMarkers = computed(() => {
  const out: Array<{ key: string, label: string, ratio: number, y: number }> = []
  let lastY = -999
  for (let i = 0; i < props.markers.length; i++) {
    const m = props.markers[i]
    const ratio = Math.max(0, Math.min(1, m.ratio))
    const y = Math.round(ratio * RULER_HEIGHT)
    if (y - lastY < 30) continue
    lastY = y
    out.push({
      key: `${m.label}-${i}`,
      label: m.label,
      ratio,
      y,
    })
  }
  return out
})

const ratioFromClientY = (clientY: number): number => {
  const el = trackRef.value
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  if (rect.height <= 0) return 0
  return Math.max(0, Math.min(1, (clientY - rect.top) / rect.height))
}

const flushScrub = () => {
  rafId = null
  if (pendingRatio == null) return
  const r = pendingRatio
  pendingRatio = null
  emit('scrub', r)
}

const scheduleScrub = (ratio: number) => {
  pendingRatio = ratio
  if (rafId == null) {
    rafId = window.requestAnimationFrame(flushScrub)
  }
}

const handlePointerDown = (e: PointerEvent) => {
  if (e.button !== 0) return
  activePointerId = e.pointerId
  isDragging.value = true
  try {
    trackRef.value?.setPointerCapture(e.pointerId)
  } catch {
    // ignore capture failure
  }
  emit('scrub', ratioFromClientY(e.clientY))
}

const handlePointerMove = (e: PointerEvent) => {
  if (!isDragging.value || activePointerId !== e.pointerId) return
  scheduleScrub(ratioFromClientY(e.clientY))
}

const handlePointerUp = (e: PointerEvent) => {
  if (activePointerId !== e.pointerId) return
  isDragging.value = false
  activePointerId = null
  if (rafId != null) {
    window.cancelAnimationFrame(rafId)
    rafId = null
  }
  if (pendingRatio != null) {
    emit('scrub', pendingRatio)
    pendingRatio = null
  }
  try {
    trackRef.value?.releasePointerCapture(e.pointerId)
  } catch {
    // ignore
  }
}
</script>

<style lang="less" module>
.scrubber {
  position: relative;
  width: 54px;
  height: 448px;
  flex: none;
  user-select: none;
  touch-action: none;
  cursor: pointer;
}

.ruler {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: flex-start;
  justify-content: flex-end;
  padding-right: 18px;
  box-sizing: border-box;
}

.pointerArrow {
  position: absolute;
  left: 6px;
  top: -4px;
  width: 0;
  height: 0;
  border-top: 4px solid transparent;
  border-bottom: 4px solid transparent;
  border-left: 6px solid var(--color-font);
  pointer-events: none;
}

.ticksCol {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 6px;
  width: 20px;
}

.tick {
  display: block;
  height: 2px;
  border-radius: 999px;
  background-color: var(--color-font);
  pointer-events: none;
}

.tickActive {
  background-color: var(--color-font);
}

.markersCol {
  position: absolute;
  top: 0;
  right: 0;
  width: 16px;
  height: 100%;
}

.markerLabel {
  position: absolute;
  top: -2px;
  right: 0;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--color-font);
  opacity: 0.44;
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
  writing-mode: vertical-rl;
  letter-spacing: 0.02em;
  cursor: pointer;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    opacity: 0.92;
  }
}

.dragging {
  cursor: grabbing;
}
</style>
