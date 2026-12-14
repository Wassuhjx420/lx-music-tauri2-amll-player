<template>
  <div :class="$style.container">
    <div :class="[$style.search, {[$style.active]: focus}, {[$style.big]: big}, {[$style.small]: small}]">
      <div :class="$style.form">
        <div :class="$style.searchIcon">
          <slot>
            <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 30.239 30.239" space="preserve">
              <use xlink:href="#icon-search" />
            </svg>
          </slot>
        </div>
        <input
          ref="dom_input"
          v-model.trim="text"
          :placeholder="placeholder"
          @focus="handleFocus"
          @blur="handleBlur"
          @input="$emit('update:modelValue', text)"
          @change="sendEvent('change')"
          @keyup.enter="handleSearch"
          @keydown.arrow-down.arrow-up.prevent
          @keyup.arrow-down.prevent="handleKeyDown"
          @keyup.arrow-up.prevent="handleKeyUp"
          @contextmenu="handleContextMenu"
        >
        <transition enter-active-class="animated-fast zoomIn" leave-active-class="animated-fast zoomOut">
          <button v-show="text" :class="$style.clearBtn" type="button" @click="handleClearList">
            <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 24 24" space="preserve">
              <use xlink:href="#icon-window-close" />
            </svg>
          </button>
        </transition>
      </div>
      <div v-if="list && list.length" v-show="isShow" :class="$style.list">
        <ul ref="dom_list" @mouseleave="selectIndex = -1">
          <li
            v-for="(item, index) in list"
            :key="item"
            :class="{[$style.select]: selectIndex === index }"
            @mouseenter="selectIndex = index"
            @click="handleTemplistClick(index)"
          >
            <span>{{ item }}</span>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>

<script>
import { clipboardReadText } from '@common/utils/electron'
import { HOTKEY_COMMON } from '@common/hotKey'
import { appSetting } from '@renderer/store/setting'

