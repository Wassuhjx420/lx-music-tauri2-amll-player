<template>
  <div ref="dom_lists" :class="$style.lists">
    <div :class="$style.listHeader">
      <h2 :class="$style.listsTitle">{{ $t('my_list') }}</h2>
      <div :class="$style.headerBtns">
        <button type="button" :class="$style.listsAdd" :aria-label="$t('lists__new_list_btn')" @click="isShowNewList = true">
          <Plus :size="15" :stroke-width="2" aria-hidden="true" />
        </button>
        <button type="button" :class="$style.listsAdd" :aria-label="$t('list_update_modal__title')" @click="isShowListUpdateModal = true">
          <RefreshCw :size="14" :stroke-width="2" aria-hidden="true" />
        </button>
      </div>
    </div>
    <div :class="$style.listsViewport">
      <div :class="$style.listsPillScrollLayer" :style="scrollOffsetStyle" aria-hidden="true">
        <div
          v-show="listPillVisible && !isModDown"
          :class="[$style.listsSlidingPill, { [$style.listsPillAnimate]: listPillAnimate }]"
          :style="listPillStyle"
        />
      </div>
      <ul ref="dom_lists_list" class="scroll" :class="[$style.listsContent, { [$style.sortable]: isModDown }]" @scroll.passive="handleListScroll">
        <li
          :data-indicator-key="defaultList.id"
          class="default-list" :class="[$style.listsItem, {[$style.active]: defaultList.id == listId}, {[$style.clicked]: rightClickItemIndex == -2}, {[$style.fetching]: fetchingListStatus[defaultList.id]}]"
          :aria-label="$t(defaultList.name)" :aria-selected="defaultList.id == listId"
          @contextmenu="handleListsItemRigthClick($event, -2)" @click="handleListToggle(defaultList.id)"
        >
          <!-- <div v-if="defaultList.id == listId" :class="$style.activeIcon">
            <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="40%" viewBox="0 0 451.846 451.847" space="preserve">
              <use xlink:href="#icon-right" />
            </svg>
          </div> -->
          <span :class="$style.listsLabel">{{ $t(defaultList.name) }}</span>
        </li>
        <li
          :data-indicator-key="loveList.id"
          class="default-list" :class="[$style.listsItem, {[$style.active]: loveList.id == listId}, {[$style.clicked]: rightClickItemIndex == -1}, {[$style.fetching]: fetchingListStatus[loveList.id]}]"
          :aria-label="$t(loveList.name)" :aria-selected="loveList.id == listId"
          @contextmenu="handleListsItemRigthClick($event, -1)" @click="handleListToggle(loveList.id)"
        >
          <span :class="$style.listsLabel">{{ $t(loveList.name) }}</span>
        </li>
        <li
          v-for="(item, index) in userLists"
          :key="item.id" class="user-list"
          :data-indicator-key="item.id"
          :class="[$style.listsItem, {[$style.active]: item.id == listId}, {[$style.clicked]: rightClickItemIndex == index}, {[$style.fetching]: fetchingListStatus[item.id]}]"
          :data-index="index" :aria-label="item.name" :aria-selected="item.id == listId" @contextmenu="handleListsItemRigthClick($event, index)"
        >
          <span :class="$style.listsLabel" @click="handleListToggle(item.id, index + 2)">{{ item.name }}</span>
          <base-input
            :class="$style.listsInput" type="text" :value="item.name"
            :placeholder="item.name" @keyup.enter="handleSaveListName(index, $event)" @blur="handleSaveListName(index, $event)"
          />
        </li>
        <transition enter-active-class="animated-fast slideInLeft" leave-active-class="animated-fast fadeOut" @after-leave="isNewListLeave = false" @after-enter="$refs.dom_listsNewInput.focus()">
          <li v-if="isShowNewList" :class="[$style.listsItem, $style.listsNew, {[$style.newLeave]: isNewListLeave}]">
            <base-input
              ref="dom_listsNewInput" :class="$style.listsInput" type="text" :placeholder="$t('lists__new_list_input')"
              @keyup.enter="handleCreateList" @blur="handleCreateList"
            />
          </li>
        </transition>
      </ul>
    </div>
    <base-menu v-model="isShowMenu" :menus="menus" :xy="menuLocation" item-name="name" @menu-click="handleMenuClick" />
    <DuplicateMusicModal v-model:visible="isShowDuplicateMusicModal" :list-info="duplicateListInfo" />
    <ListSortModal v-model:visible="isShowListSortModal" :list-info="sortListInfo" />
    <ListUpdateModal v-model:visible="isShowListUpdateModal" />
  </div>
</template>

<script>
import { openUrl } from '@common/utils/electron'
import { Plus, RefreshCw } from '@lucide/vue'

