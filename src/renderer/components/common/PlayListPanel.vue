<template>
  <transition
    :enter-from-class="$style.transitionFrom"
    :enter-active-class="$style.transitionActive"
    :enter-to-class="$style.transitionTo"
    :leave-from-class="$style.transitionTo"
    :leave-active-class="$style.transitionLeaveActive"
    :leave-to-class="$style.transitionFrom"
    @after-leave="handleAfterLeave"
  >
    <div
      v-if="isShowPlayList"
      ref="panelRef"
      :class="[
        $style.panel,
        {
          [$style.inPlayDetail]: isShowPlayerDetail,
          [$style.panelDragging]: isDragging,
        },
      ]"
      :style="panelStyle"
      tabindex="-1"
      @click.stop
      @keydown.enter.prevent.stop
    >
      <div :class="$style.header">
        <span :class="$style.countText">{{ headerCountText }}</span>
        <button
          type="button"
          :class="$style.trashBtn"
          :disabled="isClearDisabled"
          :aria-label="$t('player__clear_list')"
          :title="$t('player__clear_list')"
          @click="handleClearAll($event)"
          @keydown.enter.prevent.stop
        >
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 6h18m-2 0v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2m-6 5v6m4-6v6" />
          </svg>
        </button>
      </div>

      <div ref="listRef" :class="$style.listContent" @scroll.passive="handleScroll">
        <div v-if="!list.length" :class="$style.emptyText">
          {{ $t('no_item') }}
        </div>
        <div
          v-else
          :style="{ height: totalHeight + 'px', position: 'relative', width: '100%' }"
        >
          <div
            v-for="item in visibleList"
            :key="item._panelKey"
            :class="[
              $style.songItem,
              {
                [$style.activeSong]: isCurrent(item),
                'active-playlist-item': isCurrent(item),
                [$style.draggingCard]: isDraggingItem(item),
                [$style.droppingCard]: isDroppingItem(item),
              },
            ]"
            :style="getItemStyle(item)"
            @pointerdown="handleItemPointerDown(item, $event)"
            @dblclick="handlePlay(item.rawIndex)"
            @keydown.enter.prevent.stop
          >
            <div :class="$style.songInfo">
              <span :class="$style.songName" :title="item.name">{{ item.name }}</span>
              <span :class="$style.songSinger" :title="item.singer">{{ item.singer }}</span>
            </div>
            <button
              type="button"
              :class="$style.removeBtn"
              :aria-label="$t('list__remove')"
              @click.stop="handleRemove(item, $event)"
              @dblclick.stop
              @pointerdown.stop
              @keydown.enter.prevent.stop
            >
              <span :class="$style.removeDash" />
            </button>
          </div>
        </div>
      </div>
    </div>
  </transition>
</template>

<script setup>
import { ref, shallowRef, computed, watch, nextTick, onMounted, onBeforeUnmount } from '@common/utils/vueTools'
import {
  isShowPlayList,
  isShowPlayerDetail,
  playInfo,
  playMusicInfo,
  playerList,
  playerListRevision,
} from '@renderer/store/player/state'
import {
  setShowPlayList,
  updatePlayerListPosition,
  removePlayerListMusic,
  clearPlayerList,
  updatePlayIndex,
  setPlayMusicInfo,
} from '@renderer/store/player/action'
import { getPlayerList, playFromPlayerList, stop } from '@renderer/core/player'
import { appSetting } from '@renderer/store/setting'

const ITEM_HEIGHT = 54
const BUFFER_SIZE = 10

const panelRef = ref(null)
const listRef = ref(null)
const list = shallowRef([])
const scrollTop = ref(0)
const containerHeight = ref(400)

// Drag and drop state
const isDragging = ref(false)
const isDropping = ref(false)
const dragFromIndex = ref(-1)
const dragTargetIndex = ref(-1)
const dragOffsetY = ref(0)
const dropTargetOffsetY = ref(0)

