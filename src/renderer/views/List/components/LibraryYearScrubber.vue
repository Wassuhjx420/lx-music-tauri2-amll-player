<template>
  <div
    ref="trackRef"
    :class="[$style.scrubber, { [$style.dragging]: isDragging }]"
    role="slider"
    aria-label="时间轴快速定位"
    ignore-tip
    :aria-valuemin="0"
    :aria-valuemax="100"
    :aria-valuenow="Math.round(clampedRatio * 100)"
    @pointerdown="handlePointerDown"
    @pointermove="handlePointerMove"
    @pointerup="handlePointerUp"
    @pointercancel="handlePointerUp"
    @pointerleave="handlePointerLeave"
  >
    <div :class="$style.ruler">
      <div
        :class="$style.svgWrap"
        :style="{ width: `${SVG_WIDTH}px` }"
      >
        <svg
          :class="$style.ticksSvg"
          :width="SVG_WIDTH"
          :height="railHeight"
          :viewBox="`0 0 ${SVG_WIDTH} ${railHeight}`"
          aria-hidden="true"
        >
          <rect
            v-for="tick in ticks"
            :key="tick.index"
            :x="TICK_RIGHT - tick.width"
            :y="tick.cy - TICK_HEIGHT / 2"
            :width="tick.width"
            :height="TICK_HEIGHT"
            :rx="TICK_HEIGHT / 2"
            :ry="TICK_HEIGHT / 2"
            fill="currentColor"
            :fill-opacity="tick.opacity"
          />
          <polygon
            :points="trianglePoints"
            fill="currentColor"
          />
        </svg>

        <div
          v-if="displayHoverLabel"
          :class="[$style.hoverLabel, { [$style.hoverLabelVisible]: isHoverLabelVisible }]"
          :style="{
            right: `${SVG_WIDTH - HOVER_LABEL_RIGHT}px`,
            transform: `translate3d(0, ${displayHoverY}px, 0) translateY(-50%)`,
          }"
          aria-hidden="true"
        >
          {{ displayHoverLabel }}
        </div>
      </div>

      <div
        :class="$style.markersCol"
        :style="{ width: `${MARKERS_COL_WIDTH}px`, marginLeft: `${MARKERS_COL_GAP}px` }"
      >
        <button
          v-for="m in placedMarkers"
          :key="m.key"
          type="button"
          :class="$style.markerLabel"
          :style="{ transform: `translate3d(0, ${m.top}px, 0)` }"
          @pointerdown.stop
          @pointerenter="handleMarkerEnter(m)"
          @click.stop="emit('scrub', m.ratio)"
        >
          {{ m.label }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'

export interface ScrubberMarker {
  label: string
  ratio: number
  hoverLabel?: string
}

interface PlacedMarker {
  key: string
  label: string
  hoverLabel: string
  ratio: number
  tick: number
  top: number
  bottom: number
}

const TICK_COUNT = 56
const TICK_HEIGHT = 3
const TICK_RIGHT = 28
const SVG_WIDTH = 30
const TRI_BASE_X = 2
const TRI_TIP_X = 7
const TRI_HALF_H = 5
const HOVER_LABEL_RIGHT = 7
const MARKERS_COL_WIDTH = 16
const MARKERS_COL_GAP = 4
const LABEL_GAP = 6
const DEFAULT_RAIL_HEIGHT = 480

const props = withDefaults(defineProps<{
  markers?: ScrubberMarker[]
  scrollRatio?: number
  labelAt?: (ratio: number) => string
}>(), {
  markers: () => [],
  scrollRatio: 0,
  labelAt: undefined,
})

const emit = defineEmits<{
  scrub: [ratio: number]
}>()

const trackRef = ref<HTMLElement | null>(null)
const railHeight = ref(DEFAULT_RAIL_HEIGHT)
const isDragging = ref(false)
const hoverTick = ref<number | null>(null)
const hoverOverrideLabel = ref<string | null>(null)
const lastHoverY = ref(0)
const lastHoverLabel = ref('')

let activePointerId: number | null = null
let rafId: number | null = null
let pendingRatio: number | null = null
let resizeObserver: ResizeObserver | null = null

const clamp01 = (v: number): number => {
  if (!Number.isFinite(v)) return 0
  return Math.max(0, Math.min(1, v))
}

const clampedRatio = computed(() => clamp01(Number(props.scrollRatio)))

const tickStep = computed(() => Math.max(4, (railHeight.value - TICK_HEIGHT) / (TICK_COUNT - 1)))

const tickForRatio = (ratio: number): number => {
  return Math.max(0, Math.min(TICK_COUNT - 1, Math.round(clamp01(ratio) * (TICK_COUNT - 1))))
}

const ratioForTick = (tick: number): number => {
  return clamp01(tick / (TICK_COUNT - 1))
}

const yForTick = (tick: number): number => {
  return tick * tickStep.value + TICK_HEIGHT / 2
}

const curTick = computed(() => tickForRatio(clampedRatio.value))
const peakY = computed(() => yForTick(curTick.value))

const trianglePoints = computed(() => {
  const y = peakY.value
  return `${TRI_BASE_X},${y - TRI_HALF_H} ${TRI_BASE_X},${y + TRI_HALF_H} ${TRI_TIP_X},${y}`
})

const placedMarkers = computed<PlacedMarker[]>(() => {
  const out: PlacedMarker[] = []
  const height = railHeight.value
  for (let i = 0; i < props.markers.length; i++) {
    const m: ScrubberMarker = props.markers[i]
    const ratio = clamp01(m.ratio)
    const tick = tickForRatio(ratio)
    const cy = yForTick(tick)
    const estLen = Math.max(10, m.label.length * 6.5 + 3)
    const top = Math.max(0, Math.min(Math.max(0, height - estLen), Math.round(cy - estLen / 2)))
    const bottom = top + estLen
    if (out.some((p: PlacedMarker) => top < p.bottom + LABEL_GAP && bottom > p.top - LABEL_GAP)) {
      continue
    }
    out.push({
      key: `${m.label}-${i}`,
      label: m.label,
      hoverLabel: m.hoverLabel ?? m.label,
      ratio,
      tick,
      top,
      bottom,
    })
  }
  return out
})

const activeHoverTick = computed<number | null>(() => {
  if (isDragging.value) return null
  return hoverTick.value
})

const ticks = computed(() => {
  const cur = curTick.value
  const peak = peakY.value
  const hTick = activeHoverTick.value
  const list: Array<{ index: number, cy: number, width: number, opacity: number }> = []
  for (let i = 0; i < TICK_COUNT; i++) {
    const cy = yForTick(i)
    const d = cy - peak
    let width = 5 + 12 * Math.exp(-(d * d) / (2 * 26 * 26))
    let opacity = 0.28
    if (i === cur) {
      width = 17
      opacity = 1
    } else if (hTick != null && i === hTick) {
      width = 17
      opacity = 0.6
    }
    list.push({
      index: i,
      cy,
      width: Math.round(width * 10) / 10,
      opacity,
    })
  }
  return list
})

const resolvedHoverText = computed(() => {
  const hTick = activeHoverTick.value
  if (hTick == null || hTick === curTick.value) return ''
  if (hoverOverrideLabel.value) return hoverOverrideLabel.value
  const placed = placedMarkers.value.find((p: PlacedMarker) => p.tick === hTick)
  if (placed) return placed.hoverLabel
  return props.labelAt?.(ratioForTick(hTick)) ?? ''
})

const isHoverLabelVisible = computed(() => {
  return activeHoverTick.value != null && activeHoverTick.value !== curTick.value && resolvedHoverText.value.length > 0
})

watch(
  [isHoverLabelVisible, resolvedHoverText, activeHoverTick],
  ([visible, text, tick]) => {
    if (visible && tick != null) {
      lastHoverLabel.value = text
      lastHoverY.value = yForTick(tick)
    }
  },
)

const displayHoverLabel = computed(() => (isHoverLabelVisible.value ? resolvedHoverText.value : lastHoverLabel.value))

const displayHoverY = computed(() => {
  if (isHoverLabelVisible.value && activeHoverTick.value != null) {
    return yForTick(activeHoverTick.value)
  }
  return lastHoverY.value
})

const ratioFromClientY = (clientY: number): number => {
  const el = trackRef.value
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  const span = Math.max(1, rect.height - TICK_HEIGHT)
  return clamp01((clientY - rect.top - TICK_HEIGHT / 2) / span)
}

const tickFromClientY = (clientY: number): number => {
  const el = trackRef.value
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  const localY = clientY - rect.top
  return Math.max(0, Math.min(TICK_COUNT - 1, Math.round((localY - TICK_HEIGHT / 2) / tickStep.value)))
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

const handleMarkerEnter = (m: PlacedMarker) => {
  if (isDragging.value) return
  hoverTick.value = m.tick
  hoverOverrideLabel.value = m.hoverLabel
}

const handlePointerDown = (e: PointerEvent) => {
  if (e.button !== 0) return
  activePointerId = e.pointerId
  isDragging.value = true
  hoverTick.value = null
  hoverOverrideLabel.value = null
  try {
    trackRef.value?.setPointerCapture(e.pointerId)
  } catch {
    // ignore capture failure
  }
  const tick = tickFromClientY(e.clientY)
  const placed = placedMarkers.value.find((p: PlacedMarker) => p.tick === tick)
  emit('scrub', placed ? placed.ratio : ratioFromClientY(e.clientY))
}

const handlePointerMove = (e: PointerEvent) => {
  if (isDragging.value) {
    if (activePointerId !== e.pointerId) return
    scheduleScrub(ratioFromClientY(e.clientY))
    return
  }
  const el = trackRef.value
  if (!el) return
  const rect = el.getBoundingClientRect()
  const localX = e.clientX - rect.left
  if (localX <= SVG_WIDTH) {
    hoverOverrideLabel.value = null
    hoverTick.value = tickFromClientY(e.clientY)
  }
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

const handlePointerLeave = () => {
  if (!isDragging.value) {
    hoverTick.value = null
    hoverOverrideLabel.value = null
  }
}

const syncRailHeight = () => {
  const el = trackRef.value
  if (!el) return
  const h = Math.round(el.clientHeight)
  if (h > 40) railHeight.value = h
}

onMounted(() => {
  syncRailHeight()
  const el = trackRef.value
  if (el && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(syncRailHeight)
    resizeObserver.observe(el)
  }
})

onBeforeUnmount(() => {
  if (rafId != null) {
    window.cancelAnimationFrame(rafId)
    rafId = null
  }
  resizeObserver?.disconnect()
  resizeObserver = null
})
</script>

<style lang="less" module>
.scrubber {
  position: relative;
  height: 100%;
  max-height: 548px;
  min-height: 280px;
  flex: none;
  user-select: none;
  touch-action: none;
  cursor: pointer;
}

.ruler {
  position: relative;
  height: 100%;
  display: flex;
  align-items: flex-start;
  box-sizing: border-box;
}

.svgWrap {
  position: relative;
  height: 100%;
  flex: none;
  color: var(--color-font);
}

.ticksSvg {
  display: block;
  overflow: visible;
  pointer-events: none;
}

.hoverLabel {
  position: absolute;
  top: 0;
  font-size: 11px;
  font-weight: 600;
  line-height: 1;
  color: var(--color-font);
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);
}

.hoverLabelVisible {
  opacity: 0.9;
}

.markersCol {
  position: relative;
  height: 100%;
  flex: none;
}

.markerLabel {
  position: absolute;
  top: 0;
  left: 0;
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
