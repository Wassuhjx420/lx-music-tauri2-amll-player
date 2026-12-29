<template>
  <transition
    :enter-active-class="$style.blankEnterActive"
    :enter-from-class="$style.blankHidden"
    :leave-active-class="$style.blankLeaveActive"
    :leave-to-class="$style.blankHidden"
  >
    <div v-show="props.visible" :class="$style.noitem">
      <div
        v-if="hasContent"
        v-scroll-edge-fade
        class="scroll"
        :class="$style.scrollCanvas"
      >
        <!-- Recent Search History (YesPlayMusic top priority) -->
        <section
          v-if="appSetting['search.isShowHistorySearch'] && historyList.length"
          :class="$style.section"
        >
          <div :class="$style.sectionHead">
            <h3 :class="$style.sectionTitle">{{ recentTitle }}</h3>
            <button
              type="button"
              :class="$style.clearAction"
              @click="clearHistoryList"
            >
              {{ clearLabel }}
            </button>
          </div>

          <div :class="$style.tagGroup">
            <div
              v-for="(item, index) in historyList"
              :key="`${index}:${item}`"
              :class="$style.historyTag"
              role="button"
              tabindex="0"
              @click="handleSearch(item)"
              @keydown.enter.prevent="handleSearch(item)"
              @contextmenu.prevent="removeHistoryWord(index)"
            >
              <span :class="$style.tagText">{{ item }}</span>
              <button
                type="button"
                :class="$style.tagRemoveBtn"
                :aria-label="$t('history_remove')"
                ignore-tip
                @click.stop="removeHistoryWord(index)"
              >
                <X :size="12" :stroke-width="2.2" aria-hidden="true" />
              </button>
            </div>
          </div>
        </section>

        <!-- Hot Searches (YesPlayMusic two-column ranked chart) -->
        <section
          v-if="appSetting['search.isShowHotSearch'] && hotColumns.length"
          :class="$style.section"
        >
          <div :class="$style.sectionHead">
            <h3 :class="$style.sectionTitle">{{ $t('search__hot_search') }}</h3>
          </div>

          <div :class="$style.hotColumns">
            <div v-for="(col, colIdx) in hotColumns" :key="colIdx" :class="$style.hotColumn">
              <button
                v-for="entry in col"
                :key="`${entry.rank}:${entry.word}`"
                type="button"
                :class="$style.hotRow"
                @click="handleSearch(entry.word)"
              >
                <span :class="[$style.hotRank, { [$style.hotRankTop]: entry.rank <= 3 }]">
                  {{ entry.rank }}
                </span>
                <span :class="$style.hotWord">{{ entry.word }}</span>
              </button>
            </div>
          </div>
        </section>
      </div>

      <div v-else :class="$style.emptyHint">
        <p>{{ $t('search__welcome') }}</p>
      </div>
    </div>
  </transition>
</template>

<script setup>
import { computed, shallowRef, watch } from '@common/utils/vueTools'
import { X } from '@lucide/vue'
import { historyList } from '@renderer/store/search/state'
import { getHistoryList, removeHistoryWord, clearHistoryList } from '@renderer/store/search/action'
import { getList } from '@renderer/store/hotSearch'
import { appSetting } from '@renderer/store/setting'
import { useRouter } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'

const props = defineProps({
  visible: Boolean,
  source: {
    type: String,
    required: true,
  },
})

const t = useI18n()
const router = useRouter()
const hotSearchList = shallowRef([])

const MAX_HOT_ITEMS = 16

const recentTitle = computed(() => {
  const marker = t('song_list')
  if (marker === '歌单') return '最近搜索'
  if (marker === '歌單') return '最近搜尋'
  return 'Recent Searches'
})

const clearLabel = computed(() => {
  const marker = t('song_list')
  if (marker === '歌单') return '清空'
  if (marker === '歌單') return '清空'
  return 'Clear'
})

const hotColumns = computed(() => {
  const items = hotSearchList.value.slice(0, MAX_HOT_ITEMS)
  if (!items.length) return []
  const indexed = items.map((word, idx) => ({ word, rank: idx + 1 }))
  const perCol = Math.ceil(indexed.length / 2)
  const left = indexed.slice(0, perCol)
  const right = indexed.slice(perCol)
  return right.length ? [left, right] : [left]
})