let isPointerDown = false
let pointerDownInfo = null
let justFinishedDrag = false
let lastClientY = 0
let autoScrollRaf = null
let dropTimeoutId = null
let keySeed = 0
const rowKeyMap = new WeakMap()

const getRowKey = (rawItem, fallbackIdx = 0) => {
  if (!rawItem || typeof rawItem !== 'object') return `pk_${fallbackIdx}`
  let key = rowKeyMap.get(rawItem)
  if (!key) {
    key = `pk_${rawItem.id || 'track'}_${++keySeed}`
    rowKeyMap.set(rawItem, key)
  }
  return key
}

// Font settings reactivity
const currentFont = computed(() => appSetting['common.font'] || 'inherit')
const currentFontWeight = computed(() => {
  const w = Number(appSetting['common.fontWeight'])
  return isNaN(w) || w <= 0 ? 400 : w
})

const panelStyle = computed(() => {
  const weight = currentFontWeight.value
  const boldWeight = Math.min(900, Math.max(weight + 200, 600))
  const subWeight = Math.max(100, Math.min(weight, 400))
  return {
    fontFamily: currentFont.value,
    fontWeight: weight,
    '--playlist-font-family': currentFont.value,
    '--playlist-font-weight': weight,
    '--playlist-font-weight-title': boldWeight,
    '--playlist-font-weight-bold': boldWeight,
    '--playlist-font-weight-sub': subWeight,
  }
})

const totalHeight = computed(() => list.value.length * ITEM_HEIGHT)

const startIndex = computed(() => {
  return Math.max(0, Math.floor(scrollTop.value / ITEM_HEIGHT) - BUFFER_SIZE)
})

const endIndex = computed(() => {
  const visibleCount = Math.ceil(containerHeight.value / ITEM_HEIGHT)
  return Math.min(list.value.length, Math.floor(scrollTop.value / ITEM_HEIGHT) + visibleCount + BUFFER_SIZE)
})

const visibleList = computed(() => {
  const start = startIndex.value
  const end = endIndex.value
  const rawList = list.value
  const items = []
  const dragIdx = dragFromIndex.value

  for (let i = start; i < end; i++) {
    const item = rawList[i]
    if (!item) continue
    items.push({
      ...item,
      _panelKey: getRowKey(item, i),
      rawIndex: i,
      top: i * ITEM_HEIGHT,
    })
  }

  // Ensure the dragged/dropped item is never unmounted during drag or drop
  if ((isDragging.value || isDropping.value) && dragIdx >= 0 && (dragIdx < start || dragIdx >= end)) {
    const draggedRawItem = rawList[dragIdx]
    if (draggedRawItem) {
      items.push({
        ...draggedRawItem,
        _panelKey: getRowKey(draggedRawItem, dragIdx),
        rawIndex: dragIdx,
        top: dragIdx * ITEM_HEIGHT,
      })
    }
  }

  return items
})

const currentIndex = computed(() => {
  if (!playMusicInfo.musicInfo || !list.value.length) return -1
  const idx = list.value.findIndex(m => m.id === playMusicInfo.musicInfo?.id)
  if (idx > -1) return idx
  if (playInfo.playerListId && playInfo.playerPlayIndex >= 0 && playInfo.playerPlayIndex < list.value.length) {
    return playInfo.playerPlayIndex
  }
  return -1
})

const headerCountText = computed(() => {
  const total = list.value.length
  const current = currentIndex.value >= 0 ? currentIndex.value + 1 : 0
  return `${current}/${total}`
})

const isCurrent = (item) => {
  if (!playMusicInfo.musicInfo) return false
  if (item.id && playMusicInfo.musicInfo.id) {
    return item.id === playMusicInfo.musicInfo.id
  }
  return item.rawIndex === currentIndex.value
}

const isDraggingItem = (item) => {
  return isDragging.value && dragFromIndex.value === item.rawIndex
}

