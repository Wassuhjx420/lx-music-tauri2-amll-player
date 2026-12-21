<template>
  <div ref="dom_progress" :class="$style.progressMask" />
  <div :class="[$style.progress, className, { [$style.dragging]: dragging }]">
    <div :class="[$style.progressBar, $style.progressBar2, {[$style.barTransition]: isActiveTransition && !dragging}]" :style="{ transform: `scaleX(${progress || 0})` }" @transitionend="handleTransitionEnd" />
    <div v-show="dragging" :class="[$style.progressBar, $style.progressBar3]" :style="{ transform: `scaleX(${dragProgress || 0})` }" />
  </div>
  <div
    :class="[$style.thumb, { [$style.dragging]: dragging, [$style.barTransition]: isActiveTransition && !dragging }]"
    :style="{ left: `${((dragging ? dragProgress : progress) || 0) * 100}%` }"
  />
</template>

<script>
import { ref, onMounted, onBeforeUnmount } from '@common/utils/vueTools'
import { playProgress } from '@renderer/store/player/playProgress'
import { bindDrag } from '@renderer/utils/springMotion'

export default {
  props: {
    className: {
      type: String,
      default: '',
    },
    progress: {
      type: Number,
      required: true,
    },
    isActiveTransition: {
      type: Boolean,
      required: true,
    },
    handleTransitionEnd: {
      type: Function,
      required: true,
    },
  },
  setup() {
    const dom_progress = ref(null)
    const dragging = ref(false)
    const dragProgress = ref(0)
    let disposeDrag = null

    const computeRatio = clientX => {
      const el = dom_progress.value
      if (!el) return 0
      const rect = el.getBoundingClientRect()
      if (rect.width <= 0) return 0
      return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
    }

    const setProgress = num => {
      window.app_event.setProgress(num)
    }

    onMounted(() => {
      if (!dom_progress.value) return
      disposeDrag = bindDrag(dom_progress.value, {
        axis: 'x',
        focusOnStart: false,
        enabled: () => playProgress.maxPlayTime > 0,
        start(event) {
          dragging.value = true
          dragProgress.value = computeRatio(event.clientX)
        },
        move(event) {
          dragProgress.value = computeRatio(event.clientX)
        },
        end(_, info) {
          if (!dragging.value) return
          dragging.value = false
          if (info.released && playProgress.maxPlayTime > 0) {
            setProgress(dragProgress.value * playProgress.maxPlayTime)
          }
        },
      })
    })

    onBeforeUnmount(() => {
      disposeDrag?.()
      disposeDrag = null
    })

    return {
      dom_progress,
      dragging,
      dragProgress,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.progress {
  width: 100%;
  height: 4px;
  overflow: hidden;
  transform-origin: center center;
  transition: transform var(--motion-dur-fast) var(--motion-ease-out), background-color var(--motion-dur-fast) var(--motion-ease-out);
  background-color: var(--ui-track-bg);
  position: relative;
  border-radius: @radius-pill;

  &:hover, &.dragging {
    transform: scaleY(1.45);
  }
}

.thumb {
  position: absolute;
  top: 50%;
  width: 10px;
  height: 10px;
  margin-left: -5px;
  margin-top: -5px;
  border-radius: @radius-pill;
  background-color: var(--color-primary);
  border: 1.5px solid #fff;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
  pointer-events: none;
  opacity: 0.92;
  z-index: 1;
  transform: scale(0.82);
  .mixin-motion-crisp();
  transition:
    transform var(--motion-dur-press) var(--motion-spring-30),
    opacity var(--motion-dur-quick) var(--motion-ease-out);

  &.dragging {
    opacity: 1;
    transform: scale(1.36);
    box-shadow: 0 0 0 4px var(--color-primary-alpha-700), 0 2px 6px rgba(0, 0, 0, 0.3);
  }
}

.progressMask {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  z-index: 2;
  cursor: pointer;
  touch-action: pan-y;
}

.progressMask:hover ~ .progress {
  height: 6px;
}

.progressMask:hover ~ .thumb:not(.dragging) {
  opacity: 1;
  transform: scale(1.22);
}

.progressBar {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  transform-origin: 0;
  border-radius: @radius-pill;
}

.progressBar1 {
  background-color: var(--color-primary-alpha-700);
}

.progressBar2 {
  background-color: var(--color-primary);
  will-change: transform;
}

.progressBar3 {
  background-color: var(--color-primary-dark-100);
  opacity: 0.75;
}

.barTransition {
  transition-property: transform;
  transition-timing-function: ease-out;
  transition-duration: 0.18s;
}
</style>
