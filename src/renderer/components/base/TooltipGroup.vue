<template>
  <div
    ref="groupRef"
    :class="$style.group"
    data-tooltip-group
    ignore-tip
    @pointerover="handlePointerOver"
    @pointerleave="handlePointerLeave"
    @pointerdown="handlePointerDown"
    @focusin="handleFocusIn"
    @focusout="handleFocusOut"
  >
    <slot />
    <teleport to="#root">
      <div
        v-show="mountedBubble"
        ref="bubbleWrapRef"
        :class="$style.bubbleWrap"
        :style="wrapStyle"
        role="tooltip"
        :aria-hidden="!visible"
      >
        <div
          ref="bubbleCardRef"
          :class="[$style.bubbleCard, $style[placement], { [$style.cardVisible]: visible }]"
        >
          <span :class="$style.bubbleText">{{ text }}</span>
        </div>
      </div>
    </teleport>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from '@common/utils/vueTools'
import { isMotionEnabled, readMotionDurationMs } from '@renderer/utils/springMotion'

type Placement = 'top' | 'bottom' | 'left' | 'right'

const props = withDefaults(defineProps<{
  placement?: Placement
  offset?: number
  delay?: number
  selector?: string
}>(), {
  placement: 'top',
  offset: 10,
  delay: 90,
  selector: 'button[aria-label], a[aria-label], [role="tab"][aria-label], [data-tooltip]',
})

const groupRef = ref<HTMLElement | null>(null)
const bubbleWrapRef = ref<HTMLElement | null>(null)
const bubbleCardRef = ref<HTMLElement | null>(null)

const mountedBubble = ref(false)
const visible = ref(false)
const canTravel = ref(false)
const text = ref('')
const posX = ref(0)
const posY = ref(0)

let activeTrigger: HTMLElement | null = null
let showTimer: ReturnType<typeof setTimeout> | null = null
let hideCleanupTimer: ReturnType<typeof setTimeout> | null = null
let pointerSuppress = false
let positionRaf: number | null = null

const clearTimers = () => {
  if (showTimer != null) {
    clearTimeout(showTimer)
    showTimer = null
  }
  if (hideCleanupTimer != null) {
    clearTimeout(hideCleanupTimer)
    hideCleanupTimer = null
  }
  if (positionRaf != null) {
    cancelAnimationFrame(positionRaf)
    positionRaf = null
  }
}

const resolveTipText = (el: HTMLElement): string => {
  if (el.hasAttribute('title')) {
    const nativeTitle = el.getAttribute('title')?.trim() ?? ''
    el.removeAttribute('title')
    if (nativeTitle && !el.hasAttribute('data-tooltip')) {
      el.setAttribute('data-tooltip', nativeTitle)
    }
  }
  return (el.getAttribute('data-tooltip') ?? el.getAttribute('aria-label') ?? '').trim()
}

const findTrigger = (target: EventTarget | null): HTMLElement | null => {
  if (!(target instanceof Element) || !groupRef.value) return null
  const match = target.closest(props.selector)
  if (!(match instanceof HTMLElement) || !groupRef.value.contains(match)) return null
  if (match.hasAttribute('disabled') || match.getAttribute('aria-disabled') === 'true') return null
  if (match.closest('[data-popup-open="true"], [data-tooltip-ignore]')) return null
  if (match.hasAttribute('data-tooltip-ignore')) return null
  return match
}

const measureAndPlace = (trigger: HTMLElement, travel: boolean) => {
  const rootEl = document.getElementById('root')
  const wrapEl = bubbleWrapRef.value
  const cardEl = bubbleCardRef.value
  if (!rootEl || !wrapEl || !cardEl) return

  const rootRect = rootEl.getBoundingClientRect()
  const trigRect = trigger.getBoundingClientRect()
  const bubbleW = cardEl.offsetWidth
  const bubbleH = cardEl.offsetHeight
  const gap = props.offset

  let x = 0
  let y = 0

  if (props.placement === 'right') {
    x = trigRect.right - rootRect.left + gap
    y = trigRect.top - rootRect.top + trigRect.height / 2 - bubbleH / 2
  } else if (props.placement === 'left') {
    x = trigRect.left - rootRect.left - bubbleW - gap
    y = trigRect.top - rootRect.top + trigRect.height / 2 - bubbleH / 2
  } else if (props.placement === 'bottom') {
    x = trigRect.left - rootRect.left + trigRect.width / 2 - bubbleW / 2
    y = trigRect.bottom - rootRect.top + gap
  } else {
    x = trigRect.left - rootRect.left + trigRect.width / 2 - bubbleW / 2
    y = trigRect.top - rootRect.top - bubbleH - gap
  }

  const maxX = Math.max(8, rootRect.width - bubbleW - 8)
  const maxY = Math.max(8, rootRect.height - bubbleH - 8)
  x = Math.round(Math.min(maxX, Math.max(8, x)))
  y = Math.round(Math.min(maxY, Math.max(8, y)))

  canTravel.value = travel && isMotionEnabled()
  posX.value = x
  posY.value = y
}