const isDroppingItem = (item) => {
  return isDropping.value && dragFromIndex.value === item.rawIndex
}

const getItemOffset = (index) => {
  if (!isDragging.value && !isDropping.value) return 0
  const from = dragFromIndex.value
  const to = dragTargetIndex.value
  if (from < 0 || to < 0 || from === to) return 0

  if (from < to) {
    if (index > from && index <= to) return -ITEM_HEIGHT
  } else {
    if (index >= to && index < from) return ITEM_HEIGHT
  }
  return 0
}

const getItemStyle = (item) => {
  const isDragged = isDraggingItem(item)
  const isDrop = isDroppingItem(item)

  if (isDragged) {
    return {
      position: 'absolute',
      top: `${item.top}px`,
      left: 0,
      right: 0,
      transform: `translate3d(0, ${dragOffsetY.value}px, 0) scale(1.025)`,
      zIndex: 50,
      transition: 'none',
    }
  }

  if (isDrop) {
    return {
      position: 'absolute',
      top: `${item.top}px`,
      left: 0,
      right: 0,
      transform: `translate3d(0, ${dropTargetOffsetY.value}px, 0) scale(1)`,
      zIndex: 50,
      // Apple Design critically damped spring drop settle (0 overshoot, 0 bounce)
      transition: 'transform 0.18s cubic-bezier(0.25, 1, 0.5, 1), box-shadow 0.18s ease, background-color 0.18s ease',
    }
  }

  const offset = getItemOffset(item.rawIndex)
  return {
    position: 'absolute',
    top: `${item.top}px`,
    left: 0,
    right: 0,
    transform: offset ? `translate3d(0, ${offset}px, 0)` : 'translate3d(0, 0, 0)',
    zIndex: 1,
    // Apple Design spring curve (0 overshoot) when moving, instant 0-glitch sync on drop commit
    transition: (isDragging.value || isDropping.value)
      ? 'transform 0.18s cubic-bezier(0.25, 1, 0.5, 1)'
      : 'none',
  }
}

// Drag & Auto-Scroll Logic
const startAutoScroll = () => {
  if (autoScrollRaf) return
  const scrollStep = () => {
    if (!isDragging.value || !listRef.value) {
      autoScrollRaf = null
      return
    }
    const container = listRef.value
    const rect = container.getBoundingClientRect()
    const edgeThreshold = 44
    const topDist = lastClientY - rect.top
    const bottomDist = rect.bottom - lastClientY

    let speed = 0
    if (topDist < edgeThreshold && topDist >= -15) {
      const factor = Math.max(0, (edgeThreshold - topDist) / edgeThreshold)
      speed = -Math.ceil(factor * 12)
    } else if (bottomDist < edgeThreshold && bottomDist >= -15) {
      const factor = Math.max(0, (edgeThreshold - bottomDist) / edgeThreshold)
      speed = Math.ceil(factor * 12)
    }

    if (speed !== 0) {
      const prev = container.scrollTop
      container.scrollTop += speed
      if (container.scrollTop !== prev && pointerDownInfo && isDragging.value) {
        updateDragWithClientY(lastClientY)
      }
    }
    autoScrollRaf = requestAnimationFrame(scrollStep)
  }
  autoScrollRaf = requestAnimationFrame(scrollStep)
}

const stopAutoScroll = () => {
  if (autoScrollRaf) {
    cancelAnimationFrame(autoScrollRaf)
    autoScrollRaf = null
  }
}

