<template>
  <ul ref="dom_lists_list" v-scroll-edge-fade class="scroll" :class="$style.listsContent">
    <li
      v-show="boardPillVisible"
      :class="[$style.boardSlidingPill, { [$style.boardPillAnimate]: boardPillAnimate }]"
      :style="boardPillStyle"
      aria-hidden="true"
    />
    <li
      v-for="(item, index) in list"
      :key="item.id"
      :data-indicator-key="item.id"
      :class="[$style.listsItem, { [$style.active]: item.id == boardId }, { [$style.clicked]: rightClickItemIndex == index }]"
      :aria-label="item.name" @click="handleToggleList(item.id)" @contextmenu="handleRigthClick($event, index)"
    >
      <span :class="$style.listsLabel">{{ item.name }}</span>
    </li>
  </ul>
  <base-menu
    v-model="isShowMenu"
    :menus="menus"
    :xy="menuLocation"
    item-name="name"
    @menu-click="handleMenuClick"
  />
</template>

<script setup>
import { watch, shallowReactive, ref } from '@common/utils/vueTools'
import { getBoardsList, setBoard } from '@renderer/store/leaderboard/action'
import { boards } from '@renderer/store/leaderboard/state'
import useMenu from './useMenu'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'

const props = defineProps({
  source: {
    type: String,
    required: true,
  },
  boardId: {
    type: [String, undefined],
    default: undefined,
  },
})

const emit = defineEmits(['show-menu'])

const router = useRouter()
const route = useRoute()

const dom_lists_list = ref(null)
const list = shallowReactive([])
const rightClickItemIndex = ref(-1)

const {
  pillVisible: boardPillVisible,
  pillAnimate: boardPillAnimate,
  pillStyle: boardPillStyle,
} = useSlidingIndicator(dom_lists_list, () => props.boardId, {
  mode: '2d',
  watchSource: () => list.map(i => i.id).join(','),
})

const handleToggleList = (id) => {
  void router.replace({
    path: route.path,
    query: {
      source: props.source,
      boardId: id,
    },
  })
}

const {
  menus,
  menuLocation,
  isShowMenu,
  showMenu,
  menuClick,
} = useMenu({ emit, list })

const handleRigthClick = (event, index) => {
  rightClickItemIndex.value = index
  showMenu(event, index)
}
const handleMenuClick = (action) => {
  if (rightClickItemIndex.value < 0) return
  let index = rightClickItemIndex.value
  rightClickItemIndex.value = -1
  menuClick(action, index, props.source)
}

watch(() => props.source, async(source) => {
  let boardList = boards[source]
  if (boardList == null) setBoard(boardList = await getBoardsList(source), source)
  list.splice(0, list.length, ...boardList.list)
  if (!props.boardId && boardList.list.length) handleToggleList(boardList.list[0].id)
}, {
  immediate: true,
})

defineExpose({ hideMenu: handleMenuClick })

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.listsContent {
  position: relative;
  flex: auto;
  min-width: 0;
  overflow-y: auto;
  padding: 8px 0;
}

.boardSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-sm;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  z-index: 0;
  transition: none;
  .mixin-motion-crisp();

  &.boardPillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.listsItem {
  position: relative;
  z-index: 1;
  transition: color @transition-fast, background-color @transition-fast;
  background-color: transparent;
  color: var(--ym-muted);
  margin: 2px 8px;
  border-radius: @radius-sm;
  font-weight: 600;

  &:hover:not(.active) {
    background-color: var(--ym-glass-surface);
    color: var(--ym-ink);
    cursor: pointer;
  }

  &.active {
    color: var(--ym-ink);
    background-color: transparent;
  }

  &.selected {
    background-color: var(--ym-glass-raised);
    color: var(--ym-ink);
  }

  &.clicked {
    background-color: var(--ym-glass-surface);
    color: var(--ym-ink);
  }

  &.editing {
    padding: 0 10px;
    background-color: var(--ym-glass-surface);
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
  height: 100%;
  padding: 0 12px;
  font-size: 13px;
  line-height: 34px;
  user-select: none;
  .mixin-ellipsis-1();
}
</style>
