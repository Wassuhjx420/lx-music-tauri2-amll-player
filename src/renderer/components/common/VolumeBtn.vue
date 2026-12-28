<template>
  <div
    v-if="pill"
    ref="pillWrapRef"
    :class="[$style.btnContent, $style.pillWrap, { [$style.pillWrapCover]: onCover, [$style.pillWrapMuted]: isMutedEffective }]"
    ignore-tip
  >
    <div
      ref="capsuleRef"
      :class="[
        $style.volCapsule,
        {
          [$style.expanded]: isExpanded,
          [$style.dragging]: isDragging,
          [$style.onCover]: onCover,
          [$style.mutedPill]: isMutedEffective,
        },
      ]"
      role="slider"
      tabindex="0"
      ignore-tip
      :aria-valuemin="0"
      :aria-valuemax="100"
      :aria-valuenow="volumePercent"
      :aria-label="isMute ? $t('player__volume_muted') : `${$t('player__volume')}${volumePercent}%`"
      @pointerenter="handlePointerEnter"
      @pointerleave="handlePointerLeave"
      @wheel.prevent="handleWheel"
      @keydown="handleKeydown"
    >
      <div :class="$style.volBaseTrigger" aria-hidden="true" />
      <div :class="[$style.volFill, { [$style.volFillSmooth]: !isDragging }]" :style="fillStyle" aria-hidden="true" />
      <div v-if="isDragging" :class="$style.volDragLine" :style="dragLineStyle" aria-hidden="true" />
      <span :class="[$style.volNumber, { [$style.volNumberOnFill]: onCover && effectiveVolume > 0.72 }]" aria-hidden="true">
        {{ isMutedEffective ? '0' : volumePercent }}
      </span>
    </div>
    <span :class="$style.volIconLayer" aria-hidden="true">
      <svg-icon :name="icon" :class="{ [$style.volIconOpticalShift]: isSingleWaveIcon }" />
    </span>
    <span
      v-if="onCover"
      :class="[$style.volIconInverted, { [$style.volIconInvertedDragging]: isDragging }]"
      :style="invertedIconClipStyle"
      aria-hidden="true"
    >
      <svg-icon :name="icon" :class="{ [$style.volIconOpticalShift]: isSingleWaveIcon }" />
    </span>
  </div>
  <material-popup-btn v-else :class="$style.btnContent">
    <button
      type="button"
      :class="$style.btn"
      :aria-label="isMute ? $t('player__volume_muted') : `${$t('player__volume')}${volumePercent}%`"
      @wheel.prevent="handleWheel"
    >
      <svg-icon :name="icon" :class="{ [$style.volIconOpticalShift]: isSingleWaveIcon }" />
    </button>
    <template #content>
      <div :class="$style.setting">
        <div :class="$style.info">
          <span><common-odometer-number :value="volumePercent" :overshoot="true" />%</span>
          <base-checkbox
            id="player__volume_mute"
            :model-value="isMute"
            :label="$t('player__volume_mute_label')"
            @update:model-value="saveVolumeIsMute($event)"
          />
        </div>
        <base-slider-bar :class="$style.slider" :value="volume" :min="0" :max="1" :step="0.01" @change="handleUpdateVolume" />
      </div>
    </template>
  </material-popup-btn>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { saveVolumeIsMute } from '@renderer/store/setting'
import { volume, isMute } from '@renderer/store/player/volume'
import { bindDrag } from '@renderer/utils/springMotion'

const BASE_ROOT_FONT_SIZE = 16
const CAPSULE_EXPANDED_HEIGHT = 160
const MUTE_HITBOX_HALF_PX = 15

const getRootFontSize = () => {
  if (typeof document === 'undefined') return BASE_ROOT_FONT_SIZE
  const fontSize = parseFloat(getComputedStyle(document.documentElement).fontSize)
  return Number.isFinite(fontSize) && fontSize > 0 ? fontSize : BASE_ROOT_FONT_SIZE
}

// CSS 160px 会被 postcss-pxtorem 编译为 10rem，按实时 rootFontSize 换算展开高度
const getExpandedHeightPx = () => CAPSULE_EXPANDED_HEIGHT * (getRootFontSize() / BASE_ROOT_FONT_SIZE)

