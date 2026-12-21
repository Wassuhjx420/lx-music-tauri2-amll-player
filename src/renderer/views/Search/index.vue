<template>
  <div :class="$style.container">
    <div :class="$style.header">
      <div :class="$style.searchShell" @focusout="handleInputBlur">
        <div :class="[$style.searchPill, { [$style.focused]: inputFocused }]">
          <Search :size="18" :stroke-width="2" :class="$style.searchIcon" aria-hidden="true" />
          <input
            ref="inputRef"
            v-model.trim="inputValue"
            data-ym-search-input
            type="text"
            :placeholder="$t('search__welcome')"
            @focus="handleInputFocus"
            @input="handleInputChange"
            @keyup.enter="handleSubmit"
            @keydown.arrow-down.prevent="handleTipDown"
            @keydown.arrow-up.prevent="handleTipUp"
          >
          <button
            v-if="inputValue"
            type="button"
            :class="$style.clearBtn"
            aria-label="Clear search"
            @click="handleClear"
          >
            <X :size="14" :stroke-width="2.2" aria-hidden="true" />
          </button>
        </div>

        <transition
          :enter-active-class="$style.tipEnterActive"
          :enter-from-class="$style.tipEnterFrom"
          :leave-active-class="$style.tipLeaveActive"
          :leave-to-class="$style.tipLeaveTo"
        >
          <div v-if="visibleTips && tipList.length" :class="$style.tipDropdown">
            <button
              v-for="(item, index) in tipList"
              :key="item"
              type="button"
              :class="[$style.tipItem, { [$style.tipActive]: tipSelectIndex === index }]"
              @mousedown.prevent="handleTipClick(item)"
              @mouseenter="tipSelectIndex = index"
            >
              <Search :size="13" :stroke-width="1.9" aria-hidden="true" />
              <span>{{ item }}</span>
            </button>
          </div>
        </transition>
      </div>

      <div :class="$style.filterBar">
        <div ref="typeTabsRef" :class="$style.typeTabs" role="tablist">
          <div
            v-show="typeUnderlineVisible"
            :class="[$style.typeUnderline, { [$style.underlineAnimate]: typeUnderlineAnimate }]"
            :style="typeUnderlineStyle"
            aria-hidden="true"
          />
          <button
            v-for="item in searchTypes"
            :key="item.id"
            :data-indicator-key="item.id"
            type="button"
            role="tab"
            :aria-selected="searchType === item.id"
            :class="[$style.typeTab, { [$style.active]: searchType === item.id }]"
            @click="handleTypeChange(item.id)"
          >
            <span>{{ item.label }}</span>
            <sup v-if="searchText && item.count > 0" :class="$style.tabCount">{{ item.count }}</sup>
          </button>
        </div>

        <div ref="sourceTabsRef" :class="$style.sourceTabs" role="tablist">
          <div
            v-show="sourcePillVisible"
            :class="[$style.sourceSlidingPill, { [$style.pillAnimate]: sourcePillAnimate }]"
            :style="sourcePillStyle"
            aria-hidden="true"
          />
          <button
            v-for="src in sources"
            :key="src.id"
            :data-indicator-key="src.id"
            type="button"
            role="tab"
            :aria-selected="source === src.id"
            :class="[$style.sourceTab, { [$style.active]: source === src.id }]"
            @click="handleSourceChange(src.id)"
          >
            <span :class="$style.sourceLabel">{{ src.label }}</span>
          </button>
        </div>
      </div>
    </div>

    <div :class="$style.main">
      <transition
        :enter-active-class="$style.resultEnterActive"
        :enter-from-class="$style.resultEnterFrom"
      >
        <all-overview
          v-if="searchType == 'all' && searchText"
          :source-id="source"
          @switch-type="handleTypeChange"
          @add-to-list="handleAddToList"
        />
        <song-list-list v-else-if="searchType == 'songlist' && searchText" :page="page" :source-id="songlistSource" />
        <album-list v-else-if="searchType == 'album' && searchText" :page="page" :source-id="albumSource" />
        <singer-list v-else-if="searchType == 'singer' && searchText" :page="page" :source-id="singerSource" />
        <music-list v-else-if="searchText" :page="page" :source-id="source" />
        <blank-view v-else :visible="!searchText" :source="source" />
      </transition>
    </div>

    <common-list-add-modal v-model:show="isShowAddModal" :music-info="addModalMusicInfo" teleport="#view" />
  </div>
