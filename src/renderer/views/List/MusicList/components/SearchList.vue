<template>
  <div ref="dom_container" :class="$style.container">
    <div :class="$style.search">
      <div :class="$style.form" @click="focusInput">
        <Search :size="14" :stroke-width="2" :class="$style.searchIcon" aria-hidden="true" />
        <input
          ref="dom_input" v-model.trim="text" class="ignore-esc" :placeholder="placeholder" aria-label="筛选歌曲" ignore-tip @focus="handleFocus" @input="handleDelaySearch"
          @keydown.arrow-down.arrow-up.prevent @keyup.arrow-down.prevent.exact="handleKeyDown" @keyup.arrow-up.prevent.exact="handleKeyUp"
          @keyup.enter="handleEnter"
          @keyup.escape.prevent.exact="handleKeyEsc" @keydown.control.prevent="handle_key_mod_down" @keydown.meta.prevent="handle_key_mod_down"
          @keyup.control.prevent="handle_key_mod_up" @keyup.meta.prevent="handle_key_mod_up" @contextmenu="handleContextMenu"
        >
        <button
          v-if="text"
          type="button"
          :class="$style.clearBtn"
          aria-label="清空筛选"
          ignore-tip
          @click.stop="handleClear"
        >
          <X :size="13" :stroke-width="2.2" aria-hidden="true" />
        </button>
      </div>
      <div v-if="resultList.length" ref="dom_scrollContainer" class="scroll" :class="[$style.list, align === 'left' ? $style.listLeft : null]" :style="listStyle">
        <ul ref="dom_list">
          <li v-for="(item, index) in resultList" :key="item.id || item.songmid || index" :class="selectIndex === index ? $style.select : null" @mouseenter="selectIndex = index" @click="handleTemplistClick(index)">
            <div :class="$style.img" />
            <div :class="$style.text">
              <h3 :class="$style.text">{{ item.name }} - {{ item.singer }}</h3>
              <h3 v-if="item.meta.albumName" :class="[$style.text, $style.albumName]">{{ item.meta.albumName }}</h3>
            </div>
            <div :class="$style.source">{{ item.source }}</div>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>

<script>
import { debounce } from '@common/utils'
import { clipboardReadText } from '@common/utils/electron'
import { toRaw } from '@common/utils/vueTools'
import { Search, X } from '@lucide/vue'

