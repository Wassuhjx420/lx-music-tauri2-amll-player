<template>
  <transition name="tips-fade" @after-leave="afterLeave">
    <div
      v-show="visible" ref="dom_tips" :style="{ left: position.left + 'px' , top: position.top + 'px', transform, maxWidth, }"
      :class="$style.tips" role="presentation"
    >
      {{ message }}
    </div>
  </transition>
</template>

<script>
export default {
  props: {
    afterLeave: {
      type: Function,
      default: () => {},
    },
  },
  data() {
    return {
      visible: false,
      message: '',
      position: {
        top: 0,
        left: 0,
      },
      transform: 'translate(0, 0)',
      maxWidth: '80%',
      cancel: null,
      setTips: null,
      aotoCloseTimer: null,
    }
  },
  watch: {
    message() {
      this.$nextTick(() => {
        if (!this.$refs.dom_tips) return
        this.maxWidth = this.handleGetMaxWidth(this.position.left) + 'px'
        void this.$refs.dom_tips.offsetWidth
        this.transform = `translate3d(${this.handleGetOffsetXY(this.position.left, this.position.top)}, 0)`
      })
    },
  },
  beforeUnmount() {
    const el = this.$el
    el.parentNode.removeChild(el)
  },
  methods: {
    handleGetMaxWidth(left) {
      const containerWidth = document.documentElement.clientWidth
      let maxWidth = containerWidth - left
      return (maxWidth > left ? maxWidth : left - 12) - 30
    },
    handleGetOffsetXY(left, top) {
      const tipsWidth = this.$refs.dom_tips.clientWidth
      const tipsHeight = this.$refs.dom_tips.clientHeight
      const dom_container = document.documentElement
      const containerWidth = dom_container.clientWidth
      const containerHeight = dom_container.clientHeight
      const offsetWidth = containerWidth - left - tipsWidth
      const offsetHeight = containerHeight - top - tipsHeight
      let x = 0
      let y = 0
      if (tipsWidth < left && containerWidth > tipsWidth && offsetWidth < 5) {
        x = -tipsWidth - 12
      }
      if (tipsHeight < top && containerHeight > tipsHeight && offsetHeight < 5) {
        y = -tipsHeight - 8
      }
      return `${x}px, ${y}px`
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.tips {
  position: fixed;
  line-height: 1.35;
  word-wrap: break-word;
  padding: 5px 11px;
  z-index: 10001;
  font-size: 12px;
  font-family: inherit;
  font-weight: 500;
  color: var(--color-font);
  border-radius: 9px;
  background-color: var(--color-content-background);
  background-color: color-mix(in srgb, var(--color-content-background, rgba(32, 32, 34, 1)) 95%, transparent);
  border: 0.5px solid color-mix(in srgb, var(--color-font, #fff) 15%, transparent);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.24), 0 2px 6px rgba(0, 0, 0, 0.12);
  overflow: hidden;
  pointer-events: none;
  white-space: pre-wrap;
  box-sizing: border-box;
  letter-spacing: -0.01em;
  -webkit-font-smoothing: antialiased;
  .mixin-motion-overlay();
}

:global(.tips-fade-enter-active) {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
}

:global(.tips-fade-leave-active) {
  transition: opacity var(--motion-dur-instant) var(--motion-ease-exit);
}

:global(.tips-fade-enter), :global(.tips-fade-enter-from), :global(.tips-fade-leave-to) {
  opacity: 0;
}
</style>
