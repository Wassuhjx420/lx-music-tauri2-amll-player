<template>
  <teleport :to="targetTeleport">
    <div v-if="showModal" ref="dom_container" :class="$style.container">
      <transition
        :enter-active-class="$style.backdropEnterActive"
        :leave-active-class="$style.backdropLeaveActive"
        :enter-from-class="$style.backdropHidden"
        :leave-to-class="$style.backdropHidden"
      >
        <div v-show="showContent" :class="[$style.modal, { [$style.darkBackdrop]: useDarkSurface }]" @click="bgClose && close()">
          <transition
            :enter-active-class="useDefaultMotion ? $style.contentEnterActive : inClass"
            :leave-active-class="useDefaultMotion ? $style.contentLeaveActive : outClass"
            :enter-from-class="useDefaultMotion ? $style.contentEnterFrom : ''"
            :leave-to-class="useDefaultMotion ? $style.contentLeaveTo : ''"
            @after-enter="$emit('after-enter', $event)"
            @after-leave="handleAfterLeave"
          >
            <div v-show="showContent" :class="[$style.content, { [$style.darkSurface]: useDarkSurface }]" :style="contentStyle" @click.stop>
              <header v-if="closeBtn" :class="$style.header">
                <button :class="$style.closeButton" type="button" :aria-label="$t('close')" @click="close">
                  <X :size="14" :stroke-width="2.2" aria-hidden="true" />
                </button>
              </header>
              <slot />
            </div>
          </transition>
        </div>
      </transition>
    </div>
  </teleport>
</template>

<script>
import { getRandom } from '@common/utils/common'
import { nextTick } from '@common/utils/vueTools'
import { appSetting } from '@renderer/store/setting'
import { isShowPlayerDetail } from '@renderer/store/player/state'
import { X } from '@lucide/vue'