export default {
  components: {
    Search,
    X,
  },
  props: {
    placeholder: {
      type: String,
      default: '筛选歌曲、艺人或专辑',
    },
    list: {
      type: Array,
      default() {
        return []
      },
    },
    align: {
      type: String,
      default: 'right',
    },
  },
  emits: ['action'],
  data() {
    return {
      text: '',
      selectIndex: -1,
      listStyle: {
        height: 0,
        maxHeight: 0,
        overflow: 'hidden',
      },
      maxHeight: 0,
      resultList: [],
      isModDown: false,
      isSearchActive: false,
      searchId: 0,
    }
  },
  watch: {
    resultList(n) {
      if (this.selectIndex > -1) this.selectIndex = -1
      this.$nextTick(() => {
        const domList = this.$refs.dom_list
        if (!domList) {
          this.listStyle.height = 0
          this.listStyle.overflow = 'hidden'
          return
        }
        const height = domList.scrollHeight
        if (height > this.maxHeight) {
          this.listStyle.height = this.maxHeight + 'px'
          this.listStyle.overflow = 'auto'
        } else {
          this.listStyle.height = height + 'px'
          this.listStyle.overflow = 'hidden'
        }
      })
    },
    list(n) {
      this.handleDelaySearch()
    },
  },
  created() {
    this.handleDelaySearch = debounce(() => {
      this.handleSearch()
    })
  },
  mounted() {
    this.init()
    document.addEventListener('pointerdown', this.handleDocumentPointerDown)
  },
  beforeUnmount() {
    document.removeEventListener('pointerdown', this.handleDocumentPointerDown)
  },
  methods: {
    focusInput() {
      this.$refs.dom_input?.focus()
    },
    handleDocumentPointerDown(event) {
      if (this.$refs.dom_container?.contains(event.target)) return
      this.isSearchActive = false
      this.searchId++
      this.resultList = []
      this.selectIndex = -1
      this.$refs.dom_input?.blur()
    },
    handleFocus() {
      this.isSearchActive = true
      if (this.text.length && !this.resultList.length) {
        void this.handleSearch(true)
      }
    },
    init() {
      this.handleSearch()
      this.$nextTick(() => {
        if (!this.listStyle.maxHeight) {
          const rect = this.$refs.dom_container?.getBoundingClientRect()
          const viewBottom = document.getElementById('view')?.getBoundingClientRect().bottom ?? window.innerHeight
          this.maxHeight = Math.max(160, Math.floor(viewBottom - (rect ? rect.bottom : 140) - 96))
          this.listStyle.maxHeight = this.maxHeight + 'px'
        }
      })
    },
    handleKeyEsc() {
      this.searchId++
      this.text = ''
      this.resultList = []
      this.selectIndex = -1
    },
    handleClear() {
      this.handleKeyEsc()
      this.focusInput()
    },
    handleEnter() {
      if (!this.resultList.length) return
      const idx = this.selectIndex >= 0 ? this.selectIndex : 0
      this.handleTemplistClick(idx)
    },
    handle_key_mod_down() {
      this.isModDown ||= true
    },
    handle_key_mod_up() {
      this.isModDown &&= false
    },
    handleTemplistClick(index) {
      if (index < 0 || index >= this.resultList.length) return
      const id = this.resultList[index].id
      this.sendEvent('listClick', {
        index: this.list.findIndex(m => m.id == id),
        isPlay: this.isModDown,
      })
      this.isSearchActive = false
      this.resultList = []
      this.selectIndex = -1
    },
    sendEvent(action, data) {
      this.$emit('action', {
        action,
        data,
      })
    },
    handleKeyDown() {
      if (this.resultList.length) {
        this.selectIndex = this.selectIndex + 1 < this.resultList.length ? this.selectIndex + 1 : 0
        this.handleScrollList()
      } else if (this.selectIndex > -1) {
        this.selectIndex = -1
      }
    },
    handleKeyUp() {
      if (this.resultList.length) {
        this.selectIndex = this.selectIndex - 1 < -1 ? this.resultList.length - 1 : this.selectIndex - 1
        this.handleScrollList()
      } else if (this.selectIndex > -1) {
        this.selectIndex = -1
      }
    },
    handleScrollList() {
      if (this.selectIndex < 0) return
      let dom = this.$refs.dom_list.children[this.selectIndex]
      let offsetTop = dom.offsetTop
      let scrollTop = this.$refs.dom_scrollContainer.scrollTop
      let top
      if (offsetTop < scrollTop) {
        top = offsetTop
      } else if (offsetTop + dom.clientHeight > this.$refs.dom_scrollContainer.clientHeight + scrollTop) {
        top = offsetTop + dom.clientHeight - this.$refs.dom_scrollContainer.clientHeight
      } else return
      this.$refs.dom_scrollContainer.scrollTo(0, top)
    },
    async handleContextMenu() {
      let dom_input = this.$refs.dom_input
      const start = dom_input.selectionStart
      const end = dom_input.selectionEnd
      let str = await clipboardReadText()
      str = str.trim()
      str = str.replace(/\t|\r\n|\n|\r/g, ' ')
      str = str.replace(/\s+/g, ' ')
      const text = dom_input.value
      const value = text.substring(0, start) + str + text.substring(end, text.length)
      this.text = value
    },
    async handleSearch(force = false) {
      this.isSearchActive ||= force
      const searchId = ++this.searchId
      if (!this.text.length) return this.resultList = []
      const resultList = await window.lx.worker.main.searchListMusic(toRaw(this.list), this.text)
      if (!this.isSearchActive || searchId != this.searchId) return
      this.resultList = resultList
    },
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  position: relative;
  flex: none;
  width: 220px;
  height: 34px;
  z-index: 99;
}

.search {
  position: relative;
  width: 100%;
  display: flex;
  flex-flow: column nowrap;

  .form {
    position: relative;
    display: flex;
    align-items: center;
    height: 34px;
    padding: 0 10px 0 12px;
    gap: 6px;
    border-radius: 999px;
    background-color: var(--color-button-background);
    box-sizing: border-box;
    cursor: text;
    transition:
      background-color var(--motion-dur-fast) var(--motion-ease-out),
      box-shadow var(--motion-dur-fast) var(--motion-ease-out);

    &:focus-within {
      background-color: var(--color-button-background-hover);
      box-shadow: 0 0 0 1px var(--ym-line-strong);
    }

    input {
      box-sizing: border-box;
      flex: 1 1 auto;
      min-width: 0;
      height: 100%;
      padding: 0;
      border: none;
      background: transparent;
      color: var(--color-font);
      outline: none;
      overflow: hidden;
      font-size: 12.5px;
      line-height: 34px;
      box-shadow: none;

      &::placeholder {
        color: var(--color-font);
        opacity: 0.42;
      }
    }
  }

  .searchIcon {
    flex: none;
    color: var(--color-font);
    opacity: 0.5;
    pointer-events: none;
  }

  .clearBtn {
    flex: none;
    width: 20px;
    height: 20px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--color-font);
    opacity: 0.56;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: opacity var(--motion-dur-fast) var(--motion-ease-out);

    &:hover {
      opacity: 1;
    }
  }

  .list {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: 300px;

    &.listLeft {
      left: 0;
      right: auto;
    }
    max-width: calc(100vw - 120px);
    padding: 4px;
    box-sizing: border-box;
    font-size: 13px;
    height: 0;
    transition: height var(--motion-dur-fast) var(--motion-ease-out);
    scroll-behavior: smooth;
    border-radius: @radius-lg;
    border: 1px solid var(--ui-card-border);
    background-color: var(--ui-popover-bg);
    box-shadow: @shadow-popover;

    li {
      position: relative;
      cursor: pointer;
      padding: 8px 10px;
      transition: background-color var(--motion-dur-quick) var(--motion-ease-out);
      line-height: 1.3;
      display: flex;
      flex-flow: row nowrap;
      border-radius: @radius-sm;

      &.select {
        background-color: var(--ym-glass-surface);
      }
    }
  }
}

.img {
  flex: none;
}
.text {
  flex: auto;
  .mixin-ellipsis-1();
}
.albumName {
  font-size: 12px;
  opacity: 0.6;
  .mixin-ellipsis-1();
}
.source {
  flex: none;
  font-size: 12px;
  opacity: 0.5;
  padding: 0 5px;
  display: flex;
  align-items: center;
}

</style>