const updateDragWithClientY = (clientY) => {
  if (!pointerDownInfo || !listRef.value || !isDragging.value) return
  lastClientY = clientY
  const currentScroll = listRef.value.scrollTop
  const scrollDelta = currentScroll - pointerDownInfo.startScrollTop
  const pointerDeltaY = clientY - pointerDownInfo.startClientY
  const totalDeltaY = pointerDeltaY + scrollDelta

  dragOffsetY.value = totalDeltaY

  const from = pointerDownInfo.itemRawIndex
  const currentTarget = dragTargetIndex.value >= 0 ? dragTargetIndex.value : from
  const rawTarget = from + totalDeltaY / ITEM_HEIGHT
  let newTarget = currentTarget

  // Apply hysteresis buffer around slot boundaries to prevent jitter
  if (rawTarget > currentTarget + 0.55) {
    newTarget = Math.round(rawTarget)
  } else if (rawTarget < currentTarget - 0.55) {
    newTarget = Math.round(rawTarget)
  }

  const clampedTarget = Math.max(0, Math.min(list.value.length - 1, newTarget))
  if (clampedTarget !== dragTargetIndex.value) {
    dragTargetIndex.value = clampedTarget
  }
}

const persistReorder = (from, to) => {
  updatePlayerListPosition(from, to)
  updatePlayIndex()
}

const finishActiveDropImmediately = () => {
  if (dropTimeoutId) {
    clearTimeout(dropTimeoutId)
    dropTimeoutId = null
  }
  if (isDropping.value && dragFromIndex.value >= 0 && dragTargetIndex.value >= 0) {
    const from = dragFromIndex.value
    const to = dragTargetIndex.value
    if (to !== from && from >= 0 && to >= 0) {
      const [moved] = list.value.splice(from, 1)
      list.value.splice(to, 0, moved)
      persistReorder(from, to)
    }
  }
  isDropping.value = false
  isDragging.value = false
  dragFromIndex.value = -1
  dragTargetIndex.value = -1
  dragOffsetY.value = 0
  dropTargetOffsetY.value = 0
  pointerDownInfo = null
}

const handleItemPointerDown = (item, event) => {
  if (event.button !== 0) return
  if (isDropping.value) {
    finishActiveDropImmediately()
  }
  stopAutoScroll()

  // Dynamically resolve real index in list in case of recent reordering
  let currentIdx = item.rawIndex
  if (item._panelKey) {
    const foundIdx = list.value.findIndex((m, idx) => getRowKey(m, idx) === item._panelKey)
    if (foundIdx >= 0) currentIdx = foundIdx
  } else if (item.id) {
    const foundIdx = list.value.findIndex(m => m.id === item.id)
    if (foundIdx >= 0) currentIdx = foundIdx
  }

  pointerDownInfo = {
    pointerId: event.pointerId,
    startClientY: event.clientY,
    startScrollTop: listRef.value?.scrollTop || 0,
    itemRawIndex: currentIdx,
    itemId: item.id,
    itemKey: item._panelKey || item.id,
  }
  isPointerDown = true
  lastClientY = event.clientY
}

const handleWindowPointerMove = (event) => {
  if (!isPointerDown || !pointerDownInfo) return
  lastClientY = event.clientY

  if (!isDragging.value && !isDropping.value) {
    const distY = event.clientY - pointerDownInfo.startClientY
    if (Math.abs(distY) >= 4) {
      isDragging.value = true
      dragFromIndex.value = pointerDownInfo.itemRawIndex
      dragTargetIndex.value = pointerDownInfo.itemRawIndex
      startAutoScroll()
    }
  }

  if (isDragging.value) {
    updateDragWithClientY(event.clientY)
  }
}

