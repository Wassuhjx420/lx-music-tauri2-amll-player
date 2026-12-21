<template>
  <span :class="$style.wrap" :style="{ '--heart-burst-color': burstColor }">
    <span ref="ringRef" :class="$style.ring" aria-hidden="true" />
    <span v-if="particles" :class="$style.sparks" aria-hidden="true">
      <i
        v-for="n in SPARK_COUNT"
        :key="n"
        ref="sparkRefs"
        :class="n % 2 === 0 ? $style.sparkAlt : ''"
      />
    </span>
    <span ref="iconWrapRef" :class="$style.iconWrap">
      <Heart
        :size="size"
        :stroke-width="strokeWidth"
        :fill="loved ? 'currentColor' : 'none'"
        aria-hidden="true"
      />
    </span>
  </span>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from '@common/utils/vueTools'
import { Heart } from '@lucide/vue'
import { animateElement } from '@renderer/utils/springMotion'

const SPARK_COUNT = 6

withDefaults(defineProps<{
  loved: boolean
  size?: number
  strokeWidth?: number
  burstColor?: string
  particles?: boolean
}>(), {
  size: 18,
  strokeWidth: 2,
  burstColor: 'var(--ym-heart, #ff3b5c)',
  particles: true,
})

const iconWrapRef = ref<HTMLElement | null>(null)
const ringRef = ref<HTMLElement | null>(null)
const sparkRefs = ref<HTMLElement[]>([])

let activeAnimations: Animation[] = []

const cancelAnimations = () => {
  for (const anim of activeAnimations) {
    anim.cancel()
  }
  activeAnimations = []
}

const trackAnim = (anim: Animation | null) => {
  if (!anim) return
  activeAnimations.push(anim)
  anim.onfinish = () => {
    const idx = activeAnimations.indexOf(anim)
    if (idx >= 0) activeAnimations.splice(idx, 1)
  }
}

const playBurst = (liking: boolean) => {
  cancelAnimations()

  if (!liking) {
    trackAnim(animateElement(
      iconWrapRef.value,
      [
        { transform: 'scale(1)' },
        { transform: 'scale(0.84)', offset: 0.42 },
        { transform: 'scale(1)' },
      ],
      { duration: 210, easing: 'ease-out' },
    ))
    return
  }

  trackAnim(animateElement(
    iconWrapRef.value,
    [
      { transform: 'scale(1)' },
      { transform: 'scale(0.72)', offset: 0.22 },
      { transform: 'scale(1.24)', offset: 0.56 },
      { transform: 'scale(0.95)', offset: 0.82 },
      { transform: 'scale(1)' },
    ],
    { duration: 460, easing: 'cubic-bezier(0.2, 0.7, 0.3, 1)' },
  ))

  trackAnim(animateElement(
    ringRef.value,
    [
      { transform: 'scale(0.45)', opacity: 0.78 },
      { transform: 'scale(1.65)', opacity: 0 },
    ],
    { duration: 440, easing: 'cubic-bezier(0.2, 0.7, 0.3, 1)' },
  ))

  sparkRefs.value.forEach((sparkEl, index) => {
    if (!sparkEl) return
    const angle = (index / SPARK_COUNT) * Math.PI * 2 + 0.28
    const distance = index % 2 === 0 ? 20 : 16
    const tx = (Math.cos(angle) * distance).toFixed(2)
    const ty = (Math.sin(angle) * distance).toFixed(2)
    trackAnim(animateElement(
      sparkEl,
      [
        { transform: 'translate3d(0, 0, 0) scale(1)', opacity: 0.92 },
        { transform: `translate3d(${tx}px, ${ty}px, 0) scale(0.2)`, opacity: 0 },
      ],
      { duration: 460, delay: 40, easing: 'cubic-bezier(0.15, 0.75, 0.3, 1)' },
    ))
  })
}

defineExpose({
  playBurst,
})

onBeforeUnmount(cancelAnimations)
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 0;
}

.iconWrap {
  .mixin-motion-icon-wrap();
  position: relative;
  z-index: 1;
}

.ring {
  position: absolute;
  inset: -4px;
  border-radius: 50%;
  border: 1.5px solid var(--heart-burst-color);
  opacity: 0;
  pointer-events: none;
}

.sparks {
  position: absolute;
  inset: 0;
  pointer-events: none;

  i {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 3.5px;
    height: 3.5px;
    margin: -1.75px;
    border-radius: 50%;
    background-color: var(--heart-burst-color);
    opacity: 0;
    pointer-events: none;
  }

  .sparkAlt {
    width: 2.5px;
    height: 2.5px;
    margin: -1.25px;
    background-color: currentColor;
  }
}
</style>
