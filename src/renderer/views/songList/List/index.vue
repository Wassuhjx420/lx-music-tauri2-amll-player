<template>
  <div :class="$style.container">
    <div :class="$style.header">
      <div :class="$style.left">
        <tag-list :source="source" :tag-id="tagId" :sort-id="sortId" />
        <sort-tab :source="source" :tag-id="tagId" :sort-id="sortId" />
      </div>
      <button
        type="button"
        :class="$style.importBtn"
        ignore-tip
        @click="visibleOpenSongListModal = true"
      >
        <Link2 :size="14" :stroke-width="2" aria-hidden="true" />
        <span>{{ $t('songlist__import_input_show_btn') }}</span>
      </button>
      <base-selection :model-value="source" :class="$style.select" :list="sourceList" item-key="id" item-name="name" @update:model-value="handleToggleSource" />
    </div>
    <list-view :source="source" :tag-id="tagId" :sort-id="sortId" :page="page">
      <template #header>
        <discover-bento-hero
          :source="source"
          :tag-id="tagId"
          :page="page"
          :featured-playlists="listInfo.list"
        />
      </template>
      <template #grid-header>
        <div :class="$style.sectionHeader">
          <h2 :class="$style.sectionTitle">{{ $t('discover__playlists_for_you') }}</h2>
          <div v-if="listInfo.total > listInfo.limit" :class="$style.quickPager">
            <button
              type="button"
              :class="$style.pagerBtn"
              :disabled="page <= 1"
              :aria-label="$t('pagination__prev')"
              @click="goQuickPage(page - 1)"
            >
              <ChevronLeft :size="15" :stroke-width="2.1" aria-hidden="true" />
            </button>
            <button
              type="button"
              :class="$style.pagerBtn"
              :disabled="page >= maxPage"
              :aria-label="$t('pagination__next')"
              @click="goQuickPage(page + 1)"
            >
              <ChevronRight :size="15" :stroke-width="2.1" aria-hidden="true" />
            </button>
          </div>
        </div>
      </template>
    </list-view>
    <open-list-modal v-model="visibleOpenSongListModal" :source-list="sourceList" />
  </div>
</template>

<script lang="ts">
import { computed, ref } from '@common/utils/vueTools'
import { ChevronLeft, ChevronRight, Link2 } from '@lucide/vue'
import { getSongListSetting, setSongListSetting } from '@renderer/utils/data'
import DiscoverBentoHero from './components/DiscoverBentoHero.vue'
import TagList from './components/TagList.vue'
import SortTab from './components/SortTab.vue'
import OpenListModal from './components/OpenListModal.vue'
import ListView from './ListView.vue'
import { sources, listInfo } from '@renderer/store/songList/state'
import { sourceNames } from '@renderer/store'
import { useRoute, useRouter } from '@common/utils/vueRouter'

const source = ref<LX.OnlineSource>('wy')
const tagId = ref<string>('')
const sortId = ref<string>('')
const page = ref<number>(1)


interface Query {
  source?: string
  tagId?: string
  sortId?: string
  page?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _tagId = to.query.tagId
  let _sortId = to.query.sortId
  let _page: string | undefined = to.query.page

  if (_source == null) {
    if (listInfo.key) {
      _source = listInfo.source
      _tagId = listInfo.tagId
      _sortId = listInfo.sortId
      _page = listInfo.page.toString()
    } else {
      const setting = await getSongListSetting()
      _source = setting.source
      _tagId = setting.tagId
      _sortId = setting.sortId
      _page = '1'
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, tagId: _tagId, sortId: _sortId, page: _page },
    })
    return
  }
  next()
  source.value = _source as LX.OnlineSource
  tagId.value = _tagId ?? ''
  sortId.value = _sortId ?? ''
  page.value = _page ? parseInt(_page) : 1
  void setSongListSetting({ source: _source, tagId: _tagId, sortId: _sortId })
}


export default {
  components: {
    ChevronLeft,
    ChevronRight,
    Link2,
    DiscoverBentoHero,
    TagList,
    SortTab,
    ListView,
    OpenListModal,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  setup() {
    const visibleOpenSongListModal = ref(false)

    const sourceList = computed(() => {
      return sources.map(s => ({ id: s, name: sourceNames.value[s] }))
    })
    const router = useRouter()
    const route = useRoute()
    const handleToggleSource = (id: LX.OnlineSource) => {
      if (id == source.value) return
      void router.replace({
        path: route.path,
        query: {
          source: id,
          tagId: '',
        },
      })
    }

    const maxPage = computed(() => {
      if (!listInfo.total || !listInfo.limit) return 1
      return Math.max(1, Math.ceil(listInfo.total / listInfo.limit))
    })

    const goQuickPage = (nextPage: number) => {
      const clamped = Math.max(1, Math.min(maxPage.value, nextPage))
      if (clamped === page.value) return
      void router.replace({
        path: route.path,
        query: {
          ...route.query,
          source: source.value,
          tagId: tagId.value,
          sortId: sortId.value ?? '',
          page: clamped,
        },
      })
    }

    return {
      source,
      tagId,
      sortId,
      page,
      listInfo,
      maxPage,
      sourceList,
      handleToggleSource,
      goQuickPage,
      visibleOpenSongListModal,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  position: relative;
}
.header {
  flex: none;
  width: 100%;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  gap: 10px;
  padding: 4px 24px 10px;
  box-sizing: border-box;
}
.left {
  flex: auto;
  min-width: 0;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  gap: 10px;
}

.importBtn {
  flex: none;
  height: 32px;
  padding: 0 13px;
  border: 1px solid var(--ym-line);
  border-radius: @radius-pill;
  background-color: var(--ym-surface);
  color: var(--ym-ink);
  font-size: 12.5px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  cursor: pointer;
  outline: none;
  box-sizing: border-box;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    border-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  svg {
    flex: none;
    opacity: 0.78;
  }

  &:hover {
    background-color: var(--ym-raised);
    border-color: var(--ym-line-strong);
  }
}


.select {
  font-size: 12.5px;
  width: auto;
  min-width: 112px;
  flex: none;

  :global {
    .label-content {
      background-color: var(--ym-surface);
      border-color: var(--ym-line);
      border-radius: @radius-pill;
      height: 32px;
      color: var(--ym-ink);
    }
  }
}

.sectionHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 2px 4px 12px;
}

.sectionTitle {
  margin: 0;
  font-size: 20px;
  font-weight: 800;
  letter-spacing: -0.02em;
  color: var(--ym-ink);
}

.quickPager {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.pagerBtn {
  width: 30px;
  height: 30px;
  border-radius: @radius-pill;
  border: none;
  background-color: var(--ym-glass-surface);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color 140ms ease, opacity 140ms ease;

  &:hover:not(:disabled) {
    background-color: var(--ym-glass-raised);
  }

  &:disabled {
    opacity: 0.34;
    cursor: default;
  }
}

</style>
