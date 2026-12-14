<template>
  <teleport :to="teleport">
    <div v-if="showModal" ref="dom_container" :class="$style.container">
      <transition enter-active-class="animated-fast fadeIn" leave-active-class="animated-fast fadeOut">
        <div v-show="showContent" :class="[$style.modal, {[$style.filter]: filter}]" @click="bgClose && close()">
          <transition :enter-active-class="inClass" :leave-active-class="outClass" @after-enter="$emit('after-enter', $event)" @after-leave="handleAfterLeave">
            <div v-show="showContent" :class="$style.content" :style="contentStyle" @click.stop>
              <header :class="$style.header">
                <button v-if="closeBtn" :class="$style.closeButton" type="button" :aria-label="$t('close')" @click="close">
                  <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 212.982 212.982" space="preserve">
                    <use xlink:href="#icon-delete" />
                  </svg>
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

let modalCount = 0
const activeModalStack = []
export default {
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
    filter() {
      return this.teleport == '#root' || this.modalCount > 1
    },
  },
  watch: {
    show(val) {
      this.handleShowChange(val)
    },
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
          const node = this.$refs.dom_container.parentNode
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
      this.$refs.dom_container?.parentNode.classList.remove('show-modal')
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
  z-index: 999;
}

.modal {
  width: 100%;
  height: 100%;
  background-color: rgba(0, 0, 0, .42);
  display: grid;
  align-items: center;
  justify-items: center;
  transition: background-color @transition-normal;

  &.filter {
    background-color: rgba(0, 0, 0, .5);
  }
}

.content {
  position: relative;
  border-radius: @radius-lg;
  box-shadow: @shadow-popover;
  .mixin-specular-border();
  overflow: hidden;
  min-width: 240px;
  display: flex;
  flex-flow: column nowrap;
  z-index: 1000;
  background-color: var(--color-content-background);
  transition: transform @spring-snappy, opacity @transition-fast;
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
  background-color: var(--color-primary-light-800-alpha-500);
  color: var(--color-font-label);
  outline: none;
  transition: background-color @transition-fast, color @transition-fast, transform @spring-press;
  padding: 0;

  svg {
    height: 10px;
    width: 10px;
    fill: currentColor;
  }

  &:hover {
    background-color: var(--color-primary-light-600-alpha-700);
    color: var(--color-font);
  }

  &:active {
    transform: scale(0.9);
  }
}
</style>