</template>

<script>
import { computed, ref, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { Search, X } from '@lucide/vue'
import { debounce } from '@common/utils'
import music from '@renderer/utils/musicSdk'
import { searchText } from '@renderer/store/search/state'
import { setSearchText } from '@renderer/store/search/action'
import { getSearchSetting, setSearchSetting } from '@renderer/utils/data'
import { sources as _sources, listInfos as musicListInfos } from '@renderer/store/search/music'
import { listInfos as albumListInfos } from '@renderer/store/search/album'
import { listInfos as singerListInfos } from '@renderer/store/search/singer'
import { listInfos as songlistListInfos } from '@renderer/store/search/songlist'
import { sourceNames } from '@renderer/store'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'

import AllOverview from './AllOverview.vue'
import MusicList from './MusicList/index.vue'
import SongListList from './SongListList/index.vue'
import AlbumList from './AlbumList/index.vue'
import SingerList from './SingerList/index.vue'
import BlankView from './components/BlankView.vue'

const source = ref('kw')
const searchType = ref(null)
const page = ref(1)

const verifyQueryParams = async(to, from, next) => {
  let _source = to.query.source
  let _type = to.query.type
  let _page = to.query.page

  if (_source == null || _type == null) {
    const setting = await getSearchSetting()
    _source ??= setting.source
    if (_type == null) {
      let upgraded = false
      try {
        upgraded = window.localStorage.getItem('ym_search_all_v1') === '1'
        if (!upgraded) window.localStorage.setItem('ym_search_all_v1', '1')
      } catch {}
      _type = upgraded ? setting.type : 'all'
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, type: _type, page: _page },
    })
    return
  }
  source.value = _source
  searchType.value = _type

  if (_page) page.value = parseInt(_page)

  if (to.query.text != null) {
    searchText.value = to.query.text
    if (!_page) page.value = 1
  }
  next()
  void setSearchSetting({ source: _source, type: _type })
}