export default {
  props: {
    placeholder: {
      type: String,
      default: 'Search for something...',
    },
    list: {
      type: Array,
      default() {
        return []
      },
    },
    visibleList: {
      type: Boolean,
      default: false,
    },
    modelValue: {
      type: String,
      default: '',
    },
    big: {
      type: Boolean,
      default: false,
    },
    small: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['update:modelValue', 'event'],
  data() {
    return {
      isShow: false,
      text: '',
      selectIndex: -1,
      focus: false,
    }
  },
  watch: {
    list() {
      if (!this.visibleList) return
      if (this.selectIndex > -1) this.selectIndex = -1
    },
    modelValue(n) {
      this.text = n
    },
    visibleList(n) {
      n ? this.showList() : this.hideList()
    },
  },
  mounted() {
    if (appSetting['search.isFocusSearchBox']) this.handleFocusInput()
    this.handleRegisterEvent('on')
  },
  beforeUnmount() {
    this.handleRegisterEvent('off')
  },
  methods: {
    handleRegisterEvent(action) {
      let eventHub = window.key_event
      let name = action == 'on' ? 'on' : 'off'
      // eslint-disable-next-line @typescript-eslint/unbound-method
      eventHub[name](HOTKEY_COMMON.focusSearchInput.action, this.handleFocusInput)
    },
    handleFocusInput() {
      this.$refs.dom_input.focus()
    },
    handleTemplistClick(index) {
      this.sendEvent('listClick', index)
    },
    handleFocus() {
      this.focus = true
      this.sendEvent('focus')
    },
    handleBlur() {
      setTimeout(() => {
        this.focus = false
        this.sendEvent('blur')
      }, 100)
    },
    handleSearch() {
      this.hideList()
      if (this.selectIndex < 0) {
        this.sendEvent('submit')
        return
      }
      this.sendEvent('listClick', this.selectIndex)
    },
    showList() {
      this.isShow = true
    },
    hideList() {
      this.isShow = false
      this.$nextTick(() => {
        this.selectIndex = -1
      })
    },
    sendEvent(action, data) {
      this.$emit('event', {
        action,
        data,
      })
    },
    handleKeyDown() {
      if (this.list.length) {
        this.selectIndex = this.selectIndex + 1 < this.list.length ? this.selectIndex + 1 : 0
      } else if (this.selectIndex > -1) {
        this.selectIndex = -1
      }
    },
    handleKeyUp() {
      if (this.list.length) {
        this.selectIndex = this.selectIndex - 1 < -1 ? this.list.length - 1 : this.selectIndex - 1
      } else if (this.selectIndex > -1) {
        this.selectIndex = -1
      }
    },
    async handleContextMenu() {
      let dom_input = this.$refs.dom_input
      const start = dom_input.selectionStart
      const end = dom_input.selectionEnd
      let str = await clipboardReadText()
      str = str.trim()
      str = str.replace(/\t|\r\n|\n|\r/g, ' ')
      str = str.replace(/\s+/g, ' ')
      this.text = this.text.substring(0, start) + str + this.text.substring(end, this.text.length)
      this.$emit('update:modelValue', this.text)
    },
    handleClearList() {
      this.text = ''
      this.$emit('update:modelValue', this.text)
      this.sendEvent('submit')
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  position: relative;
  width: 35%;
  min-width: 200px;
  max-width: 380px;
  height: @height-toolbar * 0.58;
  -webkit-app-region: no-drag;
}

.search {
  position: relative;
  width: 100%;
  border-radius: @radius-pill;
  transition: box-shadow @spring-snappy, background-color @transition-fast;
  display: flex;
  flex-flow: column nowrap;
  background-color: var(--color-primary-light-300-alpha-700);

  &.active {
    background-color: var(--color-content-background);
    box-shadow: 0 0 0 3px var(--color-primary-alpha-700), 0 3px 10px rgba(0,0,0,.1);
  }

  .form {
    display: flex;
    align-items: center;
    height: @height-toolbar * 0.58;
    position: relative;
    padding: 0 8px;
    box-sizing: border-box;

    input {
      flex: auto;
      background-color: transparent;
      border: none;
      min-width: 0;
      outline: none;
      padding: 0 6px;
      font-size: 13px;
      color: var(--color-font);

      &::placeholder {
        color: var(--color-font-label);
        font-size: .95em;
      }
    }
  }

  .searchIcon {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    color: var(--color-font-label);
    pointer-events: none;

    svg {
      width: 14px;
      height: 14px;
      fill: currentColor;
    }
  }

  .clearBtn {
    flex: none;
    border: none;
    background-color: transparent;
    outline: none;
    cursor: pointer;
    width: 20px;
    height: 20px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 2px;
    border-radius: @radius-pill;
    color: var(--color-font-label);
    transition: background-color @transition-fast, color @transition-fast;

    &:hover {
      background-color: var(--color-button-background-hover);
      color: var(--color-font);
    }

    svg {
      width: 12px;
      height: 12px;
      fill: currentColor;
    }
  }

  .list {
    position: absolute;
    top: 100%;
    left: 0;
    width: 100%;
    margin-top: 6px;
    background-color: var(--color-content-background);
    .mixin-glass-thick();
    .mixin-specular-border();
    box-shadow: @shadow-popover;
    border-radius: @radius-md;
    padding: 4px;
    box-sizing: border-box;
    font-size: 13px;
    z-index: 100;
    max-height: 260px;
    overflow-y: auto;
    animation: searchListFadeIn @spring-snappy both;

    li {
      cursor: pointer;
      padding: 7px 10px;
      border-radius: @radius-xs;
      transition: background-color @transition-fast;
      line-height: 1.35;
      color: var(--color-font);

      span {
        .mixin-ellipsis-2();
      }

      &.select, &:hover {
        background-color: var(--color-primary-alpha-800);
        color: var(--color-primary);
      }
    }
  }
}

@keyframes searchListFadeIn {
  from {
    opacity: 0;
    transform: translateY(-4px) scale(0.98);
  }
  to {
    opacity: 1;
    transform: translateY(0) scale(1);
  }
}

.big {
  width: 100%;
}
</style>
