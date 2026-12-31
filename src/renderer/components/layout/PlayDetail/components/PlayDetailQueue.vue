<template>
  <div :class="$style.queue">
    <div :class="$style.header">
      <div :class="$style.titleBlock">
        <div :class="$style.eyebrowRow">
          <span :class="$style.eyebrow">{{ modeLabel }}</span>
          <span v-if="list.length" :class="$style.countPill">
            <common-odometer-number :value="countLabel" :overshoot="true" />
          </span>
        </div>
        <h2 :class="$style.heading">{{ $t('player__play_list') }}</h2>
      </div>

      <div :class="$style.actions">
        <button
          v-if="hasTauri"
          type="button"
          :class="[$style.actionBtn, { [$style.actionBtnActive]: isAutoMixEnabled }]"
          :aria-pressed="isAutoMixEnabled"
          :aria-label="isAutoMixEnabled ? '关闭 AutoMix 智能混音' : '开启 AutoMix 智能混音'"
          ignore-tip
          @click="updateSetting({ 'player.autoMixEnabled': !appSetting['player.autoMixEnabled'] })"
        >
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M6 16c5 0 7-8 12-8a4 4 0 0 1 0 8C13 16 11 8 6 8a4 4 0 1 0 0 8Z" />
          </svg>
          <span>AutoMix</span>
        </button>
        <button
          type="button"
          :class="$style.actionBtn"
          :disabled="currentIndex < 0"
          :aria-label="$t('play_detail__queue_locate')"
          @click="scrollToActive(true)"
        >
          <LocateFixed :size="15" :stroke-width="2" aria-hidden="true" />
          <span>{{ $t('play_detail__queue_locate') }}</span>
        </button>
        <button
          type="button"
          :class="$style.actionBtn"
          :disabled="isClearDisabled"
          :aria-label="$t('player__clear_list')"
          @click="handleClearAll"
        >
          <Trash2 :size="15" :stroke-width="2" aria-hidden="true" />
          <span>{{ $t('play_detail__queue_clear') }}</span>
        </button>
      </div>
    </div>

    <div ref="listRef" class="scroll" :class="$style.listScroll" @scroll.passive="handleScroll">
      <div v-if="!list.length" :class="$style.emptyState">
        <Disc3 :size="36" :stroke-width="1.5" aria-hidden="true" />
        <p>{{ $t('no_item') }}</p>
      </div>

      <div
        v-else
        :style="{ height: `${totalHeight}px`, position: 'relative', width: '100%' }"
      >
        <div
          v-for="item in visibleList"
          :key="item._panelKey"
          :class="[$style.row, { [$style.activeRow]: item.isCurrent }]"
          :style="{ transform: `translate3d(0, ${item.top}px, 0)` }"
          @dblclick="handlePlay(item.rawIndex)"
        >
          <div :class="$style.indexCell" @click.stop="handlePlay(item.rawIndex)">
            <common-playing-bars v-if="item.isCurrent" :size="16" :in-play-detail="true" :class="$style.activeIcon" />
            <template v-else>
              <span :class="$style.indexNum">{{ item.rawIndex + 1 }}</span>
              <Play :size="14" :stroke-width="2.2" fill="currentColor" :class="$style.hoverPlayIcon" aria-hidden="true" />
            </template>
          </div>

          <common-music-pic
            :class="$style.pic"
            :music-info="item.musicInfo"
            :fallback-pic="item.pic"
          />

          <div :class="$style.meta">
            <div :class="$style.nameLine">
              <span :class="$style.songName" :title="item.name">{{ item.name }}</span>
              <span v-if="item.isTemp" :class="$style.upNextTag">{{ $t('play_detail__up_next') }}</span>
            </div>
            <div :class="$style.subLine">
              <span :class="$style.singer" :title="item.subText">{{ item.subText }}</span>
            </div>
          </div>

          <span :class="$style.interval">{{ item.interval }}</span>

          <button
            type="button"
            :class="$style.removeBtn"
            :aria-label="$t('list__remove')"
            @click.stop="handleRemove(item)"
            @dblclick.stop
          >
            <X :size="15" :stroke-width="2" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from '@common/utils/vueTools'