export default {
  components: {
    AllOverview,
    MusicList,
    SongListList,
    AlbumList,
    SingerList,
    BlankView,
    Search,
    X,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  setup() {
    const route = useRoute()
    const router = useRouter()
    const inputRef = ref(null)
    const typeTabsRef = ref(null)
    const sourceTabsRef = ref(null)
    const inputValue = ref(searchText.value || '')
    const inputFocused = ref(false)
    const visibleTips = ref(false)
    const tipList = ref([])
    const tipSelectIndex = ref(-1)
    let prevTempSearchSource = ''

    watch(searchText, (val) => {
      if (val !== inputValue.value) inputValue.value = val || ''
    })

    const runTipSearch = debounce(async() => {
      const q = inputValue.value
      if (!q) {
        tipList.value = []
        if (prevTempSearchSource) music[prevTempSearchSource]?.tipSearch?.cancelTipSearch?.()
        return
      }
      const { temp_source } = await getSearchSetting()
      prevTempSearchSource ||= temp_source
      music[prevTempSearchSource]?.tipSearch?.search(q).then(list => {
        tipList.value = list || []
        tipSelectIndex.value = -1
      }).catch(() => {})
    }, 80)

    const handleInputFocus = () => {
      inputFocused.value = true
      visibleTips.value = true
      if (inputValue.value) runTipSearch()
    }

    const handleInputBlur = (e) => {
      if (e.currentTarget && e.relatedTarget && e.currentTarget.contains(e.relatedTarget)) return
      setTimeout(() => {
        inputFocused.value = false
        visibleTips.value = false
      }, 120)
    }

    const handleInputChange = () => {
      visibleTips.value = true
      runTipSearch()
    }

    const commitSearch = (text) => {
      visibleTips.value = false
      tipSelectIndex.value = -1
      const queryText = text.trim()
      if (!queryText) {
        setSearchText('')
        void router.replace({
          path: route.path,
          query: {
            ...route.query,
            text: '',
            page: 1,
          },
        })
        return
      }
      void router.replace({
        path: route.path,
        query: {
          ...route.query,
          text: queryText,
          page: 1,
        },
      })
    }

    const handleSubmit = () => {
      if (tipSelectIndex.value >= 0 && tipList.value[tipSelectIndex.value]) {
        const picked = tipList.value[tipSelectIndex.value]
        inputValue.value = picked
        commitSearch(picked)
        return
      }
      commitSearch(inputValue.value)
    }

    const handleTipClick = (item) => {
      inputValue.value = item
      commitSearch(item)
    }

    const handleClear = () => {
      inputValue.value = ''
      tipList.value = []
      commitSearch('')
      inputRef.value?.focus()
    }

    const handleTipDown = () => {
      if (!tipList.value.length) return
      tipSelectIndex.value = tipSelectIndex.value + 1 < tipList.value.length ? tipSelectIndex.value + 1 : 0
    }

    const handleTipUp = () => {
      if (!tipList.value.length) return
      tipSelectIndex.value = tipSelectIndex.value - 1 < -1 ? tipList.value.length - 1 : tipSelectIndex.value - 1
    }

    const sources = computed(() => {
      return _sources.map(id => {
        return {
          id,
          label: sourceNames.value[id],
        }
      })
    })

    const handleSourceChange = (id) => {
      void router.replace({
        path: route.path,
        query: {
          ...route.query,
          source: id,
          page: 1,
        },
      })
    }

    const albumSource = computed(() => (albumListInfos[source.value] ? source.value : 'all'))
    const singerSource = computed(() => (singerListInfos[source.value] ? source.value : 'all'))
    const songlistSource = computed(() => (songlistListInfos[source.value] ? source.value : 'all'))

    const searchTypes = computed(() => {
      const musicTotal = musicListInfos[source.value]?.total ?? 0
      const albumTotal = albumListInfos[albumSource.value]?.total ?? 0
      const singerTotal = singerListInfos[singerSource.value]?.total ?? 0
      const songlistTotal = songlistListInfos[songlistSource.value]?.total ?? 0

      return [
        { label: window.i18n.t('search__type_all'), id: 'all', count: 0 },
        { label: window.i18n.t('search__type_music'), id: 'music', count: musicTotal },
        { label: window.i18n.t('search__type_album'), id: 'album', count: albumTotal },
        { label: window.i18n.t('search__type_singer'), id: 'singer', count: singerTotal },
        { label: window.i18n.t('search__type_songlist'), id: 'songlist', count: songlistTotal },
      ]
    })

    const isShowAddModal = ref(false)
    const addModalMusicInfo = ref(null)
    const handleAddToList = (song) => {
      addModalMusicInfo.value = song
      isShowAddModal.value = true
    }

    const handleTypeChange = (type) => {
      void router.replace({
        path: route.path,
        query: {
          ...route.query,
          type,
          page: 1,
        },
      })
    }

    const {
      pillVisible: typeUnderlineVisible,
      pillAnimate: typeUnderlineAnimate,
      pillStyle: typeUnderlineStyle,
    } = useSlidingIndicator(typeTabsRef, () => searchType.value, {
      mode: 'underline',
      watchSource: () => [searchText.value, searchTypes.value.map(i => i.count).join(',')],
    })

    const {
      pillVisible: sourcePillVisible,
      pillAnimate: sourcePillAnimate,
      pillStyle: sourcePillStyle,
    } = useSlidingIndicator(sourceTabsRef, () => source.value, {
      mode: '2d',
      watchSource: () => sources.value.length,
    })

    return {
      inputRef,
      typeTabsRef,
      sourceTabsRef,
      typeUnderlineVisible,
      typeUnderlineAnimate,
      typeUnderlineStyle,
      sourcePillVisible,
      sourcePillAnimate,
      sourcePillStyle,
      inputValue,
      inputFocused,
      visibleTips,
      tipList,
      tipSelectIndex,
      handleInputFocus,
      handleInputBlur,
      handleInputChange,
      handleSubmit,
      handleTipClick,
      handleClear,
      handleTipDown,
      handleTipUp,
      sources,
      source,
      handleSourceChange,
      searchTypes,
      searchType,
      albumSource,
      singerSource,
      songlistSource,
      isShowAddModal,
      addModalMusicInfo,
      handleAddToList,
      handleTypeChange,
      page,
      searchText,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  display: flex;
  flex-flow: column nowrap;
}

.header {
  padding: 4px 28px 10px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.searchShell {
  position: relative;
  width: 100%;
  z-index: 20;
}

.searchPill {
  height: 46px;
  padding: 0 14px 0 18px;
  border-radius: @radius-pill;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  display: flex;
  align-items: center;
  gap: 12px;
  box-sizing: border-box;
  transition: background-color 160ms ease, border-color 160ms ease;

  &:hover:not(.focused) {
    background-color: var(--ym-glass-surface);
    border-color: var(--ym-line-strong);
  }

  &.focused {
    background-color: var(--ym-raised);
    border-color: var(--ym-line-strong);
  }

  input {
    flex: 1 1 auto;
    min-width: 0;
    border: none;
    background: transparent;
    outline: none;
    font-size: 15px;
    font-weight: 500;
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

.clearBtn {
  flex: none;
  width: 26px;
  height: 26px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;

  &:hover {
    color: var(--ym-ink);
  }
}

.tipDropdown {
  position: absolute;
  left: 0;
  right: 0;
  top: 52px;
  padding: 6px;
  border-radius: 18px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 280px;
  overflow-y: auto;
  transform-origin: top center;
  transform: translate3d(0, 0, 0);
  backface-visibility: hidden;
  -webkit-backface-visibility: hidden;
}

.tipEnterActive {
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);
}

.tipLeaveActive {
  .mixin-motion-crisp();
  pointer-events: none;
  transition:
    opacity var(--motion-dur-micro) var(--motion-ease-exit),
    transform var(--motion-dur-micro) var(--motion-ease-exit);
}

.tipEnterFrom,
.tipLeaveTo {
  opacity: 0;
  transform: translate3d(0, -6px, 0);
}

.tipItem {
  border: none;
  background: transparent;
  padding: 9px 12px;
  border-radius: 12px;
  color: var(--ym-ink);
  font-size: 13.5px;
  text-align: left;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 10px;
  transition: background-color 120ms ease;

  svg {
    color: var(--ym-muted);
    flex: none;
  }

  &:hover,
  &.tipActive {
    background-color: var(--ym-glass-raised);
  }
}

.filterBar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
}

.typeTabs {
  position: relative;
  display: flex;
  align-items: center;
  gap: 24px;
}

.typeUnderline {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  border-radius: 2px;
  background-color: var(--ym-ink);
  pointer-events: none;
  transition: none;
  .mixin-motion-crisp();

  &.underlineAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.typeTab {
  position: relative;
  border: none;
  background: transparent;
  padding: 6px 0 8px;
  display: inline-flex;
  align-items: flex-start;
  gap: 3px;
  font-size: 14px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;
  outline: none;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--ym-ink);
  }

  &.active {
    color: var(--ym-ink);

    .tabCount {
      color: var(--ym-muted);
    }
  }
}

.tabCount {
  font-size: 10.5px;
  font-weight: 500;
  line-height: 1;
  color: var(--ym-faint);
  font-variant-numeric: tabular-nums;
  transform: translateY(-1px);
}

.sourceTabs {
  position: relative;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px;
}

.sourceSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-pill;
  background-color: var(--ym-glass-raised);
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.16);
  pointer-events: none;
  z-index: 0;
  transition: none;
  .mixin-motion-crisp();

  &.pillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.sourceTab {
  position: relative;
  z-index: 1;
  border: none;
  background: transparent;
  padding: 5px 10px;
  border-radius: @radius-pill;
  font-size: 12px;
  font-weight: 600;
  color: var(--ym-faint);
  cursor: pointer;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--ym-muted);
  }

  &.active {
    color: var(--ym-ink);
  }
}

.sourceLabel {
  position: relative;
  z-index: 1;
}

.main {
  position: relative;
  flex: auto;
  min-height: 0;
}

.resultEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.resultEnterFrom {
  opacity: 0;
}
</style>