import musicSdk from '@renderer/utils/musicSdk'
import DuplicateMusicModal from './components/DuplicateMusicModal.vue'
import ListSortModal from './components/ListSortModal.vue'
import ListUpdateModal from './components/ListUpdateModal.vue'

import { defaultList, loveList, userLists, fetchingListStatus } from '@renderer/store/list/state'
import { removeUserList } from '@renderer/store/list/action'

import { computed, nextTick, onMounted, ref, watch } from '@common/utils/vueTools'
import { useRouter } from '@common/utils/vueRouter'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import { LIST_IDS } from '@common/constants'

import { dialog } from '@renderer/plugins/Dialog'

import { saveListPrevSelectId } from '@renderer/utils/data'

import { useI18n } from '@renderer/plugins/i18n'


import useShare from './useShare'
import useMenu from './useMenu'
import useListUpdate from './useListUpdate'
import useSort from './useSort'
import useDarg from './useDarg'
import useEditList from './useEditList'
import useListScroll from './useListScroll'
import useDuplicate from './useDuplicate'

export default {
  name: 'MyLists',
  components: {
    DuplicateMusicModal,
    ListSortModal,
    ListUpdateModal,
    Plus,
    RefreshCw,
  },
  props: {
    listId: {
      type: String,
      required: true,
    },
  },
  emits: ['show-menu'],
  setup(props, { emit }) {
    const router = useRouter()
    const t = useI18n()

    const dom_lists_list = ref(null)
    const rightClickItemIndex = ref(-10)
    const listScrollTop = ref(0)

    const { handleImportList, handleExportList } = useShare()
    const { isShowListUpdateModal, handleUpdateSourceList } = useListUpdate()
    const { isShowListSortModal, sortListInfo, handleSortList } = useSort()
    const { isShowDuplicateMusicModal, duplicateListInfo, handleDuplicateList } = useDuplicate()
    const { handleRename, handleSaveListName, isShowNewList, isNewListLeave, handleCreateList } = useEditList({ dom_lists_list })
    useListScroll({ dom_lists_list })

    const syncListScrollTop = () => {
      listScrollTop.value = dom_lists_list.value?.scrollTop ?? 0
    }

    const handleListScroll = (event) => {
      listScrollTop.value = event.target?.scrollTop ?? 0
    }

    const scrollOffsetStyle = computed(() => ({
      transform: `translate3d(0, ${-listScrollTop.value}px, 0)`,
    }))

    onMounted(() => {
      nextTick(syncListScrollTop).catch(() => {})
    })

    const handleOpenSourceDetailPage = async(listInfo) => {
      const { source, sourceListId } = listInfo
      if (!sourceListId) return
      let url
      if (/board__/.test(sourceListId)) {
        const id = sourceListId.replace(/board__/, '')
        url = musicSdk[source].leaderboard.getDetailPageUrl(id)
      } else if (musicSdk[source]?.songList?.getDetailPageUrl) {
        url = await musicSdk[source].songList.getDetailPageUrl(sourceListId)
      }
      if (!url) return
      void openUrl(url)
    }

    const handleRemove = (listInfo) => {
      void dialog.confirm({
        message: t('lists__remove_tip', { name: listInfo.name }),
        confirmButtonText: t('lists__remove_tip_button'),
      }).then(isRemove => {
        if (!isRemove) return
        void removeUserList([listInfo.id])
        if (props.listId == listInfo.id) {
          handleListToggle(LIST_IDS.DEFAULT)
        }
      })
    }

    const {
      menus,
      menuLocation,
      isShowMenu,
      showMenu,
      menuClick,
    } = useMenu({
      emit,

      handleImportList,
      handleExportList,
      handleUpdateSourceList,
      handleOpenSourceDetailPage,
      handleSortList,
      handleDuplicateList,
      handleRename,
      handleRemove,
    })

    const handleListsItemRigthClick = (event, index) => {
      rightClickItemIndex.value = index
      showMenu(event, index)
    }

    const handleListToggle = (id) => {
      if (id == props.listId) return
      router.replace({
        path: '/list',
        query: { id },
      }).catch(_ => _)
    }

    const handleMenuClick = (action) => {
      if (rightClickItemIndex.value < -2) return
      let index = rightClickItemIndex.value
      rightClickItemIndex.value = -10
      menuClick(action, index)
    }

    const { isModDown } = useDarg({ dom_lists_list, handleMenuClick, handleSaveListName })

    const {
      pillVisible: listPillVisible,
      pillAnimate: listPillAnimate,
      pillStyle: listPillStyle,
    } = useSlidingIndicator(dom_lists_list, () => props.listId, {
      mode: '2d',
      watchSource: () => [userLists.length, isShowNewList.value, isModDown.value, userLists.map(i => `${i.id}:${i.name}`).join('|')],
    })


    watch(() => props.listId, (listId) => {
      saveListPrevSelectId(listId)
    })

    watch(() => userLists, (lists) => {
      if (lists.some(l => l.id == props.listId)) return
      void router.replace({
        path: '/list',
        query: {
          id: defaultList.id,
        },
      })
    })

    return {
      rightClickItemIndex,
      defaultList,
      loveList,
      userLists,
      fetchingListStatus,
      dom_lists_list,
      listPillVisible,
      listPillAnimate,
      listPillStyle,
      scrollOffsetStyle,
      handleListScroll,
      isShowListUpdateModal,
      isShowListSortModal,
      sortListInfo,
      isShowDuplicateMusicModal,
      duplicateListInfo,
      handleSaveListName,
      isShowNewList,
      isNewListLeave,
      handleCreateList,
      handleListsItemRigthClick,
      isShowMenu,
      handleMenuClick,
      menus,
      menuLocation,
      handleListToggle,
      isModDown,
      hideMenu: handleMenuClick,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

@lists-item-height: 36px;
.lists {
  flex: none;
  width: 200px;
  min-width: 174px;
  display: flex;
  flex-flow: column nowrap;
  margin: 4px 0 8px 18px;
  border-radius: 20px;
  border: 1px solid var(--ym-line);
  background-color: var(--ym-surface);
  overflow: hidden;
}
.listHeader {
  position: relative;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  height: 44px;
  padding: 0 10px 0 14px;
  border-bottom: 1px solid var(--ym-line);
}
.listsTitle {
  flex: auto;
  font-size: 13px;
  font-weight: 600;
  color: var(--color-font);
  line-height: 1.3;
  .mixin-ellipsis-1();
}
.headerBtns {
  flex: none;
  display: flex;
  align-items: center;
  gap: 2px;
}
.listsAdd {
  width: 28px;
  height: 28px;
  background: none;
  border: none;
  outline: none;
  border-radius: @radius-sm;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  opacity: .68;
  transition: opacity @transition-fast, background-color @transition-fast, color @transition-fast;
  color: var(--color-font-label);
  &:hover {
    opacity: 1;
    color: var(--color-primary);
    background-color: var(--ui-hover-surface);
  }
}
.listsViewport {
  position: relative;
  flex: auto;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.listsPillScrollLayer {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 0;
  pointer-events: none;
  will-change: transform;
}

.listsSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-sm;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  transition: none;
  .mixin-motion-crisp();

  &.listsPillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.listsContent {
  position: relative;
  z-index: 1;
  flex: auto;
  min-width: 0;
  padding: 6px 0;
  overflow-y: scroll !important;
  // border-right: 1px solid rgba(0, 0, 0, 0.12);

  &.sortable {
    * {
      -webkit-user-drag: element;
    }

    .listsItem {
      &:hover, &.active, &.selected, &.clicked {
        background-color: transparent !important;
      }

      &.dragingItem {
        background-color: var(--color-primary-background-hover) !important;
      }
    }
  }
}

.listsItem {
  position: relative;
  transition: color @transition-fast, background-color @transition-fast, opacity @transition-fast,
    transform var(--motion-dur-micro) var(--motion-ease-press);
  background-color: transparent;
  margin: 2px 8px;
  border-radius: @radius-sm;
  font-weight: 500;

  &:not(.active) {
    &:hover {
      background-color: var(--ym-glass-surface);
      cursor: pointer;
    }
  }

  &.active {
    color: var(--ym-ink);
    background-color: transparent;
  }
  &.selected {
    background-color: var(--color-primary-font-active);
  }
  &.clicked {
    background-color: var(--color-primary-background-hover);
  }
  &.fetching {
    opacity: .5;
  }
  &.editing {
    padding: 0 10px;
    background-color: var(--color-primary-background-hover);
    .listsLabel {
      display: none;
    }
    .listsInput {
      display: block;
    }
  }
}
.activeIcon {
  height: .9em;
  width: .9em;
  margin-left: -0.45em;
  vertical-align: -0.05em;
}
.listsLabel {
  display: block;
  height: @lists-item-height;
  padding: 0 10px;
  font-size: 13px;
  line-height: @lists-item-height;
  .mixin-ellipsis-1();
}
.listsInput {
  width: 100%;
  height: @lists-item-height;
  // border: none;
  padding: 0;
  // padding-bottom: 1px;
  line-height: @lists-item-height;
  background: none !important;
  border-radius: 0;
  // outline: none;
  font-size: 13px;
  display: none;
  // font-family: inherit;
}

.listsNew {
  padding: 0 10px;
  background-color: var(--color-primary-background-hover) !important;
  .listsInput {
    display: block;
  }
}
.newLeave {
  margin-top: -@lists-item-height;
  z-index: -1;
}


</style>