const handleWindowPointerUp = () => {
  if (!isPointerDown) return
  isPointerDown = false
  stopAutoScroll()

  if (!isDragging.value) {
    pointerDownInfo = null
    return
  }

  const wasDragging = isDragging.value
  isDragging.value = false

  if (wasDragging) {
    justFinishedDrag = true
    setTimeout(() => {
      justFinishedDrag = false
    }, 150)

    const from = dragFromIndex.value
    const to = dragTargetIndex.value

    if (from === to || from < 0 || to < 0) {
      // Returned to same slot
      isDropping.value = true
      dropTargetOffsetY.value = 0
      dropTimeoutId = setTimeout(() => {
        dropTimeoutId = null
        isDropping.value = false
        dragFromIndex.value = -1
        dragTargetIndex.value = -1
        dragOffsetY.value = 0
        dropTargetOffsetY.value = 0
        pointerDownInfo = null
      }, 180)
    } else {
      // Dropping into different slot
      dropTargetOffsetY.value = (to - from) * ITEM_HEIGHT
      isDropping.value = true

      dropTimeoutId = setTimeout(() => {
        dropTimeoutId = null
        const sourceFrom = dragFromIndex.value
        const targetTo = dragTargetIndex.value

        isDropping.value = false
        dragFromIndex.value = -1
        dragTargetIndex.value = -1
        dragOffsetY.value = 0
        dropTargetOffsetY.value = 0
        pointerDownInfo = null

        if (sourceFrom >= 0 && targetTo >= 0 && sourceFrom !== targetTo) {
          const nextList = [...list.value]
          const [moved] = nextList.splice(sourceFrom, 1)
          nextList.splice(targetTo, 0, moved)
          list.value = nextList
          persistReorder(sourceFrom, targetTo)
        }
      }, 180)
    }
  } else {
    pointerDownInfo = null
  }
}

const handleScroll = (e) => {
  scrollTop.value = e.target.scrollTop
}

const calculateTargetScrollTop = () => {
  if (currentIndex.value < 0 || !list.value.length) return 0
  const ch = containerHeight.value || 400
  return Math.max(0, Math.floor(currentIndex.value * ITEM_HEIGHT - ch / 2 + ITEM_HEIGHT / 2))
}

const scrollToActive = () => {
  if (currentIndex.value < 0 || !list.value.length) return
  const target = calculateTargetScrollTop()
  scrollTop.value = target
  if (listRef.value) {
    listRef.value.scrollTop = target
  }
}

const loadList = (shouldScroll = false) => {
  const current = getPlayerList()
  list.value = current.slice()
  if (shouldScroll && isShowPlayList.value) void nextTick(scrollToActive)
}

const handlePlay = (index) => {
  if (justFinishedDrag || isDragging.value || isDropping.value) return
  playFromPlayerList(index)
}

const isClearDisabled = computed(() => {
  if (!list.value.length || isDragging.value || isDropping.value) return true
  const curId = playMusicInfo.musicInfo?.id
  if (curId && list.value.length === 1 && list.value[0].id === curId) {
    return true
  }
  return false
})

const handleRemove = (item, event) => {
  event?.stopPropagation()
  event?.currentTarget?.blur?.()
  if (isDragging.value || isDropping.value) return
  if (!item?.id) return
  const isCurrentPlaying = item.id === playMusicInfo.musicInfo?.id
  const targetIndex = item.rawIndex
  removePlayerListMusic(item.id)
  updatePlayIndex()
  loadList(false)
  if (isCurrentPlaying) {
    if (playerList.length) {
      const nextPlayIndex = Math.min(targetIndex, playerList.length - 1)
      playFromPlayerList(nextPlayIndex)
    } else {
      stop()
      setPlayMusicInfo(null, null)
    }
  }
}

const handleClearAll = (event) => {
  event?.currentTarget?.blur?.()
  if (isDragging.value || isDropping.value) return
  clearPlayerList(true)
  updatePlayIndex()
  loadList(false)
  scrollTop.value = 0
  if (listRef.value) listRef.value.scrollTop = 0
}

const handleAfterLeave = () => {
  if (!isShowPlayList.value) {
    list.value = []
  }
}

watch(() => playInfo.playerListId, () => {
  if (!isShowPlayList.value) return
  loadList(true)
})

watch([() => playerListRevision.value, () => playerList.length], () => {
  if (!isShowPlayList.value) return
  if (!isDragging.value && !isDropping.value) {
    loadList(false)
  }
})

