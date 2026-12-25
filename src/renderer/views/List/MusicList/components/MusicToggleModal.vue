<template>
  <material-modal :show="show" :close-btn="false" teleport="#view" bg-close max-width="calc(100vw - 32px)" max-height="80%" @close="handleClose">
    <main :class="$style.main">
      <header :class="$style.header">
        <div :class="$style.heading">
          <h2 :class="$style.title">歌曲换源</h2>
          <p v-if="musicInfo" :class="$style.subtitle">
            <span>{{ musicInfo.name }}</span>
            <span v-if="musicInfo.singer"> · {{ musicInfo.singer }}</span>
            <span :class="$style.sourceChip">{{ musicInfo.source }}</span>
          </p>
        </div>
        <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="handleClose">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </header>

      <div v-if="tabs.length" :class="$style.tabBar">
        <base-tab v-model="source" :class="$style.tab" :list="tabs" />
      </div>

      <div class="scroll" :class="$style.list">
        <template v-if="list.length">
          <div
            v-for="item in list"
            :key="item.id"
            :class="[$style.listItem, { [$style.itemSelected]: toggleMusicInfo && toggleMusicInfo.id === item.id }]"
            @click="handleSelect(item)"
          >
            <div :class="$style.textContent">
              <div :class="$style.trackName" :title="item.name">{{ item.name }}</div>
              <div :class="$style.trackSub">
                {{ item.singer }}<span v-if="item.meta.albumName"> · {{ item.meta.albumName }}</span>
              </div>
            </div>
            <div :class="$style.interval">{{ item.interval || '--:--' }}</div>
            <div :class="$style.btns">
              <button type="button" :class="$style.iconBtn" aria-label="打开详情" @click.stop="openDetail(item)">
                <ExternalLink :size="14" :stroke-width="2" aria-hidden="true" />
              </button>
              <button type="button" :class="[$style.iconBtn, $style.playBtn]" aria-label="试听" @click.stop="handlePlay(item)">
                <Play :size="14" fill="currentColor" :stroke-width="2" aria-hidden="true" />
              </button>
            </div>
          </div>
        </template>
        <div v-else :class="$style.noItem">
          <p v-text="noItemLabel" />
        </div>
      </div>

      <footer :class="$style.footer">
        <div v-if="musicInfo" :class="$style.compare">
          <div :class="$style.compareItem">
            <div :class="$style.compareTop">
              <span :class="$style.compareName">{{ musicInfo.name }}</span>
              <span :class="$style.sourceChip">{{ musicInfo.source }}</span>
            </div>
            <div :class="$style.compareSub">{{ musicInfo.singer }} · {{ musicInfo.interval || '--:--' }}</div>
          </div>
          <template v-if="toggleMusicInfo">
            <ArrowRight :size="15" :stroke-width="2.1" :class="$style.arrowIcon" aria-hidden="true" />
            <div :class="$style.compareItem">
              <div :class="$style.compareTop">
                <span :class="$style.compareName">{{ toggleMusicInfo.name }}</span>
                <span :class="$style.sourceChip">{{ toggleMusicInfo.source }}</span>
              </div>
              <div :class="$style.compareSub">{{ toggleMusicInfo.singer }} · {{ toggleMusicInfo.interval || '--:--' }}</div>
            </div>
          </template>
        </div>
        <button
          type="button"
          :class="$style.confirmBtn"
          :disabled="!toggleMusicInfo || musicInfo?.id == toggleMusicInfo.id"
          @click="handleConfirm"
        >
          {{ $t('music_toggle_confirm') }}
        </button>
      </footer>
    </main>
  </material-modal>
</template>

<script>
import { ArrowRight, ExternalLink, Play, X } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { openUrl } from '@common/utils/electron'
import { playNext } from '@renderer/core/player'
import { getSourceI18nPrefix } from '@renderer/store'
import { addTempPlayList } from '@renderer/store/player/action'
import { playMusicInfo } from '@renderer/store/player/state'
import { toNewMusicInfo, toOldMusicInfo } from '@renderer/utils'
import musicSdk from '@renderer/utils/musicSdk'
import { markRaw } from 'vue'

