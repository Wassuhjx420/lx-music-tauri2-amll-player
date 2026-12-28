<template>
  <div :class="$style.container">
    <aside :class="$style.leftCol">
      <div
        :class="$style.heroCard"
        :style="cardStyle"
      >
        <div :class="$style.coverWrap">
          <img
            v-if="coverUrl"
            :src="coverUrl"
            loading="eager"
            decoding="async"
            alt=""
          >
          <div v-else :class="$style.emptyCover">
            <Disc3 :size="44" :stroke-width="1.5" aria-hidden="true" />
          </div>
        </div>

        <div :class="$style.heroMeta">
          <span :class="$style.overline">{{ $t('song_list') }}</span>
          <h2 :class="$style.title" :title="listDetailInfo.info.name">
            {{ listDetailInfo.info.name || $t('song_list') }}
          </h2>

          <div v-if="listDetailInfo.info.author || listDetailInfo.info.play_count || listDetailInfo.total" :class="$style.subMeta">
            <span v-if="listDetailInfo.info.author" :class="$style.authorChip">
              {{ listDetailInfo.info.author }}
            </span>
            <span v-if="listDetailInfo.info.play_count" :class="$style.statChip">
              <Headphones :size="12" :stroke-width="2" aria-hidden="true" />
              {{ listDetailInfo.info.play_count }}
            </span>
            <span v-if="listDetailInfo.total" :class="$style.statChip">
              {{ listDetailInfo.total }} {{ labels.tracksUnit }}
            </span>
          </div>

          <p v-if="listDetailInfo.info.desc" :class="$style.desc" :title="listDetailInfo.info.desc">
            {{ listDetailInfo.info.desc }}
          </p>
        </div>

        <div :class="$style.ctaRow">
          <button
            type="button"
            :class="$style.playPill"
            :disabled="!!listDetailInfo.noItemLabel"
            @click="playSongListDetail(listDetailInfo.id, listDetailInfo.source, displayList, 0)"
          >
            <Play :size="15" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
            <span>{{ $t('list__play') }}</span>
          </button>

          <button
            type="button"
            :class="$style.circleBtn"
            :disabled="!!listDetailInfo.noItemLabel || !displayList.length"
            :aria-label="labels.shufflePlay"
            @click="handleShufflePlay"
          >
            <Shuffle :size="16" :stroke-width="2" aria-hidden="true" />
          </button>

          <button
            type="button"
            :class="[$style.circleBtn, { [$style.collected]: isCollected }]"
            :disabled="!!listDetailInfo.noItemLabel || !listDetailInfo.id"
            :aria-label="isCollected ? labels.uncollectPlaylist : labels.collectPlaylist"
            :title="isCollected ? labels.uncollectPlaylist : labels.collectPlaylist"
            @click="handleCollect"
          >
            <Heart :size="16" :stroke-width="2" :fill="isCollected ? 'currentColor' : 'none'" aria-hidden="true" />
          </button>
        </div>
      </div>
    </aside>

    <section :class="$style.rightCol">
      <div :class="$style.rightToolbar">
        <div :class="$style.inlineSearch">
          <Search :size="14" :stroke-width="2" :class="$style.searchIcon" aria-hidden="true" />
          <input
            v-model="filterText"
            type="text"
            :placeholder="labels.searchPlaceholder"
          >
          <button
            v-if="filterText"
            type="button"
            :class="$style.clearFilterBtn"
            aria-label="Clear filter"
            ignore-tip
            @click="filterText = ''"
          >
            <X :size="12" :stroke-width="2.2" aria-hidden="true" />
          </button>
        </div>

        <div ref="sortTabsRef" :class="$style.sortTabs" role="tablist">
          <div
            v-show="sortUnderlineVisible"
            :class="[$style.sortUnderline, { [$style.sortUnderlineAnimate]: sortUnderlineAnimate }]"
            :style="sortUnderlineStyle"
            aria-hidden="true"
          />
          <button
            v-for="tab in sortOptions"
            :key="tab.id"
            :data-indicator-key="tab.id"
            type="button"
            role="tab"
            :aria-selected="sortMode === tab.id"
            :class="[$style.sortTab, { [$style.active]: sortMode === tab.id }]"
            @click="sortMode = tab.id"
          >
            {{ tab.label }}
          </button>
        </div>
      </div>

      <div :class="$style.list">
        <material-online-list
          ref="listRef"
          :page="listDetailInfo.page"
          :limit="listDetailInfo.limit"
          :total="listDetailInfo.total"
          :list="displayList"
          :no-item="listDetailInfo.noItemLabel"
          @play-list="handlePlayFilteredList"
          @toggle-page="togglePage"
        />
      </div>
    </section>
  </div>