import { Disc3, LocateFixed, Play, Trash2, X } from '@lucide/vue'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import {
  playInfo,
  playMusicInfo,
  playerList,
  playerListRevision,
  tempPlayList,
} from '@renderer/store/player/state'
import {
  clearPlayerList,
  removePlayerListMusic,
  setPlayMusicInfo,
  updatePlayIndex,
} from '@renderer/store/player/action'
import { getPlayerList, playFromPlayerList, stop } from '@renderer/core/player'

const props = defineProps<{
  active: boolean
}>()

const t = useI18n()
const hasTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const isAutoMixEnabled = computed(() => Boolean(appSetting['player.autoMixEnabled']))

const ITEM_HEIGHT = 60
const BUFFER_SIZE = 10

const listRef = ref<HTMLElement | null>(null)
const list = shallowRef<Array<LX.Music.MusicInfo | LX.Download.ListItem>>([])
const scrollTop = ref(0)
const containerHeight = ref(420)

let keySeed = 0
const rowKeyMap = new WeakMap<object, string>()
let resizeObserver: ResizeObserver | null = null

const getRowKey = (rawItem: LX.Music.MusicInfo | LX.Download.ListItem, fallbackIdx: number) => {
  let key = rowKeyMap.get(rawItem)
  if (!key) {
    key = `pq_${rawItem.id || 'track'}_${++keySeed}`
    rowKeyMap.set(rawItem, key)
  }
  return key || `pq_${fallbackIdx}`
}

const getDisplayInfo = (rawItem: LX.Music.MusicInfo | LX.Download.ListItem) => {
  if ('progress' in rawItem) {
    const info = rawItem.metadata.musicInfo
    const albumName = info.meta?.albumName ?? ''
    const pic = typeof info.meta?.picUrl === 'string' ? info.meta.picUrl : ''
    return {
      musicInfo: info,
      name: info.name,
      subText: albumName ? `${info.singer} · ${albumName}` : info.singer,
      interval: info.interval ?? '',
      pic,
    }
  }
  const albumName = rawItem.meta?.albumName ?? ''
  const pic = typeof rawItem.meta?.picUrl === 'string' ? rawItem.meta.picUrl : ''
  return {
    musicInfo: rawItem,
    name: rawItem.name,
    subText: albumName ? `${rawItem.singer} · ${albumName}` : rawItem.singer,
    interval: rawItem.interval ?? '',
    pic,
  }
}

