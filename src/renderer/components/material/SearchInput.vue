<template>
  <div :class="$style.container">
    <div :class="[$style.search, {[$style.active]: focus}, {[$style.big]: big}, {[$style.small]: small}]">
      <div :class="$style.form">
        <div :class="$style.searchIcon">
          <slot>
            <Search :size="14" :stroke-width="2" aria-hidden="true" />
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
        <transition
          :enter-active-class="$style.clearBtnEnterActive"
          :enter-from-class="$style.clearBtnHidden"
          :leave-active-class="$style.clearBtnLeaveActive"
          :leave-to-class="$style.clearBtnHidden"
        >
          <button v-show="text" :class="$style.clearBtn" type="button" @click="handleClearList">
            <X :size="12" :stroke-width="2.2" aria-hidden="true" />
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
import { Search, X } from '@lucide/vue'

export default {
  components: {
    Search,
    X,
  },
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
  width: 44%;
  min-width: 220px;
  max-width: 380px;
  height: 34px;
  -webkit-app-region: no-drag;
}

.search {
  position: relative;
  width: 100%;
  border-radius: @radius-pill;
  transition: box-shadow @spring-snappy, background-color @transition-fast, border-color @transition-fast;
  display: flex;
  flex-flow: column nowrap;
  background-color: var(--ui-card-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.03);

  &:hover:not(.active) {
    border-color: var(--ui-card-border-strong);
  }

  &.active {
    border-color: var(--color-primary);
    background-color: var(--ui-card-bg);
    box-shadow: 0 0 0 3px var(--color-primary-alpha-800), var(--ui-shadow-card);
  }

  .form {
    display: flex;
    align-items: center;
    height: 32px;
    position: relative;
    padding: 0 8px 0 11px;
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
    width: 18px;
    height: 18px;
    color: var(--color-font-label);
    pointer-events: none;

    svg {
      width: 14px;
      height: 14px;
      fill: none;
    }
  }

  .clearBtn {
    flex: none;
    border: none;
    background-color: var(--ui-surface-muted);
    outline: none;
    cursor: pointer;
    width: 20px;
    height: 20px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border-radius: @radius-pill;
    color: var(--color-font-label);
    will-change: transform, opacity;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
    transition: background-color @transition-fast, color @transition-fast;

    &:hover {
      background-color: var(--ui-hover-surface);
      color: var(--color-font);
    }

    svg {
      width: 12px;
      height: 12px;
      fill: none;
    }
  }

  .list {
    position: absolute;
    top: 100%;
    left: 0;
    width: 100%;
    margin-top: 8px;
    background-color: var(--ui-popover-bg);
    border: 1px solid var(--ui-card-border);
    box-shadow: @shadow-popover;
    border-radius: @radius-lg;
    padding: 6px;
    box-sizing: border-box;
    font-size: 13px;
    z-index: 100;
    max-height: 280px;
    overflow-y: auto;
    animation: searchListFadeIn @spring-snappy both;

    li {
      cursor: pointer;
      padding: 8px 10px;
      border-radius: @radius-sm;
      transition: background-color @transition-fast, color @transition-fast;
      line-height: 1.35;
      color: var(--color-font);

      span {
        .mixin-ellipsis-2();
      }

      &.select, &:hover {
        background-color: var(--color-primary-alpha-900);
        color: var(--color-primary);
      }
    }
  }
}

@keyframes searchListFadeIn {
  from {
    opacity: 0;
    transform: translate3d(0, -4px, 0);
  }
  to {
    opacity: 1;
    transform: translate3d(0, 0, 0);
  }
}

.big {
  width: 100%;
}

.search .clearBtn.clearBtnEnterActive,
.search .clearBtn.clearBtnLeaveActive {
  .mixin-motion-crisp();
  transition:
    opacity 180ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 0.2, 1);
}

.search .clearBtn.clearBtnHidden {
  opacity: 0;
  transform: translate3d(0, 0, 0) scale3d(0.01, 0.01, 1);
}

:global(:root.disableAnimation) .clearBtnEnterActive,
:global(:root.disableAnimation) .clearBtnLeaveActive {
  transition: none !important;
}

@media (prefers-reduced-motion: reduce) {
  .clearBtnEnterActive,
  .clearBtnLeaveActive {
    transition: none !important;
  }
}
</style>