watch(isShowPlayList, (visible) => {
  if (visible) {
    containerHeight.value = Math.max(200, Math.min(480, window.innerHeight - 160) - 49)
    loadList(false)
    scrollTop.value = calculateTargetScrollTop()
    void nextTick(() => {
      if (listRef.value) {
        listRef.value.scrollTop = scrollTop.value
      }
      requestAnimationFrame(() => {
        if (!isShowPlayList.value || !listRef.value) return
        const measured = listRef.value.clientHeight
        if (measured && Math.abs(measured - containerHeight.value) > 4) {
          containerHeight.value = measured
          scrollToActive()
        }
      })
    })
  }
})

watch(() => playMusicInfo.musicInfo?.id, () => {
  if (isShowPlayList.value && !isDragging.value && !isDropping.value) {
    void nextTick(scrollToActive)
  }
})

const handleWindowPointerDown = (event) => {
  if (!isShowPlayList.value) return
  if (isDragging.value || isDropping.value || isPointerDown) return
  const path = event.composedPath ? event.composedPath() : []
  if (panelRef.value && (panelRef.value.contains(event.target) || path.includes(panelRef.value))) return
  if (path.some(el => el.classList?.contains('playlist-btn-toggle') || el.closest?.('.playlist-btn-toggle'))) return
  setShowPlayList(false)
}

const handleWindowKeyDown = (event) => {
  if (!isShowPlayList.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    event.stopImmediatePropagation()
    setShowPlayList(false)
  } else if (event.key === 'Enter') {
    event.preventDefault()
    event.stopPropagation()
    event.stopImmediatePropagation()
  }
}

onMounted(() => {
  window.addEventListener('pointerdown', handleWindowPointerDown, true)
  window.addEventListener('pointermove', handleWindowPointerMove)
  window.addEventListener('pointerup', handleWindowPointerUp)
  window.addEventListener('pointercancel', handleWindowPointerUp)
  window.addEventListener('blur', handleWindowPointerUp)
  window.addEventListener('keydown', handleWindowKeyDown, true)
})

onBeforeUnmount(() => {
  stopAutoScroll()
  if (dropTimeoutId) clearTimeout(dropTimeoutId)
  window.removeEventListener('pointerdown', handleWindowPointerDown, true)
  window.removeEventListener('pointermove', handleWindowPointerMove)
  window.removeEventListener('pointerup', handleWindowPointerUp)
  window.removeEventListener('pointercancel', handleWindowPointerUp)
  window.removeEventListener('blur', handleWindowPointerUp)
  window.removeEventListener('keydown', handleWindowKeyDown, true)
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.panel {
  position: fixed;
  right: 24px;
  bottom: 74px;
  width: 340px;
  max-height: min(480px, calc(100vh - 160px));
  background: rgba(28, 28, 32, 0.96);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 14px;
  box-shadow: 0 16px 40px rgba(0, 0, 0, 0.55);
  display: flex;
  flex-direction: column;
  z-index: 1000;
  overflow: hidden;
  user-select: none;
  box-sizing: border-box;
  color: #fff;
  font-family: var(--playlist-font-family, inherit);
  font-weight: var(--playlist-font-weight, 400);
  transition: bottom @transition-fast;

  &.inPlayDetail {
    bottom: 118px;
  }

  &.panelDragging {
    user-select: none !important;
  }
}

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 14px 20px 12px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
}

.countText {
  font-family: inherit;
  font-size: 16px;
  font-weight: var(--playlist-font-weight-title, 700);
  color: #fff;
  letter-spacing: 0.5px;
}

.trashBtn {
  background: transparent;
  border: none;
  padding: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: rgba(255, 255, 255, 0.75);
  cursor: pointer;
  border-radius: 6px;
  transition: color @transition-fast, background-color @transition-fast, opacity @transition-fast;

  &:hover:not(:disabled) {
    color: #fff;
    background: rgba(255, 255, 255, 0.1);
  }

  &:disabled {
    opacity: 0.25;
    cursor: default;
  }
}

.listContent {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden !important;
  padding: 0;
  scroll-behavior: auto !important;

  &::-webkit-scrollbar {
    width: 6px;
    height: 0;
    background: transparent;
  }
  &::-webkit-scrollbar-track {
    background: transparent;
  }
  &::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.22);
    border-radius: 3px;
  }
  &::-webkit-scrollbar-thumb:hover {
    background: rgba(255, 255, 255, 0.38);
  }
  &::-webkit-scrollbar-corner {
    background: transparent;
    display: none;
  }
}