export default {
  components: {
    ArrowRight,
    ExternalLink,
    Play,
    X,
  },
  props: {
    show: {
      type: Boolean,
      default: false,
    },
    musicInfo: {
      type: Object,
      default() {
        return {}
      },
    },
  },
  emits: ['update:show', 'toggle'],
  data() {
    return {
      tabs: [],
      lists: {},
      source: '',
      isError: false,
      loading: false,
      searchKey: 0,
      toggleMusicInfo: null,
    }
  },
  computed: {
    list() {
      return this.lists[this.source] ?? []
    },
    noItemLabel() {
      return this.loading ? this.$t('list__loading') : this.isError ? this.$t('list__load_failed') : this.$t('no_item')
    },
  },
  watch: {
    show(n) {
      if (n) {
        this.isError = false
        this.toggleMusicInfo = null
        const musicInfo = this.musicInfo
        if (!musicInfo) return
        this.tabs = []
        this.lists = {}
        this.loading = true
        const searchKey = this.searchKey = Math.random()
        void musicSdk.searchMusic({
          name: musicInfo.name,
          singer: musicInfo.singer,
          source: '',
          albumName: musicInfo.meta?.albumName,
          interval: musicInfo.interval ?? '',
        }).then((lists) => {
          if (this.searchKey != searchKey) return
          const prefix = getSourceI18nPrefix()
          this.tabs = lists.map(item => {
            return {
              id: item.source,
              label: window.i18n.t(prefix + item.source),
            }
          })
          if (lists.length) this.source = lists[0].source
          for (const s of lists) this.lists[s.source] = s.list.map(m => markRaw(toNewMusicInfo(m)))
        }).catch(() => {
          if (this.searchKey != searchKey) return
          this.isError = true
        }).finally(() => {
          if (this.searchKey != searchKey) return
          this.loading = false
        })
      }
    },
  },
  methods: {
    handleClose() {
      this.$emit('update:show', false)
    },
    handleSelect(musicInfo) {
      this.toggleMusicInfo = musicInfo
    },
    handleConfirm() {
      this.$emit('toggle', this.toggleMusicInfo)
    },
    openDetail(minfo) {
      const url = musicSdk[minfo.source]?.getMusicDetailPageUrl(toOldMusicInfo(minfo))
      if (!url) return
      void openUrl(url)
    },
    handlePlay(musicInfo) {
      this.toggleMusicInfo = musicInfo
      const isPlaying = !!playMusicInfo.musicInfo
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo, isTop: true }])
      if (isPlaying) void playNext()
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  width: min(620px, calc(100vw - 40px));
  max-width: 100%;
  height: min(560px, calc(100vh - 120px));
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  min-height: 0;
  color: var(--color-font);
}

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  box-sizing: border-box;
  border-bottom: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.heading {
  min-width: 0;
  flex: 1;
}

.title {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--color-font);
}

.subtitle {
  margin: 5px 0 0;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--color-font-label);
  .mixin-ellipsis-1();
}

.sourceChip {
  flex: none;
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--color-button-background);
  color: var(--color-font);
  font-size: 10.5px;
  font-weight: 700;
  text-transform: uppercase;
}

.closeBtn {
  width: 30px;
  height: 30px;
  flex: none;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);
  }
}

.tabBar {
  flex: none;
  padding: 10px 16px 6px;
}

.tab {
  flex: none;
}

.list {
  flex: 1 1 auto;
  min-height: 120px;
  overflow-y: auto;
  padding: 6px 12px 12px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.listItem {
  position: relative;
  padding: 9px 12px;
  border-radius: 12px;
  border: 1px solid transparent;
  display: flex;
  align-items: center;
  gap: 12px;
  cursor: pointer;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    border-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background-color: var(--ym-surface);
  }

  &.itemSelected {
    background-color: var(--ym-surface);
    border-color: var(--ym-line-strong);
  }
}

.textContent {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.trackName {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--color-font);
  line-height: 1.3;
  .mixin-ellipsis-1();
}

.trackSub {
  font-size: 12px;
  color: var(--color-font-label);
  line-height: 1.25;
  .mixin-ellipsis-1();
}

.interval {
  flex: none;
  font-size: 12px;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}

.btns {
  flex: none;
  display: flex;
  align-items: center;
  gap: 6px;
}

.iconBtn {
  width: 30px;
  height: 30px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--color-font-label);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);
    color: var(--color-font);
  }
}

.playBtn {
  background: var(--color-button-background);
  color: var(--color-font);

  &:hover {
    background: var(--color-button-background-hover);
  }
}

.noItem {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 40px 20px;

  p {
    margin: 0;
    font-size: 13.5px;
    color: var(--color-font-label);
  }
}

.footer {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 12px 18px 16px;
  border-top: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.compare {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
}

.compareItem {
  min-width: 0;
  flex: 0 1 200px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.compareTop {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.compareName {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--color-font);
  .mixin-ellipsis-1();
}

.compareSub {
  font-size: 11.5px;
  color: var(--color-font-label);
  .mixin-ellipsis-1();
}

.arrowIcon {
  flex: none;
  color: var(--color-font-label);
}

.confirmBtn {
  flex: none;
  height: 36px;
  padding: 0 20px;
  border: none;
  border-radius: 999px;
  background: var(--ym-ink, var(--color-font));
  color: var(--color-content-background);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  outline: none;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover:not(:disabled) {
    opacity: 0.88;
  }

  &:disabled {
    opacity: 0.36;
    cursor: not-allowed;
  }
}
</style>
