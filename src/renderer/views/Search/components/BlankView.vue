<template>
  <transition
    :enter-active-class="$style.blankEnterActive"
    :enter-from-class="$style.blankHidden"
    :leave-active-class="$style.blankLeaveActive"
    :leave-to-class="$style.blankHidden"
  >
    <div v-show="props.visible" :class="$style.noitem">
      <div v-if="appSetting['search.isShowHotSearch'] || (appSetting['search.isShowHistorySearch'] && historyList.length)" class="scroll" :class="$style.noitemListContainer">
        <dl v-if="appSetting['search.isShowHotSearch']" :class="[$style.cardSection, $style.noitemHotSearchList]">
          <dt :class="$style.noitemListTitle">
            <span :class="$style.titleBadge">
              <Flame :size="14" :stroke-width="2" :class="$style.titleIcon" aria-hidden="true" />
              {{ $t('search__hot_search') }}
            </span>
          </dt>
          <div :class="$style.tagGroup">
            <dd v-for="(item, index) in hotSearchList" :key="index" :class="$style.noitemListItem" @click="handleSearch(item)">{{ item }}</dd>
          </div>
        </dl>
        <dl v-if="appSetting['search.isShowHistorySearch'] && historyList.length" :class="$style.cardSection">
          <dt :class="$style.noitemListTitle">
            <span :class="$style.titleBadge">
              <Clock :size="14" :stroke-width="2" :class="$style.titleIcon" aria-hidden="true" />
              {{ $t('history_search') }}
            </span>
            <button type="button" :class="$style.historyClearBtn" :aria-label="$t('history_clear')" @click="clearHistoryList">
              <Trash2 :size="13" :stroke-width="1.9" aria-hidden="true" />
            </button>
          </dt>
          <div :class="$style.tagGroup">
            <dd v-for="(item, index) in historyList" :key="index + item" :class="$style.noitemListItem" :aria-label="$t('history_remove')" @contextmenu="removeHistoryWord(index)" @click="handleSearch(item)">{{ item }}</dd>
          </div>
        </dl>
      </div>
      <div v-else :class="$style.noitem_label">
        <p>{{ $t('search__welcome') }}</p>
      </div>
    </div>
  </transition>
</template>

<script setup>
import { watch, shallowRef } from '@common/utils/vueTools'
import { Clock, Flame, Trash2 } from '@lucide/vue'
import { historyList } from '@renderer/store/search/state'
import { getHistoryList, removeHistoryWord, clearHistoryList } from '@renderer/store/search/action'
import { getList } from '@renderer/store/hotSearch'
import { appSetting } from '@renderer/store/setting'
import { useRouter } from '@common/utils/vueRouter'

const props = defineProps({
  visible: Boolean,
  source: {
    type: String,
    required: true,
  },
})

const hotSearchList = shallowRef([])

if (appSetting['search.isShowHotSearch']) {
  watch(() => props.visible, (visible) => {
    if (!visible) return
    void getList(props.source).then(list => {
      hotSearchList.value = list
    })
  }, {
    immediate: true,
  })

  watch(() => props.source, (source) => {
    if (!props.visible) return
    void getList(source).then(list => {
      if (source != props.source) return
      hotSearchList.value = list
    })
  })
}

if (appSetting['search.isShowHistorySearch']) {
  void getHistoryList()
}

const router = useRouter()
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

.noitemListContainer {
  padding: 12px 28px 24px;
  height: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.cardSection {
  margin: 0;
  padding: 18px 20px;
  border-radius: 20px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  box-shadow: none;
}

.noitemHotSearchList {
  min-height: 92px;
}

.noitemListTitle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--ym-ink);
  padding-bottom: 12px;
  font-size: 15px;
  font-weight: 700;
}

.titleBadge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.titleIcon {
  color: var(--color-primary);
}

.tagGroup {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.noitemListItem {
  display: inline-flex;
  align-items: center;
  background-color: var(--ui-surface-muted);
  padding: 6px 13px;
  border-radius: @radius-pill;
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-press-active(0.95);
  cursor: pointer;
  color: var(--color-font);
  .mixin-ellipsis-1();
  max-width: 180px;
  font-size: 12.5px;
  font-weight: 500;

  &:hover {
    background-color: var(--color-primary-alpha-900);
    color: var(--color-primary);
  }
}

.historyClearBtn {
  width: 26px;
  height: 26px;
  padding: 0;
  border: none;
  border-radius: @radius-pill;
  background: transparent;
  color: var(--color-font-label);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition: color @transition-fast, background-color @transition-fast;

  &:hover {
    color: var(--color-primary);
    background-color: var(--ui-hover-surface);
  }
}

.noitem_label {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;

  p {
    margin: 0;
    font-size: 16px;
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
</style>