let modalCount = 0
const activeModalStack = []
export default {
  components: {
    X,
  },
  props: {
    show: {
      type: Boolean,
      default: false,
    },
    closeBtn: {
      type: Boolean,
      default: true,
    },
    bgClose: {
      type: Boolean,
      default: false,
    },
    teleport: {
      type: String,
      default: '#root',
    },
    maxWidth: {
      type: String,
      default: '76%',
    },
    minWidth: {
      type: String,
      default: '280px',
    },
    maxHeight: {
      type: String,
      default: '76%',
    },
    width: {
      type: String,
      default: 'auto',
    },
    height: {
      type: String,
      default: 'auto',
    },
    animateIn: {
      type: String,
      default: '',
    },
    animateOut: {
      type: String,
      default: '',
    },
    dark: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['after-enter', 'after-leave', 'close'],
  data() {
    return {
      animates: [
        [['modalFadeIn', 'fadeIn', 'zoomIn'], ['modalFadeOut', 'fadeOut', 'zoomOut']],
        [['slideInDown', 'slideInUp'], ['slideOutDown', 'slideOutUp']],
      ],
      inClass: 'modalFadeIn',
      outClass: 'modalFadeOut',
      showModal: false,
      showContent: false,
      modalCount: false,
      isAddedClass: false,
    }
  },
  computed: {
    contentStyle() {
      return {
        maxWidth: this.maxWidth,
        minWidth: this.minWidth,
        width: this.width,
        height: this.height,
        maxHeight: this.maxHeight,
      }
    },
    targetTeleport() {
      return this.teleport === '#view' ? '#root' : this.teleport
    },
    useDefaultMotion() {
      return !this.animateIn && !this.animateOut && !appSetting['common.randomAnimate']
    },
    useDarkSurface() {
      return this.dark || (this.targetTeleport === '#root' && isShowPlayerDetail.value)
    },
  },
  watch: {
    show(val) {
      this.handleShowChange(val)
    },
  },
  created() {
    this.modalParent = null
  },
  mounted() {
    if (this.show) this.handleShowChange(true)
    this.setRandomAnimation()
    window.addEventListener('keydown', this.handleEscKey, true)
  },
  beforeUnmount() {
    window.removeEventListener('keydown', this.handleEscKey, true)
    const idx = activeModalStack.indexOf(this)
    if (idx >= 0) activeModalStack.splice(idx, 1)
    this.removeClass()
  },
  methods: {
    handleEscKey(event) {
      if (event.key !== 'Escape' || !this.showContent) return
      if (activeModalStack[activeModalStack.length - 1] !== this) return
      if (!this.closeBtn && !this.bgClose) return
      event.preventDefault()
      event.stopPropagation()
      this.close()
    },
    handleShowChange(val) {
      if (val) {
        if (!activeModalStack.includes(this)) activeModalStack.push(this)
        this.setRandomAnimation()
        this.modalCount = ++modalCount
        this.showModal = true
        void nextTick(() => {
          if (!this.showModal) return
          const node = this.$refs.dom_container?.parentNode
          if (!node) return
          this.modalParent = node
          if (!node.classList.contains('show-modal')) {
            node.classList.add('show-modal')
            this.isAddedClass = true
          }
          this.showContent = true
        })
      } else {
        const idx = activeModalStack.indexOf(this)
        if (idx >= 0) activeModalStack.splice(idx, 1)
        if (modalCount > 0) this.modalCount = --modalCount
        this.removeClass()
        this.showContent = false
      }
    },
    removeClass() {
      if (!this.isAddedClass) return
      const node = this.modalParent ?? this.$refs.dom_container?.parentNode
      this.modalParent = null
      this.isAddedClass = false
      if (!node || modalCount > 0) return
      node.classList.remove('show-modal')
    },
    setRandomAnimation() {
      if (this.animateIn && this.animateOut) {
        this.inClass = this.animateIn
        this.outClass = this.animateOut
        return
      }
      if (appSetting['common.randomAnimate']) {
        const [animIn, animOut] = this.animates[getRandom(0, this.animates.length)]
        this.inClass = 'animated-fast ' + animIn[getRandom(0, animIn.length)]
        this.outClass = 'animated-fast ' + animOut[getRandom(0, animOut.length)]
      } else {
        this.inClass = 'modalFadeIn'
        this.outClass = 'modalFadeOut'
      }
    },
    close() {
      this.$emit('close')
    },
    handleAfterLeave(event) {
      this.$emit('after-leave', event)
      this.showModal = false
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  z-index: 1200;
}

.modal {
  width: 100%;
  height: 100%;
  background-color: rgba(0, 0, 0, 0.28);
  display: grid;
  align-items: center;
  justify-items: center;
  transition: background-color @transition-normal;

  &.darkBackdrop {
    background-color: rgba(0, 0, 0, 0.56);
  }
}

:global(html.theme-dark) .modal {
  background-color: rgba(0, 0, 0, 0.56);
}

.content {
  position: relative;
  border-radius: 20px;
  box-shadow: 0 24px 60px -12px rgba(0, 0, 0, 0.2), 0 4px 16px -2px rgba(0, 0, 0, 0.08);
  border: 1px solid var(--ui-card-border);
  overflow: hidden;
  min-width: 240px;
  display: flex;
  flex-flow: column nowrap;
  z-index: 1201;
  background-color: var(--ui-popover-bg);
  color: var(--color-font);
  .mixin-motion-overlay();
}

:global(html.theme-dark) .content {
  box-shadow: 0 24px 60px rgba(0, 0, 0, 0.62), 0 4px 14px rgba(0, 0, 0, 0.32);
}

.darkSurface {
  background-color: rgba(24, 24, 28, 0.96);
  border-color: rgba(255, 255, 255, 0.12);
  box-shadow: 0 22px 56px rgba(0, 0, 0, 0.6), 0 2px 10px rgba(0, 0, 0, 0.28);
  color: rgba(255, 255, 255, 0.92);

  --color-font: rgba(255, 255, 255, 0.92);
  --color-font-label: rgba(255, 255, 255, 0.56);
  --color-content-background: #141418;
  --color-button-font: rgba(255, 255, 255, 0.9);
  --color-button-background: rgba(255, 255, 255, 0.09);
  --color-button-background-hover: rgba(255, 255, 255, 0.16);
  --color-button-background-active: rgba(255, 255, 255, 0.22);
  --color-list-header-border-bottom: rgba(255, 255, 255, 0.09);
  --color-primary-alpha-700: rgba(255, 255, 255, 0.16);
  --color-primary-alpha-800: rgba(255, 255, 255, 0.12);
  --color-primary-light-100-alpha-700: rgba(255, 255, 255, 0.1);
  --ym-ink: rgba(255, 255, 255, 0.94);
  --ym-muted: rgba(255, 255, 255, 0.58);
  --ym-faint: rgba(255, 255, 255, 0.38);
  --ym-surface: rgba(255, 255, 255, 0.08);
  --ym-raised: rgba(255, 255, 255, 0.15);
  --ym-line: rgba(255, 255, 255, 0.1);
  --ym-line-strong: rgba(255, 255, 255, 0.18);
  --ui-popover-bg: rgba(24, 24, 28, 0.96);
  --ui-card-border: rgba(255, 255, 255, 0.12);
  --ui-surface-muted: rgba(255, 255, 255, 0.1);
  --ui-hover-surface: rgba(255, 255, 255, 0.18);
  --ui-divider: rgba(255, 255, 255, 0.09);
}

.backdropEnterActive {
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);
}

.backdropLeaveActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-exit);
}

.backdropHidden {
  opacity: 0;
}

.contentEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.contentLeaveActive {
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.contentEnterFrom {
  opacity: 0;
}

.contentLeaveTo {
  opacity: 0;
}

:global(:root.disableAnimation) .backdropEnterActive,
:global(:root.disableAnimation) .backdropLeaveActive,
:global(:root.disableAnimation) .contentEnterActive,
:global(:root.disableAnimation) .contentLeaveActive {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .backdropEnterActive,
  .backdropLeaveActive,
  .contentEnterActive,
  .contentLeaveActive {
    transition: none;
  }
}

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  padding: 8px 10px 0;
  height: 32px;
  background-color: transparent;
}

.closeButton {
  border: none;
  cursor: pointer;
  width: 26px;
  height: 26px;
  border-radius: @radius-pill;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--ui-surface-muted);
  color: var(--color-font-label);
  outline: none;
  transition: background-color @transition-fast, color @transition-fast;
  padding: 0;

  svg {
    height: 14px;
    width: 14px;
    fill: none;
  }

  &:focus-visible {
    box-shadow: 0 0 0 2.5px var(--color-primary-alpha-700);
  }

  &:hover {
    background-color: var(--ui-hover-surface);
    color: var(--color-font);
  }
}
</style>