const props = defineProps({
  pill: {
    type: Boolean,
    default: false,
  },
  onCover: {
    type: Boolean,
    default: false,
  },
})

const capsuleRef = ref(null)
const pillWrapRef = ref(null)
const baseHeight = ref(props.onCover ? 56 : 64)
const isHovered = ref(false)
const isDragging = ref(false)
let disposeDrag = null

const isExpanded = computed(() => isHovered.value || isDragging.value)
const effectiveVolume = computed(() => (isMute.value ? 0 : Math.min(1, Math.max(0, volume.value || 0))))
const isMutedEffective = computed(() => isMute.value || effectiveVolume.value <= 0)
const volumePercent = computed(() => Math.round(effectiveVolume.value * 100))

const setClampedVolume = (nextVal) => {
  const clamped = Math.round(Math.min(1, Math.max(0, nextVal)) * 100) / 100
  if (isMute.value && clamped > 0) saveVolumeIsMute(false)
  window.app_event.setVolume(clamped)
}

const setVolumeFromClientY = (clientY) => {
  const el = capsuleRef.value
  if (!el) return
  const rect = el.getBoundingClientRect()
  const height = getExpandedHeightPx()
  if (height <= 0) return
  const ratio = (rect.bottom - clientY) / height
  setClampedVolume(ratio)
}

const handlePointerEnter = () => {
  isHovered.value = true
}

const handlePointerLeave = () => {
  isHovered.value = false
}

const WHEEL_STEP = 0.03
const TOUCHPAD_STEP = 0.01
const TOUCHPAD_PX_PER_STEP = 24
const WHEEL_NOTCH_THRESHOLD = 50
let wheelAccum = 0
let wheelResetTimer = null

const clearWheelAccum = () => {
  wheelAccum = 0
  if (wheelResetTimer) {
    clearTimeout(wheelResetTimer)
    wheelResetTimer = null
  }
}

const handleWheel = (event) => {
  if (!event.deltaY) return
  if (event.deltaMode !== 0 || Math.abs(event.deltaY) >= WHEEL_NOTCH_THRESHOLD) {
    clearWheelAccum()
    const step = event.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP
    setClampedVolume(effectiveVolume.value + step)
    return
  }
  wheelAccum += event.deltaY
  if (wheelResetTimer) clearTimeout(wheelResetTimer)
  wheelResetTimer = setTimeout(() => {
    wheelAccum = 0
    wheelResetTimer = null
  }, 150)
  const steps = Math.trunc(wheelAccum / TOUCHPAD_PX_PER_STEP)
  if (steps !== 0) {
    wheelAccum -= steps * TOUCHPAD_PX_PER_STEP
    setClampedVolume(effectiveVolume.value - steps * TOUCHPAD_STEP)
  }
}

const handleKeydown = (event) => {
  if (event.key === 'ArrowUp' || event.key === 'ArrowRight') {
    event.preventDefault()
    setClampedVolume(effectiveVolume.value + 0.05)
  } else if (event.key === 'ArrowDown' || event.key === 'ArrowLeft') {
    event.preventDefault()
    setClampedVolume(effectiveVolume.value - 0.05)
  } else if (event.key === ' ' || event.key === 'Enter' || event.key === 'm' || event.key === 'M') {
    event.preventDefault()
    saveVolumeIsMute(!isMute.value)
  }
}

const handleUpdateVolume = (val) => {
  window.app_event.setVolume(val)
}