const showForTrigger = (trigger: HTMLElement) => {
  if (hideCleanupTimer != null) {
    clearTimeout(hideCleanupTimer)
    hideCleanupTimer = null
  }
  const tipText = resolveTipText(trigger)
  if (!tipText) {
    hideTooltip()
    return
  }

  const alreadyVisible = visible.value
  activeTrigger = trigger
  text.value = tipText

  if (!mountedBubble.value) {
    mountedBubble.value = true
  }

  void nextTick(() => {
    if (activeTrigger !== trigger) return
    measureAndPlace(trigger, alreadyVisible)
    if (!alreadyVisible) {
      if (positionRaf != null) cancelAnimationFrame(positionRaf)
      positionRaf = requestAnimationFrame(() => {
        positionRaf = null
        if (activeTrigger === trigger) visible.value = true
      })
    } else {
      visible.value = true
    }
  })
}

const hideTooltip = () => {
  if (showTimer != null) {
    clearTimeout(showTimer)
    showTimer = null
  }
  if (positionRaf != null) {
    cancelAnimationFrame(positionRaf)
    positionRaf = null
  }
  activeTrigger = null
  canTravel.value = false
  if (!visible.value) return
  visible.value = false
  const outMs = readMotionDurationMs('--motion-dur-instant', 60)
  hideCleanupTimer = setTimeout(() => {
    hideCleanupTimer = null
    if (!visible.value) mountedBubble.value = false
  }, outMs + 24)
}

const scheduleShow = (trigger: HTMLElement) => {
  if (showTimer != null) {
    clearTimeout(showTimer)
    showTimer = null
  }
  if (visible.value || !isMotionEnabled()) {
    showForTrigger(trigger)
    return
  }
  showTimer = setTimeout(() => {
    showTimer = null
    showForTrigger(trigger)
  }, props.delay)
}

const handlePointerOver = (event: PointerEvent) => {
  pointerSuppress = false
  const trigger = findTrigger(event.target)
  if (!trigger) {
    if (visible.value) hideTooltip()
    return
  }
  if (trigger === activeTrigger && visible.value) return
  scheduleShow(trigger)
}

const handlePointerLeave = () => {
  pointerSuppress = false
  hideTooltip()
}

const handlePointerDown = () => {
  pointerSuppress = true
  hideTooltip()
}

const handleFocusIn = (event: FocusEvent) => {
  if (pointerSuppress) return
  const trigger = findTrigger(event.target)
  if (!trigger || !trigger.matches(':focus-visible')) return
  showForTrigger(trigger)
}

const handleFocusOut = (event: FocusEvent) => {
  const next = event.relatedTarget as Node | null
  if (next && groupRef.value?.contains(next)) {
    const nextTrigger = findTrigger(next)
    if (nextTrigger && nextTrigger.matches(':focus-visible')) {
      showForTrigger(nextTrigger)
      return
    }
  }
  hideTooltip()
}

const wrapStyle = computed(() => ({
  transform: `translate3d(${posX.value}px, ${posY.value}px, 0)`,
  transition: canTravel.value
    ? 'transform var(--motion-dur-quick) var(--motion-ease-out)'
    : 'none',
}))

const handleGlobalReset = () => {
  pointerSuppress = false
  hideTooltip()
}

onMounted(() => {
  window.addEventListener('blur', handleGlobalReset)
  window.addEventListener('lx:popup-open', handleGlobalReset)
  document.addEventListener('visibilitychange', handleGlobalReset)
})

onBeforeUnmount(() => {
  clearTimers()
  window.removeEventListener('blur', handleGlobalReset)
  window.removeEventListener('lx:popup-open', handleGlobalReset)
  document.removeEventListener('visibilitychange', handleGlobalReset)
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.group {
  display: contents;
}

.bubbleWrap {
  position: absolute;
  top: 0;
  left: 0;
  z-index: 10002;
  pointer-events: none;
  will-change: transform;
}

.bubbleCard {
  height: 30px;
  padding: 0 14px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: @radius-pill;
  background-color: var(--ym-tip, #2e2e33);
  color: #f7f7f8;
  border: none;
  box-shadow: 0 6px 16px rgba(0, 0, 0, 0.36);
  font-size: 12px;
  font-weight: 700;
  line-height: 1;
  white-space: nowrap;
  opacity: 0;
  transform: translate3d(0, 4px, 0);
  transition:
    opacity var(--motion-dur-instant) var(--motion-ease-exit),
    transform var(--motion-dur-instant) var(--motion-ease-exit);
  .mixin-motion-crisp();

  &.top {
    transform: translate3d(0, 4px, 0);
  }
  &.bottom {
    transform: translate3d(0, -4px, 0);
  }
  &.left {
    transform: translate3d(4px, 0, 0);
  }
  &.right {
    transform: translate3d(-4px, 0, 0);
  }

  &.cardVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0);
    transition:
      opacity var(--motion-dur-quick) var(--motion-ease-out),
      transform var(--motion-dur-quick) var(--motion-ease-out);
  }
}

.bubbleText {
  display: block;
  white-space: nowrap;
}
</style>