</template>

<script lang="ts">
import { computed, ref, watch } from '@common/utils/vueTools'
import { Disc3, Headphones, Heart, Play, Search, Shuffle, X } from '@lucide/vue'
import { listDetailInfo } from '@renderer/store/songList/state'
import { setVisibleListDetail } from '@renderer/store/songList/action'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'
import { useCoverTone } from '@renderer/utils/coverTone'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import { isSongListCollected, playSongListDetail, toggleSongListCollect } from './action'
import useList from './useList'
import useKeyBack from './useKeyBack'

const source = ref<LX.OnlineSource>('kw')
const id = ref<string>('')
const page = ref<number>(1)
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)

interface Query {
  source?: string
  id?: string
  page?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _id = to.query.id
  let _page: string | undefined = to.query.page
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  if (_source == null || _id == null) {
    if (listDetailInfo.key) {
      _source = listDetailInfo.source
      _id = listDetailInfo.id
      _page = listDetailInfo.page.toString()
      _picUrl = listDetailInfo.info.img
    } else {
      setVisibleListDetail(false)
      next({ path: '/songList/list', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, id: _id, page: _page, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleListDetail(true)
  source.value = _source as LX.OnlineSource
  id.value = _id
  page.value = _page ? parseInt(_page) : 1
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}

export default {
  components: {
    Disc3,
    Headphones,
    Heart,
    Play,
    Search,
    Shuffle,
    X,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  beforeRouteLeave() {
    setVisibleListDetail(false)
  },
  setup() {
    const router = useRouter()
    const route = useRoute()
    const t = useI18n()

    const filterText = ref('')
    const sortMode = ref<'default' | 'title' | 'album'>('default')
    const sortTabsRef = ref<HTMLElement | null>(null)

    const {
      listRef,
      listDetailInfo,
      getListData,
    } = useList()

    const coverUrl = computed(() => picUrl.value || (listDetailInfo.info.img ?? ''))
    const { tone } = useCoverTone(coverUrl)

    const cardStyle = computed(() => ({
      '--pl-card-bg': tone.value.card,
      '--pl-card-ink': tone.value.onCard,
      '--pl-card-muted': tone.value.cardMuted,
      '--pl-card-btn-bg': tone.value.isLightCard ? '#0b0b0d' : '#ffffff',
      '--pl-card-btn-ink': tone.value.isLightCard ? '#ffffff' : '#0b0b0d',
      '--pl-card-ghost': tone.value.isLightCard ? 'rgba(11, 11, 13, 0.12)' : 'rgba(255, 255, 255, 0.16)',
      '--pl-card-ghost-hover': tone.value.isLightCard ? 'rgba(11, 11, 13, 0.2)' : 'rgba(255, 255, 255, 0.24)',
    }))

    const labels = computed(() => {
      const marker = t('song_list')
      if (marker === '歌单') {
        return {
          searchPlaceholder: '在歌单中筛选歌曲...',
          sortDefault: '默认',
          sortTitle: '歌名 A-Z',
          sortAlbum: '专辑 A-Z',
          shufflePlay: '随机播放',
          tracksUnit: '首',
          collectPlaylist: '收藏歌单',
          uncollectPlaylist: '取消收藏歌单',
        }
      }
      if (marker === '歌單') {
        return {
          searchPlaceholder: '在歌單中篩選歌曲...',
          sortDefault: '預設',
          sortTitle: '歌名 A-Z',
          sortAlbum: '專輯 A-Z',
          shufflePlay: '隨機播放',
          tracksUnit: '首',
          collectPlaylist: '收藏歌單',
          uncollectPlaylist: '取消收藏歌單',
        }
      }
      return {
        searchPlaceholder: 'Search in playlist...',
        sortDefault: 'Default',
        sortTitle: 'Title A-Z',
        sortAlbum: 'Album A-Z',
        shufflePlay: 'Shuffle',
        tracksUnit: 'tracks',
        collectPlaylist: 'Collect playlist',
        uncollectPlaylist: 'Remove playlist from library',
      }
    })

    const isCollected = computed(() => Boolean(listDetailInfo.id) && isSongListCollected(listDetailInfo.id, listDetailInfo.source))

    const handleCollect = () => {
      if (!listDetailInfo.id) return
      const detailDesc = listDetailInfo.desc ?? ''
      const infoDesc = listDetailInfo.info.desc ?? ''
      void toggleSongListCollect(listDetailInfo.id, listDetailInfo.source, {
        name: listDetailInfo.info.name,
        img: listDetailInfo.info.img,
        desc: detailDesc || infoDesc || undefined,
        author: listDetailInfo.info.author,
      })
    }

    const sortOptions = computed(() => [
      { id: 'default' as const, label: labels.value.sortDefault },
      { id: 'title' as const, label: labels.value.sortTitle },
      { id: 'album' as const, label: labels.value.sortAlbum },
    ])

    const {
      pillVisible: sortUnderlineVisible,
      pillAnimate: sortUnderlineAnimate,
      pillStyle: sortUnderlineStyle,
    } = useSlidingIndicator(sortTabsRef, () => sortMode.value, {
      mode: 'underline',
      watchSource: () => labels.value.sortTitle,
    })

    const displayList = computed(() => {
      const q = filterText.value.trim().toLowerCase()
      let items = q
        ? listDetailInfo.list.filter(item =>
          item.name.toLowerCase().includes(q) ||
          item.singer.toLowerCase().includes(q) ||
          (item.meta.albumName || '').toLowerCase().includes(q),
        )
        : listDetailInfo.list

      if (sortMode.value !== 'default') {
        items = [...items].sort((a, b) => {
          const av = sortMode.value === 'title' ? a.name : (a.meta.albumName || '')
          const bv = sortMode.value === 'title' ? b.name : (b.meta.albumName || '')
          return av.localeCompare(bv)
        })
      }
      return items
    })

    const handlePlayFilteredList = (index: number) => {
      void playSongListDetail(listDetailInfo.id, listDetailInfo.source, displayList.value, index)
    }

    const handleShufflePlay = () => {
      if (!displayList.value.length) return
      const idx = Math.floor(Math.random() * displayList.value.length)
      void playSongListDetail(listDetailInfo.id, listDetailInfo.source, displayList.value, idx)
    }

    const togglePage = (nextPage: number) => {
      void getListData(source.value, id.value, nextPage, refresh.value)
    }

    const handleBack = () => {
      setVisibleListDetail(false)
      if (window.history.state?.back != null) {
        router.back()
        return
      }
      if (window.lx.songListInfo.fromName && window.lx.songListInfo.fromName != route.name) {
        void router.replace({ name: window.lx.songListInfo.fromName })
      } else {
        void router.replace('/songList/list')
      }
    }

    useKeyBack(handleBack)

    watch([source, id, page, refresh], async([_source, _id, _page, _refresh]) => {
      if (!_source || !_id) return router.replace({ path: '/songList/list' })
      filterText.value = ''
      sortMode.value = 'default'
      void getListData(_source, _id, _page, _refresh)
    }, {
      immediate: true,
    })

    return {
      coverUrl,
      cardStyle,
      labels,
      sortOptions,
      sortTabsRef,
      sortUnderlineVisible,
      sortUnderlineAnimate,
      sortUnderlineStyle,
      filterText,
      sortMode,
      displayList,
      listDetailInfo,
      listRef,
      togglePage,
      isCollected,
      handleCollect,
      playSongListDetail,
      handlePlayFilteredList,
      handleShufflePlay,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  display: flex;
  flex-flow: row nowrap;
  gap: 24px;
  padding: 6px 24px 0;
  box-sizing: border-box;
  overflow: hidden;
}

.leftCol {
  flex: none;
  width: clamp(244px, 24vw, 294px);
  display: flex;
  flex-direction: column;
  padding-bottom: 104px;
  min-height: 0;
  box-sizing: border-box;
}

.heroCard {
  flex: 1 1 auto;
  min-height: 0;
  max-height: 100%;
  overflow-y: auto;
  border-radius: 24px;
  padding: 18px;
  box-sizing: border-box;
  background-color: var(--pl-card-bg);
  color: var(--pl-card-ink);
  box-shadow: 0 18px 40px -12px rgba(0, 0, 0, 0.35);
  display: flex;
  flex-direction: column;
  gap: 14px;
  transition: background-color 480ms cubic-bezier(0.22, 1, 0.36, 1), color 240ms ease;

  &::-webkit-scrollbar {
    width: 0;
  }
}

.coverWrap {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 16px;
  overflow: hidden;
  background-color: rgba(0, 0, 0, 0.16);
  box-shadow: 0 12px 28px rgba(0, 0, 0, 0.28);
  flex: none;

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.emptyCover {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--pl-card-muted);
}

.heroMeta {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.overline {
  font-size: 12px;
  font-weight: 600;
  color: var(--pl-card-muted);
  letter-spacing: 0.02em;
}

.title {
  margin: 0;
  font-size: clamp(20px, 2vw, 25px);
  font-weight: 800;
  line-height: 1.14;
  letter-spacing: -0.025em;
  color: var(--pl-card-ink);
  .mixin-ellipsis-2();
  word-break: normal;
  overflow-wrap: break-word;
}

.subMeta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 2px;
}

.authorChip,
.statChip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 9px;
  border-radius: @radius-pill;
  background-color: var(--pl-card-ghost);
  color: var(--pl-card-ink);
  font-size: 11.5px;
  font-weight: 600;
  .mixin-tabular-nums();
  max-width: 100%;
  .mixin-ellipsis-1();
}

.desc {
  margin: 4px 0 0;
  font-size: 12.5px;
  line-height: 1.48;
  color: var(--pl-card-muted);
  .mixin-ellipsis(4);
  word-break: normal;
  overflow-wrap: break-word;
}

.ctaRow {
  margin-top: auto;
  padding-top: 6px;
  display: flex;
  align-items: center;
  gap: 10px;
}

.playPill {
  height: 40px;
  padding: 0 20px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--pl-card-btn-bg);
  color: var(--pl-card-btn-ink);
  font-size: 13.5px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  cursor: pointer;
  outline: none;
  transition: opacity @transition-fast;

  &:hover:not(:disabled) {
    opacity: 0.92;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.circleBtn {
  width: 40px;
  height: 40px;
  border: none;
  border-radius: 50%;
  background-color: var(--pl-card-ghost);
  color: var(--pl-card-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  outline: none;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover:not(:disabled) {
    background-color: var(--pl-card-ghost-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, ease, var(--motion-ease-press-down);
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  &.collected {
    background-color: var(--pl-card-btn-bg);
    color: var(--pl-card-btn-ink);
  }
}

.rightCol {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.rightToolbar {
  flex: none;
  padding: 2px 14px 10px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}

.inlineSearch {
  position: relative;
  flex: 0 1 240px;
  min-width: 150px;
  height: 36px;
  padding: 0 10px 0 12px;
  border-radius: @radius-pill;
  background-color: var(--ym-glass-surface);
  display: flex;
  align-items: center;
  gap: 8px;
  transition: background-color 160ms ease, box-shadow 160ms ease;

  &:focus-within {
    background-color: var(--ym-glass-raised);
    box-shadow: 0 0 0 1px var(--ym-line-strong);
  }

  input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    outline: none;
    font-size: 13px;
    color: var(--ym-ink);

    &::placeholder {
      color: var(--ym-faint);
    }
  }
}

.searchIcon {
  flex: none;
  color: var(--ym-muted);
}

.clearFilterBtn {
  width: 18px;
  height: 18px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;

  &:hover {
    color: var(--ym-ink);
  }
}

.sortTabs {
  position: relative;
  flex: none;
  display: flex;
  align-items: center;
  gap: 18px;
}

.sortUnderline {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  border-radius: 2px;
  background-color: var(--ym-ink);
  pointer-events: none;
  transition: none;
  .mixin-motion-crisp();

  &.sortUnderlineAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.sortTab {
  position: relative;
  border: none;
  background: transparent;
  padding: 6px 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;
  outline: none;
  white-space: nowrap;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--ym-ink);
  }

  &.active {
    color: var(--ym-ink);
  }
}

.list {
  position: relative;
  width: 100%;
  min-height: 0;
  flex: auto;
  height: 100%;
}

@media (max-width: 820px) {
  .container {
    flex-direction: column;
    gap: 12px;
    padding: 4px 16px 0;
  }

  .leftCol {
    width: 100%;
    padding-bottom: 0;
  }

  .heroCard {
    flex-direction: row;
    align-items: center;
    padding: 14px;
    max-height: none;
  }

  .coverWrap {
    width: 104px;
    height: 104px;
  }

  .desc {
    display: none;
  }

  .ctaRow {
    margin-top: 0;
    margin-left: auto;
  }
}
</style>
