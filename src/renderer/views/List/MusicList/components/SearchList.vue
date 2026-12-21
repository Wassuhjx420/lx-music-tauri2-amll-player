<template>
  <div ref="dom_container" :class="$style.container">
    <div :class="$style.search">
      <div :class="$style.form">
        <input
          ref="dom_input" v-model.trim="text" class="ignore-esc" :placeholder="placeholder" @focus="handleFocus" @input="handleDelaySearch"
          @keydown.arrow-down.arrow-up.prevent @keyup.arrow-down.prevent.exact="handleKeyDown" @keyup.arrow-up.prevent.exact="handleKeyUp"
          @keyup.enter="handleTemplistClick(selectIndex)"
          @keyup.escape.prevent.exact="handleKeyEsc" @keydown.control.prevent="handle_key_mod_down" @keydown.meta.prevent="handle_key_mod_down"
          @keyup.control.prevent="handle_key_mod_up" @keyup.meta.prevent="handle_key_mod_up" @contextmenu="handleContextMenu"
        >
        <button type="button" aria-label="Search" @click="handleSearch(true)">
          <Search :size="14" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </div>
      <div v-if="resultList.length" ref="dom_scrollContainer" class="scroll" :class="$style.list" :style="listStyle">
        <ul ref="dom_list">
          <li v-for="(item, index) in resultList" :key="item.songmid" :class="selectIndex === index ? $style.select : null" @mouseenter="selectIndex = index" @click="handleTemplistClick(index)">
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
import { Search } from '@lucide/vue'

export default {
  components: {
    Search,
  },
  props: {
    placeholder: {
      type: String,
      default: '过滤',
    },
    list: {
      type: Array,
      default() {
        return []
      },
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
    },
    handle_key_mod_down() {
      console.log('handle_key_mod_down')
      this.isModDown ||= true
    },
    handle_key_mod_up() {
      this.isModDown &&= false
    },
    handleTemplistClick(index) {
      if (index < 0) return
      const id = this.resultList[index].id
      this.sendEvent('listClick', {
        index: this.list.findIndex(m => m.id == id),
        isPlay: this.isModDown,
      })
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
  flex: 0 1 280px;
  width: min(100%, 280px);
  height: 32px;
  z-index: 99;
}

.search {
  position: relative;
  width: 100%;
  display: flex;
  flex-flow: column nowrap;
  .form {
    display: flex;
    align-items: center;
    height: 32px;
    gap: 6px;
    position: relative;
    input {
      box-sizing: border-box;
      flex: 1 1 auto;
      min-width: 0;
      height: 100%;
      padding: 0 13px;
      border: 1px solid var(--ym-line);
      border-radius: @radius-pill;
      background-color: var(--ym-surface);
      color: var(--ym-ink);
      outline: none;
      overflow: hidden;
      font-size: 13px;
      line-height: 30px;
      box-shadow: none;
      transition: border-color .2s ease, box-shadow .2s ease, background-color .2s ease;
      &::placeholder {
        color: var(--ym-faint);
      }
      &:focus {
        background-color: var(--ym-raised);
        border-color: var(--color-primary);
        box-shadow: 0 0 0 2.5px var(--color-primary-alpha-800);
      }
    }
    button {
      flex: none;
      width: 32px;
      height: 32px;
      padding: 0;
      border: none;
      border-radius: @radius-pill;
      background-color: var(--color-primary);
      color: var(--ym-accent-ink, #fff);
      cursor: pointer;
      outline: none;
      display: flex;
      align-items: center;
      justify-content: center;
      transition: background-color .2s ease;

      &:hover {
        background-color: var(--color-primary-dark-100);
      }
      &:active {
        background-color: var(--color-primary-dark-200);
      }
    }
  }
  .list {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    font-size: 13px;
    transition: .3s ease;
    height: 0;
    transition-property: height;
    scroll-behavior: smooth;
    border-radius: @radius-lg;
    border: 1px solid var(--ui-card-border);
    background-color: var(--ui-popover-bg);
    box-shadow: @shadow-popover;

    li {
      position: relative;
      cursor: pointer;
      padding: 8px 10px;
      transition: background-color .2s ease;
      line-height: 1.3;
      display: flex;
      flex-flow: row nowrap;

      &.select {
        background-color: var(--color-primary-alpha-900);
      }
      border-radius: @radius-sm;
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
  // transform: rotate(45deg);
  // background-color:
}

</style>