const tempIdSet = computed(() => {
  const set = new Set<string>()
  for (const item of tempPlayList) {
    if (item.musicInfo?.id) set.add(item.musicInfo.id)
  }
  return set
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

const modeLabel = computed(() => {
  switch (appSetting['player.togglePlayMethod']) {
    case 'listLoop': return t('player__play_toggle_mode_list_loop')
    case 'random': return t('player__play_toggle_mode_random')
    case 'list': return t('player__play_toggle_mode_list')
    case 'singleLoop': return t('player__play_toggle_mode_single_loop')
    default: return t('player__play_toggle_mode_off')
  }
})

const countLabel = computed(() => {
  const total = list.value.length
  if (currentIndex.value >= 0) return `${currentIndex.value + 1} / ${total}`
  return `${total}`
})

const isClearDisabled = computed(() => {
  if (!list.value.length) return true
  const curId = playMusicInfo.musicInfo?.id
  if (curId && list.value.length === 1 && list.value[0].id === curId) return true
  return false
})

const totalHeight = computed(() => list.value.length * ITEM_HEIGHT)

const startIndex = computed(() => Math.max(0, Math.floor(scrollTop.value / ITEM_HEIGHT) - BUFFER_SIZE))

const endIndex = computed(() => {
  const visibleCount = Math.ceil(containerHeight.value / ITEM_HEIGHT)
  return Math.min(list.value.length, Math.floor(scrollTop.value / ITEM_HEIGHT) + visibleCount + BUFFER_SIZE)
})

const visibleList = computed(() => {
  const start = startIndex.value
  const end = endIndex.value
  const rawList = list.value
  const curId = playMusicInfo.musicInfo?.id
  const curIdx = currentIndex.value
  const nextIds = tempIdSet.value
  const items = []

  for (let i = start; i < end; i++) {
    const rawItem = rawList[i]
    if (!rawItem) continue
    const info = getDisplayInfo(rawItem)
    const isCurrent = rawItem.id && curId ? rawItem.id === curId : i === curIdx
    items.push({
      _panelKey: getRowKey(rawItem, i),
      rawIndex: i,
      top: i * ITEM_HEIGHT,
      id: rawItem.id,
      isCurrent,
      isTemp: Boolean(rawItem.id && nextIds.has(rawItem.id)),
      ...info,
    })
  }
  return items
})

const loadList = (shouldScroll = false) => {
  list.value = getPlayerList().slice()
  if (shouldScroll) {
    void nextTick(() => { scrollToActive(false) })
  }
}

const scrollToActive = (smooth = false) => {
  if (currentIndex.value < 0 || !list.value.length || !listRef.value) return
  const ch = listRef.value.clientHeight || containerHeight.value || 420
  const target = Math.max(0, Math.floor(currentIndex.value * ITEM_HEIGHT - ch / 2 + ITEM_HEIGHT / 2))
  scrollTop.value = target
  if (smooth) {
    listRef.value.scrollTo({ top: target, behavior: 'smooth' })
  } else {
    listRef.value.scrollTop = target
  }
}

const handleScroll = (event: Event) => {
  const target = event.target as HTMLElement | null
  if (target) scrollTop.value = target.scrollTop
}

const handlePlay = (index: number) => {
  playFromPlayerList(index)
}

const handleRemove = (item: { id: string, rawIndex: number }) => {
  if (!item.id) return
  const isCurrentPlaying = item.id === playMusicInfo.musicInfo?.id
  const targetIndex = item.rawIndex
  removePlayerListMusic(item.id)
  updatePlayIndex()
  loadList(false)
  if (isCurrentPlaying) {
    if (playerList.length) {
      playFromPlayerList(Math.min(targetIndex, playerList.length - 1))
    } else {
      stop()
      setPlayMusicInfo(null, null)
    }
  }
}

const handleClearAll = () => {
  clearPlayerList(true)
  updatePlayIndex()
  loadList(false)
  scrollTop.value = 0
  if (listRef.value) listRef.value.scrollTop = 0
}

const measureContainer = () => {
  if (!listRef.value) return
  const height = listRef.value.clientHeight
  if (height > 0) containerHeight.value = height
}

watch(() => props.active, (active) => {
  if (!active) return
  loadList(true)
  void nextTick(measureContainer)
}, { immediate: true })

watch([() => playerListRevision.value, () => playerList.length, () => playInfo.playerListId], () => {
  if (!props.active) return
  loadList(false)
})

watch(() => playMusicInfo.musicInfo?.id, () => {
  if (!props.active) return
  void nextTick(() => { scrollToActive(false) })
})

onMounted(() => {
  measureContainer()
  if (typeof ResizeObserver !== 'undefined' && listRef.value) {
    resizeObserver = new ResizeObserver(measureContainer)
    resizeObserver.observe(listRef.value)
  }
})

onBeforeUnmount(() => {
  resizeObserver?.disconnect()
  resizeObserver = null
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.queue {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  color: rgba(255, 255, 255, 0.92);
}

.header {
  flex: none;
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 4px 16px;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
}

.titleBlock {
  min-width: 0;
}

.eyebrowRow {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.eyebrow {
  font-size: 12px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.56);
  letter-spacing: 0.02em;
}

.countPill {
  padding: 2px 8px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.12);
  color: rgba(255, 255, 255, 0.84);
  font-size: 11px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.heading {
  margin: 0;
  font-size: clamp(22px, 2.2vw, 30px);
  font-weight: 800;
  letter-spacing: -0.025em;
  line-height: 1.15;
  color: #ffffff;
}

.actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}

.actionBtn {
  height: 32px;
  padding: 0 12px;
  box-sizing: border-box;
  border-radius: 999px;
  border: 1px solid transparent;
  background-color: rgba(255, 255, 255, 0.1);
  color: rgba(255, 255, 255, 0.86);
  font-size: 12.5px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
  cursor: pointer;
  transition:
    background-color var(--motion-dur-quick) var(--motion-ease-out),
    color var(--motion-dur-quick) var(--motion-ease-out),
    border-color var(--motion-dur-quick) var(--motion-ease-out),
    opacity var(--motion-dur-quick) var(--motion-ease-out);

  &:hover:not(:disabled) {
    background-color: rgba(255, 255, 255, 0.18);
    color: #ffffff;
  }

  &:active:not(:disabled) {
    background-color: rgba(255, 255, 255, 0.24);
  }

  &:focus-visible {
    outline: 2px solid var(--color-primary-light-400);
    outline-offset: 2px;
  }

  &:disabled {
    opacity: 0.35;
    cursor: default;
  }
}

.actionBtnActive {
  &,
  &:hover:not(:disabled),
  &:active:not(:disabled) {
    color: var(--color-primary);
    background-color: var(--color-primary-light-400-alpha-200);
    border-color: var(--color-primary-alpha-500);
  }
}

.listScroll {
  flex: 1 1 auto;
  min-height: 0;
  margin-top: 8px;
  padding-right: 6px;
  overflow-y: auto;
  overflow-x: hidden;
  scroll-behavior: auto !important;

  &::-webkit-scrollbar {
    width: 6px;
  }
  &::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.18);
    border-radius: 3px;
  }
  &::-webkit-scrollbar-thumb:hover {
    background: rgba(255, 255, 255, 0.32);
  }
}

.emptyState {
  height: 100%;
  min-height: 220px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: rgba(255, 255, 255, 0.5);

  p {
    margin: 0;
    font-size: 14px;
  }
}

.row {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 56px;
  padding: 0 12px 0 8px;
  border-radius: 12px;
  display: flex;
  align-items: center;
  gap: 12px;
  user-select: none;
  cursor: default;
  transition: background-color 140ms ease;

  &:hover {
    background: rgba(255, 255, 255, 0.08);

    .indexNum {
      display: none;
    }
    .hoverPlayIcon {
      display: block;
    }
    .removeBtn {
      opacity: 0.72;
    }
  }

  &.activeRow {
    background: rgba(255, 255, 255, 0.13);

    .songName {
      color: #ffffff;
      font-weight: 700;
    }
    .singer {
      color: rgba(255, 255, 255, 0.78);
    }
  }
}

.indexCell {
  width: 28px;
  height: 28px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 8px;
  cursor: pointer;
  color: rgba(255, 255, 255, 0.52);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;

  &:hover {
    color: #ffffff;
  }
}

.activeIcon {
  color: #ffffff;
}

.hoverPlayIcon {
  display: none;
  color: #ffffff;
}

.pic {
  width: 40px !important;
  height: 40px !important;
  margin-right: 0 !important;
  border-radius: 9px !important;
  background: rgba(255, 255, 255, 0.08) !important;
}

.meta {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.nameLine {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.songName {
  min-width: 0;
  .mixin-ellipsis-1();
  font-size: 14px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.94);
  line-height: 1.25;
}

.upNextTag {
  flex: none;
  padding: 1px 7px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.16);
  color: #ffffff;
  font-size: 10.5px;
  font-weight: 700;
}

.subLine {
  min-width: 0;
}

.singer {
  display: block;
  .mixin-ellipsis-1();
  font-size: 12px;
  color: rgba(255, 255, 255, 0.54);
  line-height: 1.25;
}

.interval {
  flex: none;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: rgba(255, 255, 255, 0.48);
  padding-right: 4px;
}

.removeBtn {
  width: 28px;
  height: 28px;
  flex: none;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: rgba(255, 255, 255, 0.72);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transition: opacity 140ms ease, background-color 140ms ease, color 140ms ease;

  &:hover {
    opacity: 1 !important;
    background: rgba(255, 255, 255, 0.14);
    color: #ffffff;
  }
}
</style>