.emptyText {
  font-family: inherit;
  padding: 40px 20px;
  text-align: center;
  color: rgba(255, 255, 255, 0.4);
  font-size: 13px;
  font-weight: var(--playlist-font-weight, 400);
}

.songItem {
  height: 54px;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 20px;
  gap: 12px;
  cursor: grab;
  touch-action: none;
  user-select: none;

  &:hover:not(.draggingCard):not(.droppingCard) {
    background-color: rgba(255, 255, 255, 0.07);
  }

  &.activeSong {
    .songName {
      color: var(--play-detail-accent, #2ac5f4);
      font-weight: var(--playlist-font-weight-bold, 600);
    }
    .songSinger {
      color: var(--play-detail-accent, #2ac5f4);
      opacity: 0.9;
    }
  }

  &.draggingCard {
    z-index: 50 !important;
    background: rgba(48, 48, 50, 0.98) !important;
    box-shadow: 0 16px 36px rgba(0, 0, 0, 0.6), 0 2px 6px rgba(0, 0, 0, 0.3), inset 0 1px 0 rgba(255, 255, 255, 0.2) !important;
    border-radius: 10px;
    cursor: grabbing !important;
    will-change: transform;
  }

  &.droppingCard {
    z-index: 50 !important;
    background: rgba(42, 42, 44, 0.96) !important;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35), inset 0 1px 0 rgba(255, 255, 255, 0.12) !important;
    border-radius: 10px;
    cursor: grabbing !important;
    will-change: transform;
  }
}

.songInfo {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  pointer-events: none;
}

.songName {
  font-family: inherit;
  font-size: 14px;
  font-weight: var(--playlist-font-weight, 500);
  color: #fff;
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.songSinger {
  font-family: inherit;
  font-size: 12px;
  font-weight: var(--playlist-font-weight-sub, 400);
  color: rgba(255, 255, 255, 0.55);
  line-height: 1.2;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.removeBtn {
  flex: none;
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: none;
  padding: 0;
  border-radius: 6px;
  cursor: pointer;
  transition: background-color @transition-fast;

  &:hover {
    background-color: rgba(255, 255, 255, 0.12);

    .removeDash {
      background-color: #ff5c5c;
    }
  }

  &:active {
    transform: scale(0.92);
  }
}

.removeDash {
  display: block;
  width: 13px;
  height: 2px;
  border-radius: 1px;
  background-color: rgba(255, 255, 255, 0.65);
  transition: background-color @transition-fast;
}

.transitionActive {
  transition: opacity 0.2s cubic-bezier(0.2, 0.9, 0.3, 1), transform 0.2s cubic-bezier(0.2, 0.9, 0.3, 1) !important;
}

.transitionLeaveActive {
  transition: opacity 0.16s cubic-bezier(0.4, 0, 0.8, 1), transform 0.16s cubic-bezier(0.4, 0, 0.8, 1) !important;
}

.transitionFrom {
  opacity: 0 !important;
  transform: translateY(12px) scale(0.97) !important;
}

.transitionTo {
  opacity: 1 !important;
  transform: translateY(0) scale(1) !important;
}

@media (prefers-reduced-motion: reduce) {
  .songItem {
    transition: background-color @transition-fast !important;
  }
}
</style>