const setupCapsuleDrag = () => {
  disposeDrag?.()
  disposeDrag = null
  if (!props.pill || !capsuleRef.value) return
  let moved = false
  let downClientX = 0
  let downClientY = 0
  disposeDrag = bindDrag(capsuleRef.value, {
    axis: 'y',
    focusOnStart: false,
    start(event) {
      moved = false
      downClientX = event.clientX
      downClientY = event.clientY
      isDragging.value = true
    },
    move(event, delta) {
      if (Math.abs(delta.dy) > 3) moved = true
      if (moved) setVolumeFromClientY(event.clientY)
    },
    end(event, info) {
      isDragging.value = false
      if (!info.released) return
      const el = capsuleRef.value
      if (!moved && el) {
        const wrapRect = pillWrapRef.value?.getBoundingClientRect() ?? el.getBoundingClientRect()
        const releaseX = 'clientX' in event && typeof event.clientX === 'number' ? event.clientX : downClientX
        const releaseY = 'clientY' in event && typeof event.clientY === 'number' ? event.clientY : downClientY
        const iconCenterX = wrapRect.left + wrapRect.width / 2
        const iconCenterY = wrapRect.top + wrapRect.height / 2
        const muteHalf = MUTE_HITBOX_HALF_PX * (getRootFontSize() / BASE_ROOT_FONT_SIZE)
        const inMuteHitbox =
          Math.abs(releaseX - iconCenterX) <= muteHalf &&
          Math.abs(releaseY - iconCenterY) <= muteHalf
        if (inMuteHitbox) {
          saveVolumeIsMute(!isMute.value)
        } else {
          setVolumeFromClientY(releaseY)
        }
      }
    },
  })
}

onMounted(() => {
  baseHeight.value = pillWrapRef.value?.clientHeight || (props.onCover ? 56 : 64)
  setupCapsuleDrag()
})

watch(() => [props.pill, capsuleRef.value], () => {
  setupCapsuleDrag()
})

onBeforeUnmount(() => {
  clearWheelAccum()
  disposeDrag?.()
  disposeDrag = null
})

const fillStyle = computed(() => ({
  transform: `scale3d(1, ${effectiveVolume.value.toFixed(4)}, 1)`,
}))

const dragLineStyle = computed(() => {
  const h = getExpandedHeightPx()
  return {
    transform: `translate3d(0, ${(-effectiveVolume.value * h).toFixed(1)}px, 0)`,
  }
})

const invertedIconClipStyle = computed(() => {
  const baseH = pillWrapRef.value?.clientHeight || baseHeight.value
  const targetH = isExpanded.value ? getExpandedHeightPx() : baseH
  const fillH = targetH * effectiveVolume.value
  const topInset = Math.max(0, baseH - fillH)
  return {
    clipPath: `inset(${topInset.toFixed(2)}px 0 0 0)`,
  }
})

const icon = computed(() => {
  return isMute.value
    ? 'volume-mute-outline'
    : volume.value == 0
      ? 'volume-off-outline'
      : volume.value < 0.3
        ? 'volume-low-outline'
        : volume.value < 0.7
          ? 'volume-medium-outline'
          : 'volume-high-outline'
})
const isSingleWaveIcon = computed(() => icon.value === 'volume-low-outline' || icon.value === 'volume-medium-outline')
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btnContent {
  flex: none;
  display: inline-flex;
  align-items: center;

  &.pillWrap {
    position: relative;
    width: var(--ym-dock-pill-width, 3.25rem);
    height: var(--ym-dock-height, 4rem);
    border-radius: var(--ym-dock-radius, @radius-dock);
    box-shadow: var(--ui-shadow-playbar);
    z-index: 6;
  }

  &.pillWrapCover {
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
  }
}

.volBaseTrigger {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: var(--ym-dock-height, 4rem);
  z-index: 4;
  pointer-events: auto;
  cursor: pointer;
}

.volCapsule {
  position: absolute;
  left: 0;
  bottom: 0;
  width: 100%;
  z-index: 1;
  height: var(--ym-dock-height, 4rem);
  border-radius: var(--ym-dock-radius, @radius-dock);
  background-color: var(--ym-floating);
  color: var(--ym-ink);
  overflow: hidden;
  cursor: pointer;
  user-select: none;
  touch-action: none;
  outline: none;
  pointer-events: none;
  contain: layout style paint;
  backface-visibility: hidden;
  transition:
    height var(--motion-dur-seg) var(--motion-spring-12),
    background-color var(--motion-dur-fast-xs) ease;

  &.expanded {
    pointer-events: auto;
    height: 160px;
    background-color: var(--ym-surface);
    box-shadow: var(--ui-shadow-playbar);
  }

  &:focus-visible {
    box-shadow:
      inset 0 0 0 2px var(--color-primary-alpha-600),
      var(--ui-shadow-playbar);
  }

  &.dragging {
    cursor: ns-resize;
  }

  &.mutedPill {
    color: var(--ym-muted);
  }

  &.onCover {
    background-color: var(--pd-dock-pill, rgba(255, 255, 255, 0.14));
    color: #ffffff;

    &.expanded {
      background-color: var(--pd-dock-pill-hover, rgba(255, 255, 255, 0.22));
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
    }

    .volFill {
      background-color: rgba(255, 255, 255, 0.92);
    }

    .volNumber {
      color: rgba(255, 255, 255, 0.86);

      &.volNumberOnFill {
        color: #101014;
      }
    }
  }
}

