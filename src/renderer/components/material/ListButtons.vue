<template>
  <div :class="$style.btns">
    <button v-if="playBtn" type="button" :aria-label="$t('list__play')" @contextmenu.capture.stop @click.stop="handleClick('play')">
      <Play :size="14" :stroke-width="2" fill="currentColor" aria-hidden="true" />
    </button>
    <button v-if="listAddBtn" type="button" :aria-label="$t('list__add_to')" @contextmenu.capture.stop @click.stop="handleClick('listAdd')">
      <ListPlus :size="15" :stroke-width="1.9" aria-hidden="true" />
    </button>
    <button v-if="downloadBtn && appSetting['download.enable']" type="button" :aria-label="$t('list__download')" @contextmenu.capture.stop @click.stop="handleClick('download')">
      <Download :size="14" :stroke-width="1.9" aria-hidden="true" />
    </button>
    <button v-if="startBtn" type="button" :aria-label="$t('list__start')" @contextmenu.capture.stop @click.stop="handleClick('start')">
      <Play :size="14" :stroke-width="2" fill="currentColor" aria-hidden="true" />
    </button>
    <button v-if="pauseBtn" type="button" :aria-label="$t('list__pause')" @contextmenu.capture.stop @click.stop="handleClick('pause')">
      <Pause :size="14" :stroke-width="2" fill="currentColor" aria-hidden="true" />
    </button>
    <button v-if="fileBtn" type="button" :aria-label="$t('list__file')" @contextmenu.capture.stop @click.stop="handleClick('file')">
      <FolderOpen :size="14" :stroke-width="1.9" aria-hidden="true" />
    </button>
    <button v-if="searchBtn" type="button" :aria-label="$t('list__search')" @contextmenu.capture.stop @click.stop="handleClick('search')">
      <Search :size="14" :stroke-width="1.9" aria-hidden="true" />
    </button>
    <button v-if="removeBtn" type="button" :aria-label="$t('list__remove')" @click.stop="handleClick('remove')">
      <Trash2 :size="14" :stroke-width="1.9" aria-hidden="true" />
    </button>
  </div>
</template>

<script>
import { Download, FolderOpen, ListPlus, Pause, Play, Search, Trash2 } from '@lucide/vue'
import { appSetting } from '@renderer/store/setting'

export default {
  components: {
    Download,
    FolderOpen,
    ListPlus,
    Pause,
    Play,
    Search,
    Trash2,
  },
  props: {
    index: {
      type: Number,
      required: true,
    },
    startBtn: {
      type: Boolean,
      default: false,
    },
    pauseBtn: {
      type: Boolean,
      default: false,
    },
    removeBtn: {
      type: Boolean,
      default: false,
    },
    downloadBtn: {
      type: Boolean,
      default: true,
    },
    playBtn: {
      type: Boolean,
      default: true,
    },
    listAddBtn: {
      type: Boolean,
      default: true,
    },
    searchBtn: {
      type: Boolean,
      default: false,
    },
    fileBtn: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['btn-click'],
  setup() {
    return {
      appSetting,
    }
  },
  methods: {
    handleClick(action) {
      this.$emit('btn-click', { action, index: this.index })
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btns {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  line-height: 1;

  button {
    background-color: transparent;
    border: none;
    border-radius: @radius-sm;
    cursor: pointer;
    width: 28px;
    height: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--color-font-label);
    outline: none;
    transition: background-color @transition-fast, color @transition-fast;
    padding: 0;

    &:hover {
      background-color: var(--ui-hover-surface);
      color: var(--color-primary);
    }

    &:active {
      background-color: var(--ui-active-surface);
    }
  }
}
</style>