const hasContent = computed(() => (
  (appSetting['search.isShowHistorySearch'] && historyList.length > 0) ||
  (appSetting['search.isShowHotSearch'] && hotColumns.value.length > 0)
))

if (appSetting['search.isShowHotSearch']) {
  watch(() => props.visible, (visible) => {
    if (!visible) return
    const requestSource = props.source
    void getList(requestSource).then(list => {
      if (props.source !== requestSource) return
      hotSearchList.value = Array.isArray(list) ? list : []
    })
  }, {
    immediate: true,
  })

  watch(() => props.source, (source) => {
    if (!props.visible) return
    void getList(source).then(list => {
      if (source != props.source) return
      hotSearchList.value = Array.isArray(list) ? list : []
    })
  })
}

if (appSetting['search.isShowHistorySearch']) {
  void getHistoryList()
}

const handleSearch = (text) => {
  void router.replace({
    path: '/search',
    query: {
      text,
    },
  })
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.noitem {
  position: absolute;
  inset: 0;
  overflow: hidden;
  display: flex;
  flex-flow: column nowrap;
}

.scrollCanvas {
  flex: 1 1 auto;
  min-height: 0;
  height: 100%;
  padding: 20px 40px 130px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 36px;
}

.section {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.sectionHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 28px;
}

.sectionTitle {
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--ym-ink);
}

.clearAction {
  border: none;
  background: transparent;
  padding: 4px 6px;
  border-radius: @radius-xs;
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-muted);
  cursor: pointer;
  outline: none;
  transition: color 140ms ease;

  &:hover {
    color: var(--ym-ink);
  }
}

.tagGroup {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.historyTag {
  position: relative;
  height: 34px;
  padding: 0 14px;
  border-radius: @radius-pill;
  background-color: var(--ym-surface);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 220px;
  cursor: pointer;
  outline: none;
  transition: background-color 140ms ease;

  &:hover,
  &:focus-visible {
    background-color: var(--ym-glass-hover);

    .tagRemoveBtn {
      opacity: 0.72;
    }
  }
}

.tagText {
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
  .mixin-ellipsis-1();
}

.tagRemoveBtn {
  flex: none;
  width: 18px;
  height: 18px;
  margin-right: -4px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transition:
    opacity 120ms ease,
    color 120ms ease,
    background-color 120ms ease;

  &:hover {
    opacity: 1 !important;
    color: var(--ym-ink);
    background-color: var(--ym-glass-raised);
  }
}

.hotColumns {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: 28px;
  align-items: start;
}

.hotColumn {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.hotRow {
  height: 48px;
  margin: 0 -10px;
  padding: 0 12px;
  border: none;
  border-radius: 12px;
  background: transparent;
  display: flex;
  align-items: center;
  gap: 10px;
  text-align: left;
  cursor: pointer;
  outline: none;
  transition: background-color 140ms ease;

  &:hover,
  &:focus-visible {
    background-color: var(--ym-surface);
  }
}

.hotRank {
  flex: none;
  width: 28px;
  text-align: center;
  font-size: 13.5px;
  font-weight: 700;
  color: var(--ym-faint);
  .mixin-tabular-nums();

  &.hotRankTop {
    color: var(--ym-ink);
    font-weight: 800;
  }
}

.hotWord {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 14.5px;
  font-weight: 600;
  line-height: 1.3;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.emptyHint {
  height: 100%;
  padding-bottom: 110px;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  justify-content: center;

  p {
    margin: 0;
    font-size: 15px;
    font-weight: 500;
    color: var(--ym-faint);
    text-align: center;
  }
}

.blankEnterActive {
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out-cubic);
}

.blankLeaveActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-in-cubic);
}

.blankHidden {
  opacity: 0;
}

:global(:root.disableAnimation) .blankEnterActive,
:global(:root.disableAnimation) .blankLeaveActive {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .blankEnterActive,
  .blankLeaveActive {
    transition: none;
  }
}

@media (max-width: 760px) {
  .scrollCanvas {
    padding: 18px 24px 130px;
  }

  .hotColumns {
    grid-template-columns: 1fr;
  }
}
</style>