:global(html.theme-dark) .volCapsule:not(.onCover).expanded {
  background-color: var(--ym-raised);
}

.volFill {
  position: absolute;
  inset: 0;
  transform-origin: center bottom;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  backface-visibility: hidden;
  z-index: 0;

  &.volFillSmooth {
    transition: transform var(--motion-dur-micro) ease, background-color var(--motion-dur-fast-xs) ease;
  }
}

.volDragLine {
  position: absolute;
  left: 12px;
  right: 12px;
  bottom: -1px;
  height: 2px;
  border-radius: 1px;
  background-color: var(--color-primary);
  pointer-events: none;
  z-index: 3;
}

.volNumber {
  position: absolute;
  top: 14px;
  left: 0;
  right: 0;
  z-index: 2;
  text-align: center;
  font-size: 13px;
  font-weight: 800;
  line-height: 1;
  color: var(--ym-muted);
  .mixin-tabular-nums();
  pointer-events: none;
  opacity: 0;
  transform: translate3d(0, 6px, 0);
  transition:
    opacity var(--motion-dur-micro) ease,
    transform var(--motion-dur-micro) ease,
    color var(--motion-dur-fast-xs) ease;

  .expanded & {
    opacity: 1;
    transform: translate3d(0, 0, 0);
    transition:
      opacity var(--motion-dur-quick) var(--motion-ease-out-cubic) 85ms,
      transform var(--motion-dur-quick) var(--motion-ease-out-cubic) 85ms,
      color var(--motion-dur-fast-xs) ease;
  }
}

.volIconLayer,
.volIconInverted {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  transform: translate3d(0, 0, 0);

  svg {
    width: 20px;
    height: 20px;
  }
}

.volIconOpticalShift {
  transform: translate3d(2px, 0, 0);
}

.volIconLayer {
  z-index: 2;
  color: var(--ym-ink);
}

.pillWrapMuted .volIconLayer {
  color: var(--ym-muted);
}

.pillWrapCover .volIconLayer {
  color: #ffffff;
}

.volIconInverted {
  z-index: 3;
  color: #101014;
  transition: clip-path var(--motion-dur-seg) var(--motion-spring-12);

  &.volIconInvertedDragging {
    transition: none;
  }
}

.btn {
  position: relative;
  color: var(--color-font);
  opacity: .75;
  justify-content: center;
  align-items: center;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition:
    color var(--motion-dur-fast-xs) ease,
    opacity var(--motion-dur-fast-xs) ease,
    background-color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.92);
  cursor: pointer;
  background-color: transparent;
  border: none;
  width: 30px;
  height: 30px;
  border-radius: @radius-sm;
  display: flex;
  padding: 0;
  outline: none;

  svg {
    width: 17px;
    height: 17px;
  }
  &:hover {
    opacity: 1;
    background-color: var(--ui-hover-surface);
  }
  &:active {
    opacity: 1;
    background-color: var(--ui-active-surface);
  }
}

.setting {
  display: flex;
  flex-flow: column nowrap;
  padding: 2px 3px;
  gap: 8px;
  width: 148px;
}

.info {
  display: flex;
  flex-flow: row nowrap;
  justify-content: space-between;
  align-items: center;
  font-size: 13px;
  span {
    line-height: 1.2;
  }
}

.slider {
  width: 100%;
}
</style>
