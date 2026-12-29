<template>
  <div
    ref="rootRef"
    :class="$style.shelfRoot"
    :style="rootStyle"
    :data-still="isShelfStill ? '1' : undefined"
    tabindex="0"
    @keydown="handleKeydown"
  >
    <div v-if="!embedded" :class="$style.topBar">
      <div ref="leftTabsRef" :class="$style.leftTabs" role="tablist" :aria-label="$t('my_list')">
        <div
          v-show="leftTabUnderlineVisible"
          :class="[$style.leftTabUnderline, { [$style.underlineAnimate]: leftTabUnderlineAnimate }]"
          :style="leftTabUnderlineStyle"
          aria-hidden="true"
        />
        <button
          v-for="pl in visiblePlaylists"
          :key="pl.id"
          :data-indicator-key="pl.id"
          type="button"
          role="tab"
          :aria-selected="pl.id === listId"
          :class="[$style.listTab, { [$style.active]: pl.id === listId }]"
          @click="emit('select-list', pl.id)"
        >
          <span>{{ pl.name }}</span>
        </button>
        <div v-if="extraPlaylists.length" :class="$style.moreWrap">
          <button
            type="button"
            data-indicator-key="__more__"
            :class="[$style.listTab, { [$style.active]: isExtraActive }]"
            @click.stop="showMoreLists = !showMoreLists"
          >
            <span>{{ isExtraActive ? activePlaylistName : $t('list__shelf_more_lists') }}</span>
            <ChevronDown :size="13" :stroke-width="2" aria-hidden="true" />
          </button>
          <transition
            :enter-active-class="$style.moreEnterActive"
            :enter-from-class="$style.moreEnterFrom"
            :leave-active-class="$style.moreLeaveActive"
            :leave-to-class="$style.moreLeaveTo"
          >
            <div v-if="showMoreLists" :class="$style.moreDropdown" @click.stop>
              <button
                v-for="pl in extraPlaylists"
                :key="pl.id"
                type="button"
                :class="[$style.moreItem, { [$style.activeMore]: pl.id === listId }]"
                @click="handlePickExtraList(pl.id)"
              >
                <span>{{ pl.name }}</span>
              </button>
            </div>
          </transition>
        </div>
      </div>

      <div :class="$style.rightControls">
        <div ref="sortGroupRef" :class="$style.sortGroup" role="group" aria-label="Sort records">
          <div
            v-show="sortUnderlineVisible"
            :class="[$style.sortUnderline, { [$style.underlineAnimate]: sortUnderlineAnimate }]"
            :style="sortUnderlineStyle"
            aria-hidden="true"
          />
          <button
            v-for="opt in sortOptions"
            :key="opt.id"
            :data-indicator-key="opt.id"
            type="button"
            :class="[$style.sortBtn, { [$style.activeSort]: sortMode === opt.id }]"
            @click="sortMode = opt.id"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>
    </div>

    <div
      ref="stageRef"
      :class="[$style.stage, { [$style.stageDragging]: isShelfDragging }]"
      @wheel="handleWheel"
    >
      <transition
        :enter-active-class="$style.shelfSwitchEnterActive"
        :enter-from-class="$style.shelfSwitchHidden"
        :leave-active-class="$style.shelfSwitchLeaveActive"
        :leave-to-class="$style.shelfSwitchHidden"
      >
        <div
          v-if="sortedRecords.length"
          :key="`shelf:${listId}`"
          :class="$style.shelfPlane"
        >
          <div
            v-for="slot in visibleSlots"
            :key="slot.record.key"
            :ref="getItemRefBinder(slot.record.key)"
            :class="[$style.shelfItem, { [$style.active]: slot.index === windowCenter }]"
            @click="handleItemClick(slot)"
          >
            <div
              :class="[$style.shelfItemEntrance, { [$style.shelfItemEntering]: isSlotEntering(slot.record.key) }]"
              :style="getEntranceStyle(slot)"
            >
              <div :class="$style.shelfItemLift">
                <div
                  :ref="getShadowRefBinder(slot.record.key)"
                  :class="$style.cardShadow"
                  aria-hidden="true"
                />
                <div
                  :ref="getCardRefBinder(slot.record.key)"
                  :class="$style.shelfCard"
                :style="{
                  backgroundColor: slot.palette.bg,
                  color: slot.palette.fg,
                }"
              >
                <div
                  :ref="getSpineLayerRefBinder(slot.record.key)"
                  :class="$style.spineLayer"
                  :style="{ width: `${getSpineWidth(slot.record.key)}px` }"
                >
                  <div :class="$style.spineText">
                    <span :class="$style.spineTitle">{{ slot.record.title }}</span>
                    <span :class="$style.spineArtist" :style="{ color: slot.palette.muted }">{{ slot.record.artist }}</span>
                  </div>
                  <div :class="$style.spineThumb">
                    <img
                      v-if="slot.spineThumbUrl"
                      :src="slot.spineThumbUrl"
                      :class="$style.spineThumbImg"
                      alt=""
                      loading="lazy"
                      decoding="async"
                    >
                    <Disc3 v-else :size="14" :stroke-width="1.8" :style="{ color: slot.palette.muted }" aria-hidden="true" />
                  </div>
                </div>

                <div
                  :ref="getOpenLayerRefBinder(slot.record.key)"
                  :class="$style.openLayer"
                  :style="{ width: `${openCardWidth}px` }"
                >
                  <div
                    :class="$style.openCoverBox"
                    @click.stop="handleOpenLayerClick(slot)"
                  >
                    <div :class="$style.coverPlaceholder">
                      <Disc3 :size="44" :stroke-width="1.6" aria-hidden="true" />
                    </div>
                    <transition
                      :enter-active-class="$style.coverRevealEnterActive"
                      :enter-from-class="$style.coverRevealEnterFrom"
                    >
                      <img
                        v-if="slot.openCoverUrl"
                        :src="slot.openCoverUrl"
                        :class="$style.openCoverImg"
                        :alt="slot.record.title"
                        decoding="async"
                      >
                    </transition>
                  </div>

                  <div :class="$style.openMeta">
                    <h3
                      :class="[$style.openTitle, { [$style.clickableTitle]: canOpenRecord(slot.record) }]"
                      :title="slot.record.title"
                      @click.stop="handleOpenLayerClick(slot)"
                    >
                      {{ slot.record.title }}
                    </h3>
                    <p :class="$style.openSub" :style="{ color: slot.palette.muted }">
                      <span :class="$style.openArtist">{{ slot.record.artist }}</span>
                      <span v-if="slot.record.yearLabel" :class="$style.openMetaExtra">{{ slot.record.yearLabel }}</span>
                      <span v-if="slot.trackCount != null" :class="$style.openMetaExtra">{{ $t('list__shelf_track_count', { count: slot.trackCount }) }}</span>
                    </p>

                    <div :class="$style.openActions">
                      <button
                        type="button"
                        data-no-drag
                        :class="$style.primaryPlayBtn"
                        :style="{
                          backgroundColor: slot.isLight ? '#101014' : '#ffffff',
                          color: slot.isLight ? '#ffffff' : '#101014',
                        }"
                        :aria-label="isRecordPlaying(slot.record) && isPlay ? $t('player__pause') : $t('player__play')"
                        @click.stop="handlePlayRecord(slot.record)"
                      >
                        <span
                          :class="$style.primaryPlayStage"
                          :style="{ width: `${actionIconSize}px`, height: `${actionIconSize}px` }"
                          aria-hidden="true"
                        >
                          <span :class="[$style.primaryPlaySlot, { [$style.primaryPlayVisible]: isRecordPlaying(slot.record) && isPlay }]">
                            <Pause :size="actionIconSize" :stroke-width="2.3" fill="currentColor" />
                          </span>
                          <span :class="[$style.primaryPlaySlot, $style.primaryPlayOptical, { [$style.primaryPlayVisible]: !(isRecordPlaying(slot.record) && isPlay) }]">
                            <Play :size="actionIconSize" :stroke-width="2.3" fill="currentColor" />
                          </span>
                        </span>
                      </button>

                      <button
                        type="button"
                        data-no-drag
                        :class="[$style.moreActionBtn, { [$style.moreActionOpen]: showTracksDrawer }]"
                        :aria-label="$t('list__shelf_tracks_menu')"
                        @click.stop="toggleTracksDrawer(slot)"
                      >
                        <MoreHorizontal :size="moreIconSize" :stroke-width="2.1" aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

        <div v-else :key="`empty:${listId}`" :class="$style.emptyState">
          <template v-if="isAlbumsMode">
            <Disc3 :size="40" :stroke-width="1.5" aria-hidden="true" />
            <p :class="$style.emptyTitle">还没有专辑</p>
            <button
              v-if="embedded"
              type="button"
              :class="$style.emptyDiscoverBtn"
              @click="emit('open-discover')"
            >
              去发现
            </button>
          </template>
          <template v-else>
            <Disc3 :size="40" :stroke-width="1.5" aria-hidden="true" />
            <p>{{ $t('no_item') }}</p>
          </template>
        </div>
      </transition>

      <div :class="[$style.edgeFade, $style.edgeFadeLeft]" aria-hidden="true" />
      <div :class="[$style.edgeFade, $style.edgeFadeRight]" aria-hidden="true" />

      <div
        v-if="showTracksDrawer && activeRecord"
        :class="[$style.tracksPopover, { [$style.tracksPopoverAlbum]: isAlbumsMode }]"
        data-no-drag
        @click.stop
      >
        <template v-if="isAlbumsMode">
          <div :class="$style.albumMenuHead">
            <span :class="$style.albumMenuTitle">{{ activeRecord?.title }}</span>
            <span :class="$style.albumMenuArtist">{{ activeRecord?.artist }}</span>
            <span v-if="activeRecordTrackCount != null" :class="$style.albumMenuArtist">
              {{ $t('list__shelf_track_count', { count: activeRecordTrackCount }) }}
            </span>
          </div>
          <div :class="$style.albumMenuActions">
            <button
              v-if="canOpenRecord(activeRecord)"
              type="button"
              :class="$style.albumMenuBtn"
              @click="openActiveAlbum"
            >
              <Disc3 :size="15" :stroke-width="2" aria-hidden="true" />
              <span>打开专辑详情</span>
            </button>
            <button
              type="button"
              :class="$style.albumMenuBtn"
              @click="handlePlayActiveAlbum"
            >
              <Play :size="15" :stroke-width="2" fill="currentColor" aria-hidden="true" />
              <span>播放专辑</span>
            </button>
            <button
              type="button"
              :class="[$style.albumMenuBtn, { [$style.albumMenuBtnActive]: isAlbumRecordSaved(activeRecord) }]"
              @click="handleToggleActiveAlbumSaved"
            >
              <Heart
                :size="15"
                :stroke-width="2"
                :fill="isAlbumRecordSaved(activeRecord) ? 'currentColor' : 'none'"
                aria-hidden="true"
              />
              <span>{{ isAlbumRecordSaved(activeRecord) ? '取消收藏专辑' : '收藏专辑' }}</span>
            </button>
          </div>
          <template v-if="(activeRecord?.tracks.length ?? 0) > 0">
            <div :class="$style.albumTracksLabel">已喜欢的收录曲目（{{ activeRecord?.tracks.length ?? 0 }}）</div>
            <div class="scroll" data-tracks-scroll :class="$style.tracksScroll">
              <div
                v-for="(entry, idx) in (activeRecord?.tracks ?? [])"
                :key="entry.musicInfo.id"
                :class="[$style.trackItem, { [$style.trackPlaying]: isTrackPlaying(entry.musicInfo) }]"
                @click="handlePlaySingleTrack(entry.listIndex, entry.musicInfo)"
              >
                <span :class="$style.trackNum">{{ idx + 1 }}</span>
                <div :class="$style.trackInfo">
                  <span :class="$style.trackName">{{ entry.musicInfo.name }}</span>
                  <span :class="$style.trackArtist">{{ entry.musicInfo.singer }}</span>
                </div>
                <button
                  type="button"
                  :class="$style.trackQueueBtn"
                  :title="$t('list__play_later')"
                  @click.stop="handlePlayNext(entry.musicInfo)"
                >
                  <ListPlus :size="14" :stroke-width="2" aria-hidden="true" />
                </button>
              </div>
            </div>
          </template>
          <div v-else :class="$style.albumTracksLabel">暂无已喜欢的收录曲目</div>
        </template>
        <template v-else>
          <div :class="$style.tracksPopoverHead">
            <span>{{ $t('list__shelf_tracks_title', { count: activeRecord?.tracks.length ?? 0 }) }}</span>
            <button
              v-if="activeRecord && canOpenRecord(activeRecord)"
              type="button"
              :class="$style.openAlbumBtn"
              @click="openActiveAlbum"
            >
              {{ $t('list__shelf_open_album') }}
            </button>
          </div>
          <div class="scroll" data-tracks-scroll :class="$style.tracksScroll">
            <div
              v-for="(entry, idx) in activeRecord?.tracks ?? []"
              :key="entry.musicInfo.id"
              :class="[$style.trackItem, { [$style.trackPlaying]: isTrackPlaying(entry.musicInfo) }]"
              @click="handlePlaySingleTrack(entry.listIndex, entry.musicInfo)"
            >
              <span :class="$style.trackNum">{{ idx + 1 }}</span>
              <div :class="$style.trackInfo">
                <span :class="$style.trackName">{{ entry.musicInfo.name }}</span>
                <span :class="$style.trackArtist">{{ entry.musicInfo.singer }}</span>
              </div>
              <button
                type="button"
                :class="$style.trackQueueBtn"
                :title="$t('list__play_later')"
                @click.stop="handlePlayNext(entry.musicInfo)"
              >
                <ListPlus :size="14" :stroke-width="2" aria-hidden="true" />
              </button>
            </div>
          </div>
        </template>
      </div>
    </div>

    <div
      ref="timelineRef"
      :class="[$style.timelineSection, { [$style.timelineHidden]: !sortedRecords.length }]"
      @pointerdown="handleTimelinePointerDown"
      @pointermove="handleTimelinePointerMove"
      @pointerup="handleTimelinePointerUp"
      @pointercancel="handleTimelinePointerUp"
      @pointerleave="handleTimelinePointerLeave"
    >
      <div ref="ticksTrackRef" :class="$style.ticksTrack">
        <span
          v-if="timelineHoverLabel"
          :class="$style.hoverTickLabel"
          :style="{ left: `${(timelineHoverRatio ?? 0) * 100}%` }"
          aria-hidden="true"
        >
          {{ timelineHoverLabel }}
        </span>
        <span
          v-if="sortedRecords.length > 1"
          ref="caretRef"
          :class="$style.caret"
          aria-hidden="true"
        />
        <span
          v-for="idx in TICK_COUNT"
          :key="idx"
          ref="tickRefs"
          :class="$style.tick"
        />
      </div>
      <div :class="$style.markerRow">
        <span
          v-for="marker in timelineMarkers"
          :key="marker.key"
          :class="$style.markerLabel"
          :style="{ left: `${marker.percent}%` }"
        >
          {{ marker.label }}
        </span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import type { PropType } from 'vue'
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  shallowRef,
  watch,
} from '@common/utils/vueTools'
import {
  ChevronDown,
  Disc3,
  Heart,
  ListPlus,
  MoreHorizontal,
  Pause,
  Play,
} from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import { bindDrag, createScalarSpring, isMotionEnabled, rubberBand, SPRING_PRESETS } from '@renderer/utils/springMotion'
import { playList, togglePlay } from '@renderer/core/player/action'
import { addTempPlayList } from '@renderer/store/player/action'
import { isPlay, playMusicInfo } from '@renderer/store/player/state'
import { tempListMeta } from '@renderer/store/list/state'
import { removeLibraryAlbum, resolveAlbumDisplayTrackCount, savedAlbums, toggleLibraryAlbum } from '@renderer/store/library'
import { queueAlbumCountEnrichment } from '@renderer/store/library/albumCountEnrichment'
import { playAlbumDetail } from '@renderer/views/album/Detail/action'
import { useI18n } from '@root/lang'
import useAlbumLink from '@renderer/utils/useAlbumLink'
import {
  buildLibraryRecordGroups,
  getCachedTrackPicUrl,
  resolveRecordTone,
  sortLibraryRecordGroups,
  toneToRecordPalette,
  type LibraryRecordGroup,
  type LibraryRecordSortMode,
  type PlaylistOption,
  type RecordPalette,
} from '@renderer/utils/libraryRecords'
import { getCachedCoverTone, resolveCoverTone, type CoverTone } from '@renderer/utils/coverTone'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'
import { comparePinyin, getSortInitial } from '../utils/librarySort'

const props = defineProps({
  listId: {
    type: String,
    required: true,
  },
  tracks: {
    type: Array as PropType<LX.Music.MusicInfo[]>,
    required: true,
  },
  records: {
    type: Array as PropType<LibraryRecordGroup[]>,
    default: undefined,
  },
  playlists: {
    type: Array as PropType<PlaylistOption[]>,
    default: () => [],
  },
  active: {
    type: Boolean,
    default: true,
  },
  albums: {
    type: Array as PropType<LX.Library.ResolvedLibraryAlbum[]>,
    default: undefined,
  },
  externalSortMode: {
    type: String as PropType<'title' | 'release'>,
    default: undefined,
  },
  embedded: {
    type: Boolean,
    default: false,
  },
})

const emit = defineEmits<{
  (e: 'select-list', listId: string): void
  (e: 'open-discover'): void
}>()

const t = useI18n()
const router = useRouter()
const route = useRoute()
const { canOpenAlbum, toAlbum } = useAlbumLink()

interface ShelfRecord extends Omit<LibraryRecordGroup, 'leadTrack'> {
  leadTrack: LX.Music.MusicInfo | null
  songCount?: number | null
  picUrl: string
  isSaved: boolean
  publishTime: string
}

type ShelfSortMode = LibraryRecordSortMode | 'release'

// Design dimensions mirroring YesPlayMusic's ShelfGeometry (design shelf height 548)
const DESIGN_SHELF_H = 548
const SPINE_BASE_W = 42
const SPINE_STEP_W = 3.5
const SPINE_STEP_MOD = 5
const OPEN_SLOT_W = 436
const OPEN_CARD_W = 420
const OPEN_CARD_INSET = 8
const ITEM_BASE_H = 512
const ITEM_OPEN_EXTRA_H = 36
const RECORD_GAP = 4
const DRAG_PX_DESIGN = 115
const SHELF_OVERSCAN = 160
const TICK_COUNT = 72
const WINDOW_STRIDE = 5
const WINDOW_BUFFER = 6

const clamp = (value: number, min: number, max: number): number => (
  Math.min(max, Math.max(min, value))
)

const hashKey = (input: string): number => {
  let hash = 2166136261
  for (let i = 0; i < input.length; i++) {
    hash ^= input.charCodeAt(i)
    hash = Math.imul(hash, 16777619)
  }
  return hash >>> 0
}

const spineDesignWidth = (key: string): number => (
  SPINE_BASE_W + (hashKey(key) % SPINE_STEP_MOD) * SPINE_STEP_W
)

// How far record [i] is pulled out at continuous position [pos]: 1 at the center,.
// back to a spine one slot away — depends only on the distance from the current position.
const shelfOpenAt = (index: number, pos: number): number => clamp(1 - Math.abs(index - pos), 0, 1)

const rootRef = ref<HTMLElement | null>(null)
const leftTabsRef = ref<HTMLElement | null>(null)
const sortGroupRef = ref<HTMLElement | null>(null)
const stageRef = ref<HTMLElement | null>(null)
const timelineRef = ref<HTMLElement | null>(null)
const ticksTrackRef = ref<HTMLElement | null>(null)
const caretRef = ref<HTMLElement | null>(null)
const tickRefs = ref<HTMLElement[]>([])

const sortMode = ref<LibraryRecordSortMode>('order')
const activeIndex = ref(0)
const windowCenter = ref(0)
const windowAnchor = ref(0)
const isShelfDragging = ref(false)
const isShelfAnimating = ref(false)
const isScrubbing = ref(false)
const timelineHoverRatio = ref<number | null>(null)
const stageWidth = ref(typeof window !== 'undefined' ? Math.max(480, window.innerWidth - 140) : 960)
const stageHeight = ref(DESIGN_SHELF_H)
const showTracksDrawer = ref(false)
const showMoreLists = ref(false)

const coverUrls = reactive<Record<string, string>>({})
const recordTones = reactive<Record<string, CoverTone>>({})
const resolvingKeys = new Set<string>()
const toneAttemptSignatures = new Map<string, string>()

const itemElMap = new Map<string, HTMLElement>()
const cardElMap = new Map<string, HTMLElement>()
const shadowElMap = new Map<string, HTMLElement>()
const spineLayerElMap = new Map<string, HTMLElement>()
const openLayerElMap = new Map<string, HTMLElement>()
const itemPaintCache = new Map<string, { closed: string, open: number, width: string, height: string, zIndex: string, cardRadius: string }>()

let isDisposed = false
let currentShelfPos = 0
let suppressShelfClickUntil = 0
let disposeShelfDrag: (() => void) | null = null
let forceFullPaint = false
let ticksTrackWidth = 0
const lastTickScale = new Float32Array(TICK_COUNT).fill(-1)
const lastTickOpacity = new Float32Array(TICK_COUNT).fill(-1)

type RefBinder = (el: unknown) => void
const itemRefBinders = new Map<string, RefBinder>()
const cardRefBinders = new Map<string, RefBinder>()
const shadowRefBinders = new Map<string, RefBinder>()
const spineLayerRefBinders = new Map<string, RefBinder>()
const openLayerRefBinders = new Map<string, RefBinder>()

const makeRefBinder = (
  elMap: Map<string, HTMLElement>,
  binderMap: Map<string, RefBinder>,
  key: string,
): RefBinder => {
  let binder = binderMap.get(key)
  if (!binder) {
    binder = (el: unknown) => {
      if (el instanceof HTMLElement) {
        elMap.set(key, el)
      } else {
        elMap.delete(key)
        binderMap.delete(key)
      }
    }
    binderMap.set(key, binder)
  }
  return binder
}

const getItemRefBinder = (key: string): RefBinder => {
  let binder = itemRefBinders.get(key)
  if (!binder) {
    binder = (el: unknown) => {
      if (el instanceof HTMLElement) {
        itemElMap.set(key, el)
        itemPaintCache.delete(key)
      } else {
        itemElMap.delete(key)
        itemPaintCache.delete(key)
        itemRefBinders.delete(key)
      }
    }
    itemRefBinders.set(key, binder)
  }
  return binder
}
const getCardRefBinder = (key: string): RefBinder => makeRefBinder(cardElMap, cardRefBinders, key)
const getShadowRefBinder = (key: string): RefBinder => makeRefBinder(shadowElMap, shadowRefBinders, key)
const getSpineLayerRefBinder = (key: string): RefBinder => makeRefBinder(spineLayerElMap, spineLayerRefBinders, key)
const getOpenLayerRefBinder = (key: string): RefBinder => makeRefBinder(openLayerElMap, openLayerRefBinders, key)

const shelfScale = computed(() => clamp(stageHeight.value / DESIGN_SHELF_H, 0.52, 1.35))
const openCardWidth = computed(() => OPEN_CARD_W * shelfScale.value)
const actionIconSize = computed(() => Math.max(12, Math.round(24 * shelfScale.value)))
const moreIconSize = computed(() => Math.max(11, Math.round(20 * shelfScale.value)))
const rootStyle = computed(() => ({
  '--shelf-scale': String(shelfScale.value),
  '--shelf-unit': `${shelfScale.value}px`,
}))

const sortOptions = computed(() => [
  { id: 'order' as const, label: t('list__shelf_sort_order') },
  { id: 'title' as const, label: t('list__shelf_sort_title') },
  { id: 'artist' as const, label: t('list__shelf_sort_artist') },
])

const isAlbumsMode = computed(() => props.albums !== undefined)
const effectiveSortMode = computed<ShelfSortMode>(() => props.externalSortMode ?? sortMode.value)

const visiblePlaylists = computed(() => (props.playlists ?? []).slice(0, 4))
const extraPlaylists = computed(() => (props.playlists ?? []).slice(4))
const isExtraActive = computed(() => extraPlaylists.value.some(p => p.id === props.listId))
const activePlaylistName = computed(() => {
  return (props.playlists ?? []).find(p => p.id === props.listId)?.name ?? ''
})
const activePlaylistTabKey = computed(() => (isExtraActive.value ? '__more__' : props.listId))

const {
  pillVisible: leftTabUnderlineVisible,
  pillAnimate: leftTabUnderlineAnimate,
  pillStyle: leftTabUnderlineStyle,
  sync: syncLeftTabUnderline,
} = useSlidingIndicator(leftTabsRef, () => activePlaylistTabKey.value, {
  mode: '2d',
  watchSource: () => [visiblePlaylists.value.length, isExtraActive.value ? activePlaylistName.value : ''],
})

const {
  pillVisible: sortUnderlineVisible,
  pillAnimate: sortUnderlineAnimate,
  pillStyle: sortUnderlineStyle,
  sync: syncSortUnderline,
} = useSlidingIndicator(sortGroupRef, () => sortMode.value, {
  mode: 'underline',
  watchSource: () => sortOptions.value.map(o => o.label).join(','),
})

const parseReleaseTime = (record: ShelfRecord): number | null => {
  const publishTime = record.publishTime.trim()
  if (publishTime) {
    const direct = Date.parse(publishTime)
    if (Number.isFinite(direct)) return direct
    const ymd = /(\d{4})[-/.年](\d{1,2})(?:[-/.月](\d{1,2}))?/.exec(publishTime)
    if (ymd) {
      const year = Number(ymd[1])
      const month = Number(ymd[2])
      const day = ymd[3] ? Number(ymd[3]) : 1
      const parsed = new Date(year, month - 1, day).getTime()
      if (Number.isFinite(parsed)) return parsed
    }
    const yearOnly = /\b(19\d{2}|20\d{2})\b/.exec(publishTime)
    if (yearOnly) return new Date(Number(yearOnly[1]), 0, 1).getTime()
  }
  const yearLabel = (record.yearLabel ?? '').trim()
  if (/^\d{4}$/.test(yearLabel)) return new Date(Number(yearLabel), 0, 1).getTime()
  return null
}

const compareReleaseDesc = (a: ShelfRecord, b: ShelfRecord): number => {
  const aTime = parseReleaseTime(a)
  const bTime = parseReleaseTime(b)
  if (aTime == null && bTime == null) return comparePinyin(a.title, b.title)
  if (aTime == null) return 1
  if (bTime == null) return -1
  if (bTime !== aTime) return bTime - aTime
  return comparePinyin(a.title, b.title)
}

const groupedRecords = computed<ShelfRecord[]>(() => {
  if (props.albums !== undefined) {
    const sourceTracks = props.tracks
    return props.albums.map((album, index): ShelfRecord => {
      const leadTrack = album.leadTrack ?? null
      let firstIndex = 0
      if (leadTrack) {
        const foundIndex = sourceTracks.findIndex(track => track.id === leadTrack.id)
        if (foundIndex >= 0) firstIndex = foundIndex
      }
      const picUrl = (album.picUrl ?? '').trim() || (leadTrack?.meta?.picUrl ?? '').trim()
      return {
        key: album.id,
        title: album.name,
        artist: album.artist || 'Unknown Artist',
        albumId: album.albumId || null,
        source: album.source,
        firstIndex,
        orderIndex: index,
        yearLabel: album.yearLabel,
        songCount: album.songCount ?? null,
        publishTime: album.publishTime ?? '',
        isSaved: album.isSaved,
        picUrl,
        leadTrack,
        tracks: (album.tracks || []).map((track, trackIndex) => ({
          musicInfo: track,
          listIndex: trackIndex,
        })),
      }
    })
  }
  return (props.records ?? buildLibraryRecordGroups(props.tracks)).map((record): ShelfRecord => ({
    ...record,
    leadTrack: record.leadTrack ?? null,
    songCount: record.songCount ?? null,
    picUrl: '',
    isSaved: false,
    publishTime: '',
  }))
})

const sortedRecords = computed<ShelfRecord[]>(() => {
  const list = groupedRecords.value
  const mode = effectiveSortMode.value
  if (mode === 'title') return [...list].sort((a, b) => comparePinyin(a.title, b.title))
  if (mode === 'release') return [...list].sort(compareReleaseDesc)
  return sortLibraryRecordGroups(list as unknown as LibraryRecordGroup[], mode) as ShelfRecord[]
})
const activeRecord = computed<ShelfRecord | null>(() => sortedRecords.value[activeIndex.value] ?? null)

const activeRecordTrackCount = computed<number | null>(() => {
  const record = activeRecord.value
  if (!record) return null
  return resolveAlbumDisplayTrackCount(record.songCount, record.tracks.length)
})

interface ShelfGeometry {
  spines: number[]
  baseLefts: number[]
  scale: number
  openSlotW: number
}

const shelfGeometry = computed<ShelfGeometry>(() => {
  const list = sortedRecords.value
  const scale = shelfScale.value
  const spines = list.map(record => spineDesignWidth(record.key) * scale)
  const baseLefts = new Array<number>(spines.length)
  const gap = RECORD_GAP * scale
  let x = 0
  for (let i = 0; i < spines.length; i++) {
    baseLefts[i] = x
    x += spines[i] + gap
  }
  return {
    spines,
    baseLefts,
    scale,
    openSlotW: OPEN_SLOT_W * scale,
  }
})

const getResolvedTone = (record: ShelfRecord): CoverTone | undefined => {
  const tone = recordTones[record.key]
  if (tone?.sourceUrl) return tone
  const cachedUrl = record.picUrl || coverUrls[record.key] || (record.leadTrack ? getCachedTrackPicUrl(record.leadTrack) : '')
  return getCachedCoverTone(cachedUrl) ?? undefined
}

interface VisibleShelfItem {
  index: number
  record: ShelfRecord
}

interface VisibleShelfSlot extends VisibleShelfItem {
  palette: RecordPalette
  isLight: boolean
  spineThumbUrl: string
  openCoverUrl: string
  trackCount: number | null
}

const visibleWindow = computed<VisibleShelfItem[]>(() => {
  const list = sortedRecords.value
  if (!list.length) return []
  const scale = shelfScale.value
  const anchor = clamp(windowAnchor.value, 0, list.length - 1)
  const minStep = Math.max(1, (SPINE_BASE_W + RECORD_GAP) * scale)
  const reach = Math.ceil((stageWidth.value / 2 + SHELF_OVERSCAN) / minStep) + WINDOW_BUFFER
  const start = Math.max(0, anchor - reach)
  const end = Math.min(list.length - 1, anchor + reach)
  const items: VisibleShelfItem[] = []
  for (let i = start; i <= end; i++) {
    items.push({ index: i, record: list[i] })
  }
  return items
})

const visibleSlots = computed<VisibleShelfSlot[]>(() => {
  const center = windowCenter.value
  return visibleWindow.value.map(({ index, record }: VisibleShelfItem): VisibleShelfSlot => {
    const rawUrl = coverUrls[record.key] || record.picUrl || (record.leadTrack ? getCachedTrackPicUrl(record.leadTrack) : '')
    const tone = getResolvedTone(record)
    const palette = toneToRecordPalette(tone, record.key)
    return {
      index,
      record,
      palette,
      isLight: tone?.isLightCard ?? (palette.fg === '#111115'),
      spineThumbUrl: rawUrl ? toThumbPicUrl(rawUrl, 90) : '',
      openCoverUrl: rawUrl && Math.abs(index - center) <= 2 ? toThumbPicUrl(rawUrl, 500) : '',
      trackCount: resolveAlbumDisplayTrackCount(record.songCount, record.tracks.length),
    }
  })
})

const isShelfStill = computed(() => !isShelfDragging.value && !isScrubbing.value && !isShelfAnimating.value)

// YesPlayMusic RecordShelf entrance wave: cards fan out from the center slot with a
// per-distance stagger of min(|index - center| * 25, 400)ms, 360ms easeOutCubic.
const ENTRANCE_STAGGER_MS = 25
const ENTRANCE_STAGGER_MAX_MS = 400
const ENTRANCE_DURATION_MS = 360
const ENTRANCE_CLEANUP_PAD_MS = 60
const entranceKeys = shallowRef<Set<string>>(new Set())
const entranceCenter = ref(0)
let entranceTimer: ReturnType<typeof setTimeout> | null = null

const clearEntranceWave = () => {
  if (entranceTimer) {
    clearTimeout(entranceTimer)
    entranceTimer = null
  }
  if (entranceKeys.value.size) entranceKeys.value = new Set()
}

const getEntranceDelay = (index: number, center: number): number =>
  Math.min(Math.abs(index - center) * ENTRANCE_STAGGER_MS, ENTRANCE_STAGGER_MAX_MS)

const triggerEntranceWave = () => {
  clearEntranceWave()
  if (!props.active || !sortedRecords.value.length || !isMotionEnabled()) return
  entranceCenter.value = windowCenter.value
  const center = entranceCenter.value
  const keys = new Set<string>()
  let maxDelay = 0
  for (const slot of visibleSlots.value) {
    const delay = getEntranceDelay(slot.index, center)
    if (delay > maxDelay) maxDelay = delay
    keys.add(slot.record.key)
  }
  if (!keys.size) return
  entranceKeys.value = keys
  entranceTimer = setTimeout(() => {
    entranceTimer = null
    entranceKeys.value = new Set()
  }, ENTRANCE_DURATION_MS + maxDelay + ENTRANCE_CLEANUP_PAD_MS)
}

const isSlotEntering = (key: string): boolean => entranceKeys.value.has(key)

interface EntranceSlot {
  index: number
  record: { key: string }
}

const getEntranceStyle = (slot: EntranceSlot): Record<string, string> | undefined => {
  if (!entranceKeys.value.has(slot.record.key)) return undefined
  const delay = getEntranceDelay(slot.index, entranceCenter.value)
  return { '--entrance-delay': `${delay}ms` }
}

const timelineHoverLabel = computed(() => {
  const ratio = timelineHoverRatio.value
  const list = sortedRecords.value
  if (ratio == null || list.length <= 1) return ''
  const idx = Math.max(0, Math.min(list.length - 1, Math.round(ratio * (list.length - 1))))
  const rec = list[idx]
  if (!rec) return ''
  const mode = effectiveSortMode.value
  if (mode === 'title' && rec.title) return rec.title.slice(0, 14)
  if (mode === 'artist' && rec.artist) return rec.artist.slice(0, 14)
  if (mode === 'release') return rec.yearLabel ?? (rec.title ? rec.title.slice(0, 14) : `#${idx + 1}`)
  return rec.yearLabel ? rec.yearLabel : `#${idx + 1}`
})

const getTimelineTickLabel = (rec: ShelfRecord, idx: number, mode: ShelfSortMode): string => {
  if (mode === 'title' && rec.title) return getSortInitial(rec.title)
  if (mode === 'artist' && rec.artist) return rec.artist.slice(0, 1).toUpperCase()
  if (mode === 'release') return rec.yearLabel ?? `#${idx + 1}`
  if (rec.yearLabel) return rec.yearLabel
  return `#${idx + 1}`
}

const timelineMarkers = computed(() => {
  const list = sortedRecords.value
  if (!list.length) return []
  const mode = effectiveSortMode.value
  if (list.length === 1) {
    return [{ key: 'single', label: getTimelineTickLabel(list[0], 0, mode), percent: 0 }]
  }
  const slots = Math.min(7, list.length)
  const out: Array<{ key: string, label: string, percent: number }> = []
  for (let i = 0; i < slots; i++) {
    const ratio = i / (slots - 1)
    const idx = Math.min(list.length - 1, Math.round(ratio * (list.length - 1)))
    const rec = list[idx]
    out.push({
      key: `${i}:${idx}`,
      label: getTimelineTickLabel(rec, idx, mode),
      percent: Number((ratio * 100).toFixed(2)),
    })
  }
  return out
})

const buildShelfFrame = (pos: number) => {
  const { spines, baseLefts, scale, openSlotW } = shelfGeometry.value
  const count = spines.length
  const affected: Array<[number, number]> = []
  const floorPos = Math.floor(pos)
  for (let i = floorPos - 1; i <= floorPos + 2; i++) {
    if (i < 0 || i >= count) continue
    const open = shelfOpenAt(i, pos)
    if (open > 0) affected.push([i, (openSlotW - spines[i]) * open])
  }
  const extraAt = (index: number): number => {
    for (let k = 0; k < affected.length; k++) {
      if (affected[k][0] === index) return affected[k][1]
    }
    return 0
  }
  const extraBefore = (index: number): number => {
    let sum = 0
    for (let k = 0; k < affected.length; k++) {
      if (affected[k][0] < index) sum += affected[k][1]
    }
    return sum
  }
  const widthAt = (index: number): number => spines[index] + extraAt(index)
  const leftAt = (index: number): number => baseLefts[index] + extraBefore(index)
  const centerAt = (index: number): number => leftAt(index) + widthAt(index) / 2

  let shift = 0
  if (count === 1) {
    // Allow dragging a little past both ends, extrapolating from the outermost slot.
    shift = stageWidth.value / 2 - (centerAt(0) + pos * 48 * scale)
  } else if (count > 1) {
    const lo = clamp(Math.floor(pos), 0, count - 2)
    const a = centerAt(lo)
    const b = centerAt(lo + 1)
    const anchor = a + (b - a) * (pos - lo)
    shift = stageWidth.value / 2 - anchor
  }
  return { shift, widthAt, leftAt, scale }
}

interface ShelfFrame {
  shift: number
  widthAt: (index: number) => number
  leftAt: (index: number) => number
  scale: number
}

const computeItemShell = (index: number, pos: number, frame: ShelfFrame) => {
  const open = shelfOpenAt(index, pos)
  const inset = OPEN_CARD_INSET * frame.scale * open
  const slotLeft = frame.shift + frame.leftAt(index)
  const slotWidth = frame.widthAt(index)
  const height = (ITEM_BASE_H + ITEM_OPEN_EXTRA_H * open) * frame.scale
  return {
    open,
    transform: `translate3d(${(slotLeft + inset).toFixed(2)}px, 0, 0)`,
    width: `${Math.max(slotWidth - inset * 2, 1).toFixed(2)}px`,
    height: `${height.toFixed(2)}px`,
    zIndex: open > 0.01 ? Math.round(10 + open * 20) : 1,
  }
}

const invalidatePaintCaches = () => {
  itemPaintCache.clear()
  lastTickScale.fill(-1)
  lastTickOpacity.fill(-1)
  forceFullPaint = true
}

const paintTimelineTicks = (pos: number, hoverRatio: number | null) => {
  const len = sortedRecords.value.length
  const ratio = len <= 1 ? 0 : Math.max(0, Math.min(1, pos / (len - 1)))
  const caretEl = caretRef.value
  if (caretEl) {
    const x = ratio * ticksTrackWidth
    caretEl.style.transform = `translate3d(${(x - 4).toFixed(1)}px, 0, 0)`
  }

  const activeTickPos = ratio * (TICK_COUNT - 1)
  const hoverTickPos = hoverRatio != null ? hoverRatio * (TICK_COUNT - 1) : null
  const els = tickRefs.value
  for (let idx = 0; idx < els.length; idx++) {
    const el = els[idx]
    if (!el) continue
    const dist = Math.abs(idx - activeTickPos)
    const wave = Math.exp(-(dist * dist) / 14)
    let scaleY = 0.25 + wave * 0.75
    let opacity = dist < 0.65 ? 1 : 0.28 + wave * 0.42
    if (hoverTickPos != null) {
      const hDist = Math.abs(idx - hoverTickPos)
      const hWave = Math.exp(-(hDist * hDist) / 11)
      scaleY = Math.max(scaleY, 0.25 + hWave * 0.75)
      opacity = Math.max(opacity, hDist < 0.65 ? 0.72 : 0.28 + hWave * 0.34)
    }
    if (Math.abs(scaleY - lastTickScale[idx]) > 0.004) {
      lastTickScale[idx] = scaleY
      el.style.transform = `scale3d(${dist < 0.55 ? '1.3' : '1'}, ${scaleY.toFixed(3)}, 1)`
    }
    if (Math.abs(opacity - lastTickOpacity[idx]) > 0.004) {
      lastTickOpacity[idx] = opacity
      el.style.opacity = opacity.toFixed(2)
    }
  }
}

const paintShelfMotion = (pos: number) => {
  currentShelfPos = pos
  if (!props.active) return
  const geo = shelfGeometry.value
  const count = geo.spines.length
  if (count) {
    const nextCenter = clamp(Math.round(pos), 0, count - 1)
    if (nextCenter !== windowCenter.value) windowCenter.value = nextCenter
    if (Math.abs(nextCenter - windowAnchor.value) >= WINDOW_STRIDE) {
      windowAnchor.value = nextCenter
    }
  }

  const frame = buildShelfFrame(pos)
  const scale = geo.scale
  const win = visibleWindow.value
  const fullPaint = forceFullPaint
  for (let k = 0; k < win.length; k++) {
    const slot = win[k]
    const key = slot.record.key
    const open = shelfOpenAt(slot.index, pos)
    const shell = computeItemShell(slot.index, pos, frame)

    const itemEl = itemElMap.get(key)
    if (!itemEl) continue
    // Transform is GPU-only: always update so scrolling stays glued to the spring.
    itemEl.style.transform = shell.transform

    const prev = itemPaintCache.get(key)
    // Stationary closed spines (~85% of the window): skip every layout/paint DOM write.
    if (!fullPaint && prev?.closed === '1' && open < 0.005) continue

    const closed = open < 0.005 ? '1' : ''
    const zIndex = String(shell.zIndex)
    if (prev?.width !== shell.width) itemEl.style.width = shell.width
    if (prev?.height !== shell.height) itemEl.style.height = shell.height
    if (prev?.zIndex !== zIndex) itemEl.style.zIndex = zIndex
    if (prev?.closed !== closed) {
      if (closed) itemEl.setAttribute('data-closed', closed)
      else itemEl.removeAttribute('data-closed')
    }

    const cardRadius = `${((8 + 10 * open) * scale).toFixed(2)}px`
    const cardEl = cardElMap.get(key)
    if (cardEl && prev?.cardRadius !== cardRadius) {
      cardEl.style.borderRadius = cardRadius
    }

    const shadowEl = shadowElMap.get(key)
    if (shadowEl) {
      if (prev?.cardRadius !== cardRadius) shadowEl.style.borderRadius = cardRadius
      shadowEl.style.opacity = open > 0.01 ? open.toFixed(3) : '0'
    }

    const spineEl = spineLayerElMap.get(key)
    if (spineEl) {
      const spineOpacity = clamp(1 - open / 0.6, 0, 1)
      spineEl.style.opacity = spineOpacity.toFixed(3)
      spineEl.style.visibility = spineOpacity <= 0.01 ? 'hidden' : 'visible'
    }

    const openEl = openLayerElMap.get(key)
    if (openEl) {
      const openOpacity = clamp((open - 0.4) / 0.6, 0, 1)
      openEl.style.opacity = openOpacity.toFixed(3)
      openEl.style.visibility = openOpacity <= 0.01 ? 'hidden' : 'visible'
      openEl.style.pointerEvents = open > 0.5 ? 'auto' : 'none'
    }

    itemPaintCache.set(key, {
      closed,
      open,
      width: shell.width,
      height: shell.height,
      zIndex,
      cardRadius,
    })
  }
  forceFullPaint = false

  if (isShelfAnimating.value && !shelfSpring.animating) {
    isShelfAnimating.value = false
  }

  paintTimelineTicks(pos, timelineHoverRatio.value)
}

const shelfSpring = createScalarSpring(0, paintShelfMotion, {
  ...SPRING_PRESETS.shelf,
  precision: 0.0005,
  velocityPrecision: 0.005,
})

const getSpineWidth = (key: string): number => spineDesignWidth(key) * shelfScale.value

const PREFETCH_RADIUS = 8
const TONE_PREFETCH_DELAY = 80
let tonePrefetchTimer: ReturnType<typeof setTimeout> | null = null

const pendingCoverUpdates = new Map<string, string>()
const pendingToneUpdates = new Map<string, CoverTone>()
let mediaFlushRaf = 0

const flushPendingMedia = () => {
  mediaFlushRaf = 0
  if (isDisposed) return
  if (pendingCoverUpdates.size) {
    for (const [key, url] of pendingCoverUpdates) coverUrls[key] = url
    pendingCoverUpdates.clear()
  }
  if (pendingToneUpdates.size) {
    for (const [key, tone] of pendingToneUpdates) recordTones[key] = tone
    pendingToneUpdates.clear()
  }
}

const queueMediaUpdate = (key: string, url?: string, tone?: CoverTone | null) => {
  if (isDisposed) return
  if (url) pendingCoverUpdates.set(key, url)
  if (tone) pendingToneUpdates.set(key, tone)
  if (mediaFlushRaf) return
  mediaFlushRaf = requestAnimationFrame(flushPendingMedia)
}

const cancelPendingMediaFlush = () => {
  if (mediaFlushRaf) {
    cancelAnimationFrame(mediaFlushRaf)
    mediaFlushRaf = 0
  }
  pendingCoverUpdates.clear()
  pendingToneUpdates.clear()
}

const canResolveTone = (): boolean => (
  !isDisposed && props.active && !isShelfDragging.value && !isScrubbing.value && !isShelfAnimating.value
)

const cancelTonePrefetch = () => {
  if (tonePrefetchTimer != null) {
    clearTimeout(tonePrefetchTimer)
    tonePrefetchTimer = null
  }
}

// Heavy network + canvas pixel scan: only runs once scrolling/scrubbing/settling has stopped.
const resolveVisibleTones = () => {
  tonePrefetchTimer = null
  if (!canResolveTone()) return
  const center = windowCenter.value
  const candidates = visibleWindow.value
    .filter(({ index }: VisibleShelfItem) => Math.abs(index - center) <= PREFETCH_RADIUS)
    .sort((a: VisibleShelfItem, b: VisibleShelfItem) => Math.abs(a.index - center) - Math.abs(b.index - center))
  for (const { index, record } of candidates) {
    if (resolvingKeys.has(record.key) || recordTones[record.key]?.sourceUrl) continue
    const attemptSignature = `${record.picUrl}|${record.leadTrack?.id ?? ''}`
    if (toneAttemptSignatures.get(record.key) === attemptSignature) continue
    toneAttemptSignatures.set(record.key, attemptSignature)
    resolvingKeys.add(record.key)
    const targetKey = record.key
    const targetPicUrl = record.picUrl
    const targetTrack = record.leadTrack
    const currentListId = props.listId
    const priority: 'high' | 'normal' = Math.abs(index - center) <= 2 ? 'high' : 'normal'
    // Explicitly saved albums can have a cover URL but no liked lead track.
    const task: Promise<{ url: string, tone: CoverTone | null }> = targetPicUrl
      ? resolveCoverTone(targetPicUrl, undefined, { priority }).then(tone => ({
        url: targetPicUrl,
        tone: tone.sourceUrl ? tone : null,
      }))
      : targetTrack
        ? resolveRecordTone(targetTrack, currentListId)
        : Promise.resolve<{ url: string, tone: CoverTone | null }>({ url: '', tone: null })
    void task
      .then(({ url, tone }) => {
        if (isDisposed) return
        queueMediaUpdate(targetKey, url, tone)
      })
      .catch(() => {})
      .finally(() => {
        resolvingKeys.delete(targetKey)
      })
  }
}

const scheduleTonePrefetch = (immediate = false) => {
  cancelTonePrefetch()
  if (!canResolveTone()) return
  if (immediate) {
    resolveVisibleTones()
    return
  }
  tonePrefetchTimer = setTimeout(resolveVisibleTones, TONE_PREFETCH_DELAY)
}

const prefetchVisibleCovers = () => {
  const center = windowCenter.value
  let needsResolve = false
  for (const { index, record } of visibleWindow.value) {
    if (Math.abs(index - center) > PREFETCH_RADIUS) continue
    const cachedUrl = record.picUrl || (record.leadTrack ? getCachedTrackPicUrl(record.leadTrack) : '')
    if (cachedUrl && !coverUrls[record.key]) coverUrls[record.key] = cachedUrl
    if (cachedUrl && !recordTones[record.key]?.sourceUrl) {
      const cachedTone = getCachedCoverTone(cachedUrl)
      if (cachedTone) recordTones[record.key] = cachedTone
    }
    if (!recordTones[record.key]?.sourceUrl) needsResolve = true
  }
  if (needsResolve) scheduleTonePrefetch(isShelfStill.value)
}

watch([() => props.active, isShelfDragging, isScrubbing, isShelfAnimating], () => {
  if (canResolveTone()) scheduleTonePrefetch()
  else cancelTonePrefetch()
})

watch(timelineHoverRatio, (nextHover) => {
  paintTimelineTicks(currentShelfPos, nextHover)
})

watch([visibleWindow, windowCenter], prefetchVisibleCovers, { immediate: true })

watch([visibleWindow, shelfScale, stageWidth], ([, nextScale, nextWidth], [, prevScale, prevWidth]) => {
  if (nextScale !== prevScale || nextWidth !== prevWidth) invalidatePaintCaches()
  paintShelfMotion(currentShelfPos)
}, { flush: 'post' })

watch(sortedRecords, (next) => {
  showTracksDrawer.value = false
  invalidatePaintCaches()
  if (!next.length) {
    activeIndex.value = 0
    windowAnchor.value = 0
    windowCenter.value = 0
    shelfSpring.set(0)
    void nextTick(() => { paintShelfMotion(currentShelfPos) })
    return
  }
  const playingId = playMusicInfo.musicInfo?.id
  if (playMusicInfo.listId === props.listId && playingId) {
    const found = next.findIndex(r => r.tracks.some(tr => tr.musicInfo.id === playingId))
    if (found >= 0) {
      activeIndex.value = found
      windowAnchor.value = found
      windowCenter.value = found
      shelfSpring.set(found)
      void nextTick(() => { paintShelfMotion(currentShelfPos) })
      return
    }
  }
  if (activeIndex.value >= next.length) {
    activeIndex.value = next.length - 1
  }
  windowAnchor.value = activeIndex.value
  windowCenter.value = activeIndex.value
  shelfSpring.set(activeIndex.value)
  void nextTick(() => { paintShelfMotion(currentShelfPos) })
}, { immediate: true })

watch(() => props.listId, () => {
  showTracksDrawer.value = false
  showMoreLists.value = false
  invalidatePaintCaches()
})

watch(() => sortedRecords.value.length, (nextLen, prevLen) => {
  if (nextLen > 0 && !prevLen && props.active) {
    void nextTick(() => { triggerEntranceWave() })
  }
})

const queueVisibleMissingAlbumCounts = () => {
  if (!props.active || props.albums === undefined) return
  const center = windowCenter.value
  const nearby = [...visibleWindow.value]
    .sort((a, b) => Math.abs(b.index - center) - Math.abs(a.index - center))
  for (const { record } of nearby) {
    if (!record.isSaved) continue
    queueAlbumCountEnrichment({
      id: record.key,
      source: record.source,
      albumId: record.albumId,
      songCount: record.songCount,
    }, { prioritize: true })
  }
}

const queueAllMissingAlbumCounts = () => {
  if (!props.active || props.albums === undefined) return
  queueVisibleMissingAlbumCounts()
  for (const album of props.albums) {
    if (!album.isSaved) continue
    queueAlbumCountEnrichment(album)
  }
}

watch(
  [() => props.active, () => props.albums],
  ([active]) => {
    if (!active || props.albums === undefined) return
    queueAllMissingAlbumCounts()
  },
  { immediate: true },
)

watch(
  [() => props.active, windowCenter],
  ([active]) => {
    if (!active || props.albums === undefined) return
    queueVisibleMissingAlbumCounts()
  },
  { immediate: true },
)

const selectIndex = (idx: number, velocity?: number) => {
  clearEntranceWave()
  const max = Math.max(0, sortedRecords.value.length - 1)
  const clamped = Math.max(0, Math.min(max, idx))
  activeIndex.value = clamped
  showTracksDrawer.value = false
  isShelfAnimating.value = true
  shelfSpring.to(clamped, velocity)
  if (!shelfSpring.animating) isShelfAnimating.value = false
}

const isTrackPlaying = (track: LX.Music.MusicInfo): boolean => {
  return playMusicInfo.listId === props.listId && playMusicInfo.musicInfo?.id === track.id
}

const isRecordPlaying = (record: ShelfRecord): boolean => {
  const playing = playMusicInfo.musicInfo
  if (!playing) return false
  if (props.albums !== undefined && record.albumId && record.source !== 'local') {
    if (playMusicInfo.listId === LIST_IDS.TEMP && tempListMeta.id === `${record.source}__album__${record.albumId}`) {
      return true
    }
  }
  if (playMusicInfo.listId !== props.listId) return false
  return record.tracks.some(item => item.musicInfo.id === playing.id)
}

const handlePlayRecord = (record: ShelfRecord) => {
  if (isRecordPlaying(record)) {
    togglePlay()
    return
  }
  if (props.albums !== undefined && record.albumId && record.source !== 'local') {
    void playAlbumDetail(record.albumId, record.source as LX.OnlineSource)
    return
  }
  if (record.tracks.length) {
    playList(props.listId || LIST_IDS.LOVE, record.firstIndex)
  }
}

const handlePlaySingleTrack = (listIndex: number, track: LX.Music.MusicInfo) => {
  if (isTrackPlaying(track)) {
    togglePlay()
    return
  }
  const targetListId = props.listId || LIST_IDS.LOVE
  if (props.albums !== undefined) {
    // Album entries only carry liked tracks; map back to their real playlist position.
    const foundIndex = props.tracks.findIndex(item => item.id === track.id)
    if (foundIndex >= 0) {
      playList(targetListId, foundIndex)
      return
    }
  }
  playList(targetListId, listIndex)
}

const handlePlayNext = (track: LX.Music.MusicInfo) => {
  addTempPlayList([{ listId: props.listId || LIST_IDS.LOVE, musicInfo: track }])
}

const canOpenRecord = (record: ShelfRecord | null | undefined): boolean => {
  if (!record) return false
  if (props.albums !== undefined) return Boolean(record.albumId ?? record.title?.trim())
  const leadTrack = record.leadTrack
  return !!leadTrack && canOpenAlbum(leadTrack)
}

const handleOpenAlbum = (record: ShelfRecord) => {
  if (props.albums !== undefined) {
    const albumName = (record.title ?? '').trim()
    if (!record.albumId && !albumName) return
    const picUrl = /^https?:\/\//.test(record.picUrl) ? record.picUrl : ''
    void router.push({
      path: '/album/detail',
      query: {
        source: record.source,
        ...(record.albumId ? { id: record.albumId } : {}),
        ...(albumName ? { name: albumName } : {}),
        ...(record.artist ? { singer: record.artist } : {}),
        ...(picUrl ? { picUrl } : {}),
        fromName: route.name as string,
      },
    })
    return
  }
  const leadTrack = record.leadTrack
  if (leadTrack && canOpenAlbum(leadTrack)) toAlbum(leadTrack)
}

const openActiveAlbum = () => {
  const rec = activeRecord.value
  if (!rec) return
  showTracksDrawer.value = false
  handleOpenAlbum(rec)
}

const handlePlayActiveAlbum = () => {
  const rec = activeRecord.value
  if (!rec) return
  showTracksDrawer.value = false
  handlePlayRecord(rec)
}

const findSavedAlbumId = (record: ShelfRecord): string => {
  const normalizedTitle = record.title.trim().toLowerCase()
  const found = savedAlbums.value.find(item => {
    if (item.source !== record.source) return false
    if (record.albumId && item.albumId === record.albumId) return true
    return normalizedTitle !== '' && item.name.trim().toLowerCase() === normalizedTitle
  })
  if (found) return found.id
  return record.isSaved ? record.key : ''
}

const isAlbumRecordSaved = (record: ShelfRecord | null | undefined): boolean => {
  if (!record) return false
  return findSavedAlbumId(record) !== ''
}

const handleToggleAlbumSaved = async(record: ShelfRecord): Promise<void> => {
  const savedId = findSavedAlbumId(record)
  if (savedId) {
    await removeLibraryAlbum(savedId)
    return
  }
  await toggleLibraryAlbum({
    id: record.key,
    source: record.source,
    albumId: record.albumId ?? '',
    name: record.title,
    artist: record.artist === 'Unknown Artist' ? '' : record.artist,
    picUrl: record.picUrl || null,
    publishTime: record.publishTime || null,
    songCount: record.songCount ?? null,
    addedAt: Date.now(),
  })
}

const handleToggleActiveAlbumSaved = () => {
  const rec = activeRecord.value
  if (!rec) return
  void handleToggleAlbumSaved(rec).catch(() => {})
}

const handleOpenLayerClick = (slot: { index: number, record: ShelfRecord }) => {
  if (performance.now() < suppressShelfClickUntil) return
  if (slot.index !== activeIndex.value) {
    selectIndex(slot.index)
    return
  }
  handleOpenAlbum(slot.record)
}

const handleItemClick = (slot: { index: number, record: ShelfRecord }) => {
  if (performance.now() < suppressShelfClickUntil) return
  if (slot.index === activeIndex.value) return
  selectIndex(slot.index)
}

const toggleTracksDrawer = (slot: { index: number, record: ShelfRecord }) => {
  if (slot.index !== activeIndex.value) {
    selectIndex(slot.index)
    showTracksDrawer.value = true
    return
  }
  showTracksDrawer.value = !showTracksDrawer.value
}

const handlePickExtraList = (id: string) => {
  showMoreLists.value = false
  emit('select-list', id)
}

const getTimelineRatioFromClientX = (clientX: number): number | null => {
  const el = timelineRef.value
  if (!el) return null
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return null
  return Math.max(0, Math.min(1, (clientX - rect.left) / rect.width))
}

const scrubFromClientX = (clientX: number) => {
  const total = sortedRecords.value.length
  const ratio = getTimelineRatioFromClientX(clientX)
  if (ratio == null || total <= 1) return
  timelineHoverRatio.value = ratio
  shelfSpring.set(ratio * (total - 1))
  if (showTracksDrawer.value) showTracksDrawer.value = false
}

const handleTimelinePointerDown = (event: PointerEvent) => {
  isScrubbing.value = true
  ;(event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId)
  scrubFromClientX(event.clientX)
}

const handleTimelinePointerMove = (event: PointerEvent) => {
  const ratio = getTimelineRatioFromClientX(event.clientX)
  if (ratio != null) timelineHoverRatio.value = ratio
  if (!isScrubbing.value) return
  scrubFromClientX(event.clientX)
}

const handleTimelinePointerUp = (event: PointerEvent) => {
  if (!isScrubbing.value) return
  isScrubbing.value = false
  ;(event.currentTarget as HTMLElement | null)?.releasePointerCapture?.(event.pointerId)
  const total = sortedRecords.value.length
  if (total) {
    selectIndex(Math.max(0, Math.min(total - 1, Math.round(currentShelfPos))))
  }
}

const handleTimelinePointerLeave = () => {
  if (!isScrubbing.value) timelineHoverRatio.value = null
}

const setupShelfDrag = (el: HTMLElement | null) => {
  disposeShelfDrag?.()
  disposeShelfDrag = null
  if (!el) return
  let dragOriginPos = 0
  let moved = false
  disposeShelfDrag = bindDrag(el, {
    axis: 'x',
    deferCapture: true,
    dragThreshold: 5,
    focusOnStart: false,
    ignoreSelector: '[data-no-drag]',
    enabled: () => sortedRecords.value.length > 1 && !showTracksDrawer.value,
    start() {
      clearEntranceWave()
      shelfSpring.stop()
      dragOriginPos = currentShelfPos
      moved = false
      isShelfDragging.value = true
    },
    move(_, { dx }) {
      if (Math.abs(dx) > 0) moved = true
      if (!moved) return
      const dragPx = Math.max(64, DRAG_PX_DESIGN * shelfScale.value)
      const max = Math.max(0, sortedRecords.value.length - 1)
      const raw = dragOriginPos - dx / dragPx
      // Rubber-band smoothly past both ends [0, max], asymptotically bounded by ±0.4 slot.
      const bounded = rubberBand(raw, 0, max, 0.4, 0.55)
      shelfSpring.set(bounded)
    },
    end(_, info) {
      isShelfDragging.value = false
      if (!moved) return
      suppressShelfClickUntil = performance.now() + 80
      const dragPx = Math.max(64, DRAG_PX_DESIGN * shelfScale.value)
      const max = Math.max(0, sortedRecords.value.length - 1)
      const projected = currentShelfPos - (info.vx / dragPx) * 0.15
      const target = Math.max(0, Math.min(max, Math.round(projected)))
      selectIndex(target, -info.vx / dragPx)
    },
  })
}

const WHEEL_STEP_THRESHOLD = 42
const WHEEL_IDLE_RESET = 140
let wheelAccum = 0
let wheelIdleTimer: ReturnType<typeof setTimeout> | null = null

const resetWheelIdle = () => {
  if (wheelIdleTimer != null) clearTimeout(wheelIdleTimer)
  wheelIdleTimer = setTimeout(() => {
    wheelIdleTimer = null
    wheelAccum = 0
  }, WHEEL_IDLE_RESET)
}

const cancelWheelIdle = () => {
  if (wheelIdleTimer != null) {
    clearTimeout(wheelIdleTimer)
    wheelIdleTimer = null
  }
  wheelAccum = 0
}

const handleWheel = (rawEvent: Event) => {
  const event = rawEvent as WheelEvent
  if (showTracksDrawer.value && (event.target as Element | null)?.closest?.('[data-tracks-scroll]')) {
    return
  }
  event.preventDefault()
  clearEntranceWave()
  const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY
  if (Math.abs(delta) <= 4) return
  // Discrete mouse wheel notches step immediately with zero dropped ticks.
  if (Math.abs(delta) >= 40) {
    wheelAccum = 0
    resetWheelIdle()
    selectIndex(activeIndex.value + Math.sign(delta))
    return
  }
  // Fine trackpad deltas accumulate until a full record step is earned.
  wheelAccum += delta
  resetWheelIdle()
  if (Math.abs(wheelAccum) < WHEEL_STEP_THRESHOLD) return
  const dir = Math.sign(wheelAccum)
  wheelAccum = 0
  selectIndex(activeIndex.value + dir)
}

const handleKeydown = (event: KeyboardEvent) => {
  if (event.key === 'ArrowRight') {
    event.preventDefault()
    selectIndex(activeIndex.value + 1)
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    selectIndex(activeIndex.value - 1)
  } else if (event.key === ' ') {
    const rec = activeRecord.value
    if (rec) {
      event.preventDefault()
      handlePlayRecord(rec)
    }
  } else if (event.key === 'Enter') {
    const target = event.target as HTMLElement | null
    if (target && target !== rootRef.value && /^(BUTTON|A|INPUT|SELECT|TEXTAREA)$/.test(target.tagName)) return
    const rec = activeRecord.value
    if (rec) {
      event.preventDefault()
      handleOpenAlbum(rec)
    }
  } else if (event.key === 'Escape') {
    showTracksDrawer.value = false
    showMoreLists.value = false
  }
}

const handleDocClick = () => {
  showTracksDrawer.value = false
  showMoreLists.value = false
}

let stageObserver: ResizeObserver | null = null
let ticksObserver: ResizeObserver | null = null

const syncStageMetrics = (width?: number, height?: number) => {
  const el = stageRef.value
  const nextWidth = width ?? el?.clientWidth ?? 0
  const nextHeight = height ?? el?.clientHeight ?? 0
  if (nextWidth > 0) stageWidth.value = nextWidth
  if (nextHeight > 0) stageHeight.value = nextHeight
  const trackEl = ticksTrackRef.value
  if (trackEl && (ticksTrackWidth === 0 || !ticksObserver)) ticksTrackWidth = trackEl.clientWidth
}

watch(stageRef, (el) => {
  stageObserver?.disconnect()
  stageObserver = null
  setupShelfDrag(el)
  if (!el) return
  syncStageMetrics()
  if (typeof ResizeObserver !== 'undefined') {
    stageObserver = new ResizeObserver((entries) => {
      if (!props.active) return
      const rect = entries[0]?.contentRect
      if (!rect) return
      syncStageMetrics(rect.width, rect.height)
    })
    stageObserver.observe(el)
  }
})

watch(ticksTrackRef, (el) => {
  ticksObserver?.disconnect()
  ticksObserver = null
  if (!el) {
    ticksTrackWidth = 0
    return
  }
  ticksTrackWidth = el.clientWidth
  paintTimelineTicks(currentShelfPos, timelineHoverRatio.value)
  if (typeof ResizeObserver !== 'undefined') {
    ticksObserver = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect
      if (!rect) return
      ticksTrackWidth = rect.width
      paintTimelineTicks(currentShelfPos, timelineHoverRatio.value)
    })
    ticksObserver.observe(el)
  }
})

const activateShelf = () => {
  showTracksDrawer.value = false
  showMoreLists.value = false
  syncStageMetrics()
  invalidatePaintCaches()
  paintShelfMotion(currentShelfPos)
  triggerEntranceWave()
  void nextTick(() => {
    paintShelfMotion(currentShelfPos)
  })
  syncLeftTabUnderline(false)
  syncSortUnderline(false)
}

watch(() => props.active, (active) => {
  if (active) activateShelf()
  else {
    clearEntranceWave()
    shelfSpring.stop()
    isShelfAnimating.value = false
    cancelTonePrefetch()
    cancelWheelIdle()
    showTracksDrawer.value = false
    showMoreLists.value = false
  }
}, { flush: 'post' })

const handleWindowResize = () => {
  if (!props.active) return
  syncStageMetrics()
}

onMounted(() => {
  document.addEventListener('click', handleDocClick)
  if (typeof ResizeObserver === 'undefined') {
    window.addEventListener('resize', handleWindowResize, { passive: true })
  }
  if (stageRef.value) setupShelfDrag(stageRef.value)
  syncStageMetrics()
  invalidatePaintCaches()
  if (props.active && sortedRecords.value.length) triggerEntranceWave()
  void nextTick(() => {
    paintShelfMotion(currentShelfPos)
  })
})

onBeforeUnmount(() => {
  isDisposed = true
  document.removeEventListener('click', handleDocClick)
  window.removeEventListener('resize', handleWindowResize)
  disposeShelfDrag?.()
  disposeShelfDrag = null
  clearEntranceWave()
  cancelTonePrefetch()
  cancelPendingMediaFlush()
  cancelWheelIdle()
  shelfSpring.destroy()
  stageObserver?.disconnect()
  stageObserver = null
  ticksObserver?.disconnect()
  ticksObserver = null
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.shelfRoot {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  padding: 6px 26px 108px;
  box-sizing: border-box;
  outline: none;
  overflow: hidden;
  user-select: none;
  contain: layout style paint;
}

.topBar {
  position: relative;
  z-index: 35;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 38px;
  padding-right: calc(var(--ym-lib-switch-w, 248px) + 12px);
}

.leftTabs {
  position: relative;
  display: flex;
  align-items: center;
  gap: 20px;
  min-width: 0;
  flex-wrap: wrap;
}

.leftTabUnderline {
  position: absolute;
  top: 0;
  left: 0;
  border-bottom: 2px solid var(--ym-ink);
  box-sizing: border-box;
  pointer-events: none;
  transition: none;
  .mixin-motion-crisp();
}

.listTab {
  position: relative;
  border: none;
  background: transparent;
  padding: 4px 0 6px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 16px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--ym-ink);
  }

  &.active {
    color: var(--ym-ink);
  }
}

.tabCount {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--ym-faint);
  .mixin-tabular-nums();
  transform: translateY(-4px);
}

.moreWrap {
  position: relative;
}

.moreDropdown {
  position: absolute;
  top: 34px;
  left: 0;
  min-width: 180px;
  max-height: 260px;
  overflow-y: auto;
  padding: 6px;
  border-radius: 14px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  z-index: 30;
  display: flex;
  flex-direction: column;
  gap: 2px;
  transform-origin: top left;
}

.moreEnterActive {
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);
}

.moreLeaveActive {
  .mixin-motion-crisp();
  pointer-events: none;
  transition:
    opacity var(--motion-dur-micro) var(--motion-ease-exit),
    transform var(--motion-dur-micro) var(--motion-ease-exit);
}

.moreEnterFrom,
.moreLeaveTo {
  opacity: 0;
  transform: translate3d(0, -4px, 0);
}

.moreItem {
  border: none;
  background: transparent;
  padding: 8px 10px;
  border-radius: 10px;
  color: var(--ym-ink);
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  .mixin-ellipsis-1();

  &:hover {
    background-color: var(--ym-glass-surface);
  }

  &.activeMore {
    background-color: var(--ym-glass-raised);
    font-weight: 600;
  }
}

.rightControls {
  flex: none;
  display: flex;
  align-items: center;
  gap: 16px;
}

.sortGroup {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 14px;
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
}

.leftTabUnderline.underlineAnimate,
.sortUnderline.underlineAnimate {
  transition:
    transform var(--motion-dur-glide) var(--motion-ease-glide),
    width var(--motion-dur-fast) var(--motion-ease-snappy),
    height var(--motion-dur-fast) var(--motion-ease-snappy);
}

.sortBtn {
  position: relative;
  border: none;
  background: transparent;
  padding: 6px 0;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ym-faint);
  cursor: pointer;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--ym-ink);
  }

  &.activeSort {
    color: var(--ym-ink);
  }
}

.stage {
  position: relative;
  z-index: 1;
  flex: 1 1 auto;
  min-height: 0;
  overflow-x: clip;
  overflow-y: visible;
  cursor: grab;
  touch-action: pan-y;

  &.stageDragging {
    cursor: grabbing;
  }
}

.shelfPlane {
  position: absolute;
  inset: 0;
}

.shelfSwitchEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.shelfSwitchLeaveActive {
  position: absolute !important;
  inset: 0;
  pointer-events: none;
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.shelfSwitchHidden {
  opacity: 0;
}

.shelfItem {
  position: absolute;
  left: 0;
  bottom: 0;
  cursor: pointer;

  &.active,
  &:hover {
    will-change: transform;
  }
}

// Promote visible items only while dragging, scrubbing, or spring-settling.
.shelfRoot:not([data-still='1']) .shelfItem {
  will-change: transform;
}

.shelfItemLift {
  width: 100%;
  height: 100%;
  .mixin-motion-crisp();
  transition: transform var(--motion-dur-fast) cubic-bezier(0.215, 0.61, 0.355, 1);
}

// YesPlayMusic RecordShelf entrance wave: fan out from the center slot with a
// per-distance stagger (see triggerEntranceWave) and easeOutCubic rise.
@keyframes shelfFanIn {
  from {
    opacity: 0;
    transform: translate3d(0, calc(24 * var(--shelf-unit, 1px)), 0);
  }
  to {
    opacity: 1;
    transform: translate3d(0, 0, 0);
  }
}

.shelfItemEntrance {
  position: relative;
  width: 100%;
  height: 100%;
  .mixin-motion-crisp();
}

.shelfItemEntering {
  will-change: transform, opacity;
  animation: shelfFanIn 360ms cubic-bezier(0.33, 1, 0.68, 1) var(--entrance-delay, 0ms) both;
}

:global(:root.disableAnimation) .shelfItemEntering,
:global(:root.disableAnimation) .primaryPlaySlot {
  animation: none;
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .shelfItemEntering,
  .primaryPlaySlot {
    animation: none;
    transition: none;
  }
}

// Stationary spine hover lift — YesPlayMusic's exact -10 design px, 220ms easeOutCubic.
.shelfRoot[data-still='1'] .shelfItem[data-closed='1']:hover .shelfItemLift {
  transform: translate3d(0, calc(-10 * var(--shelf-unit, 1px)), 0);
}

.cardShadow {
  position: absolute;
  inset: 2px 3px 0 3px;
  border-radius: calc(8 * var(--shelf-unit, 1px));
  box-shadow: 0 12px 26px -8px rgba(0, 0, 0, 0.18), 0 2px 8px -2px rgba(0, 0, 0, 0.08);
  opacity: 0;
  pointer-events: none;

  :global(html.theme-dark) & {
    box-shadow: 0 18px 36px -8px rgba(0, 0, 0, 0.54);
  }
}

.shelfCard {
  position: relative;
  width: 100%;
  height: 100%;
  border-radius: calc(8 * var(--shelf-unit, 1px));
  overflow: hidden;
  contain: layout style;
  backface-visibility: hidden;
  -webkit-backface-visibility: hidden;
}

.spineLayer {
  position: absolute;
  top: 0;
  left: 0;
  height: 100%;
  box-sizing: border-box;
  padding: calc(18 * var(--shelf-unit, 1px)) calc(6 * var(--shelf-unit, 1px)) calc(6 * var(--shelf-unit, 1px));
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  gap: calc(8 * var(--shelf-unit, 1px));
}

.spineText {
  flex: 1 1 auto;
  min-height: 0;
  writing-mode: vertical-rl;
  display: flex;
  align-items: center;
  gap: calc(10 * var(--shelf-unit, 1px));
  overflow: hidden;
  padding: calc(2 * var(--shelf-unit, 1px)) 0;
}

.spineTitle {
  font-size: calc(15 * var(--shelf-unit, 1px));
  line-height: 1.15;
  font-weight: 800;
  letter-spacing: -0.01em;
  max-height: 62%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.spineArtist {
  font-size: calc(11 * var(--shelf-unit, 1px));
  font-weight: 600;
  max-height: 34%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.spineThumb {
  flex: none;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: calc(4 * var(--shelf-unit, 1px));
  overflow: hidden;
  background-color: rgba(0, 0, 0, 0.22);
  display: flex;
  align-items: center;
  justify-content: center;
}

.spineThumbImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.openLayer {
  position: absolute;
  top: 0;
  left: 0;
  height: 100%;
  box-sizing: border-box;
  padding: calc(20 * var(--shelf-unit, 1px)) calc(20 * var(--shelf-unit, 1px)) 0;
  display: flex;
  flex-direction: column;
  gap: calc(10 * var(--shelf-unit, 1px));
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
}

.openCoverBox {
  position: relative;
  flex: none;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: calc(10 * var(--shelf-unit, 1px));
  overflow: hidden;
  background-color: rgba(0, 0, 0, 0.22);
  cursor: pointer;
}

.openCoverImg {
  position: relative;
  z-index: 1;
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.coverRevealEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
}

.coverRevealEnterFrom {
  opacity: 0;
}

.coverPlaceholder {
  position: absolute;
  inset: 0;
  z-index: 0;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0.5;
}

.openMeta {
  flex: 0 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: calc(6 * var(--shelf-unit, 1px));
}

.openTitle {
  margin: 0;
  font-size: calc(30 * var(--shelf-unit, 1px));
  line-height: 1.15;
  font-weight: 900;
  letter-spacing: -0.025em;
  .mixin-ellipsis-1();

  &.clickableTitle {
    cursor: pointer;

    &:hover {
      text-decoration: underline;
    }
  }
}

.openSub {
  margin: 0 0 0 calc(2 * var(--shelf-unit, 1px));
  display: flex;
  align-items: baseline;
  gap: calc(12 * var(--shelf-unit, 1px));
  min-width: 0;
  font-size: calc(13 * var(--shelf-unit, 1px));
  line-height: 1.3;
  font-weight: 600;
}

.openArtist {
  min-width: 0;
  .mixin-ellipsis-1();
}

.openMetaExtra {
  flex: none;
  opacity: 0.62;
}

.openActions {
  margin-top: calc(6 * var(--shelf-unit, 1px));
  display: flex;
  align-items: center;
  gap: calc(12 * var(--shelf-unit, 1px));
}

.primaryPlayBtn {
  width: calc(56 * var(--shelf-unit, 1px));
  height: calc(56 * var(--shelf-unit, 1px));
  border-radius: @radius-pill;
  border: none;
  padding: 0;
  margin: 0;
  line-height: 0;
  box-sizing: border-box;
  background-color: #ffffff;
  color: #101014;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  box-shadow: 0 6px 16px rgba(0, 0, 0, 0.24);
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition: transform var(--motion-dur-press) var(--motion-spring-30), opacity var(--motion-dur-fast-xs) ease;

  svg {
    display: block;
    flex: none;
  }

  &:hover {
    transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: var(--motion-ease-press-down), ease;
  }
}

.primaryPlayStage {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.primaryPlaySlot {
  position: absolute;
  inset: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transform: translate3d(0, 0, 0) scale3d(0.01, 0.01, 1);
  will-change: transform, opacity;
  .mixin-motion-crisp();
  transition:
    opacity 180ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 0.2, 1);

  &.primaryPlayVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  }
}

.primaryPlayOptical svg {
  transform: translateX(1px);
}

.moreActionBtn {
  width: calc(42 * var(--shelf-unit, 1px));
  height: calc(42 * var(--shelf-unit, 1px));
  border-radius: @radius-pill;
  border: none;
  color: inherit;
  background-color: rgba(128, 128, 128, 0.22);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition: background-color var(--motion-dur-fast-xs) ease, transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover,
  &.moreActionOpen {
    background-color: rgba(128, 128, 128, 0.36);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, var(--motion-ease-press-down);
  }
}

// Tracks drawer popover: sibling of the shelf plane so `.shelfCard { overflow: hidden }`
// can never clip it. Anchored to the centered open card.
.tracksPopover {
  position: absolute;
  left: 50%;
  bottom: calc(12 * var(--shelf-unit, 1px));
  transform: translateX(-50%);
  width: min(calc(380 * var(--shelf-unit, 1px)), calc(100% - 32px));
  max-height: clamp(150px, calc(240 * var(--shelf-unit, 1px)), 280px);
  border-radius: 14px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  color: var(--ym-ink);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  z-index: 60;
}

.tracksPopoverHead {
  flex: none;
  padding: 10px 12px 8px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  font-weight: 700;
  color: var(--ym-muted);
  border-bottom: 1px solid var(--ym-line);
}

.tracksPopoverAlbum {
  max-height: clamp(180px, calc(340 * var(--shelf-unit, 1px)), 380px);
}

.albumMenuHead {
  flex: none;
  padding: 10px 12px 8px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  border-bottom: 1px solid var(--ym-line);
}

.albumMenuTitle {
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.albumMenuArtist {
  font-size: 11px;
  color: var(--ym-faint);
  .mixin-ellipsis-1();
}

.albumMenuActions {
  flex: none;
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  border-bottom: 1px solid var(--ym-line);
}

.albumMenuBtn {
  width: 100%;
  border: none;
  background: transparent;
  padding: 8px 10px;
  border-radius: 10px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-ink);
  text-align: left;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) ease;

  svg {
    flex: none;
  }

  &:hover {
    background-color: var(--ym-glass-surface);
  }

  &.albumMenuBtnActive {
    color: var(--color-primary);
  }
}

.albumTracksLabel {
  flex: none;
  padding: 8px 12px 4px;
  font-size: 11px;
  font-weight: 700;
  color: var(--ym-faint);
}

.openAlbumBtn {
  border: none;
  background: var(--ym-glass-raised);
  color: var(--ym-ink);
  padding: 3px 9px;
  border-radius: @radius-pill;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}

.tracksScroll {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  padding: 4px;
}

.trackItem {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: 8px;
  cursor: pointer;
  transition: background-color 120ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);

    .trackQueueBtn {
      opacity: 1;
    }
  }

  &.trackPlaying {
    color: var(--color-primary);
  }
}

.trackNum {
  width: 18px;
  text-align: center;
  font-size: 11.5px;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.trackInfo {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.trackName {
  font-size: 12.5px;
  font-weight: 600;
  .mixin-ellipsis-1();
}

.trackArtist {
  font-size: 11px;
  color: var(--ym-faint);
  .mixin-ellipsis-1();
}

.trackQueueBtn {
  border: none;
  background: transparent;
  color: var(--ym-muted);
  width: 24px;
  height: 24px;
  border-radius: @radius-pill;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  cursor: pointer;

  &:hover {
    color: var(--ym-ink);
    background-color: var(--ym-glass-raised);
  }
}

.edgeFade {
  position: absolute;
  top: 0;
  bottom: 0;
  width: clamp(64px, 10vw, 120px);
  pointer-events: none;
  z-index: 40;
}

.edgeFadeLeft {
  left: 0;
  background: linear-gradient(to left, transparent 0%, var(--ym-ground) 100%);
}

.edgeFadeRight {
  right: 0;
  background: linear-gradient(to right, transparent 0%, var(--ym-ground) 100%);
}

:global(html.theme-has-bg) .edgeFade {
  display: none;
}

.emptyState {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--ym-faint);

  p {
    margin: 0;
    font-size: 15px;
  }

  .emptyTitle {
    font-size: 16px;
    font-weight: 600;
    color: var(--ym-muted);
  }
}

.emptyDiscoverBtn {
  margin-top: 4px;
  height: 36px;
  padding: 0 22px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
  transition: opacity var(--motion-dur-fast-xs) ease;

  &:hover {
    opacity: 0.9;
  }

  &:active {
    opacity: 0.8;
  }
}

.timelineSection {
  flex: none;
  padding: 6px 24px 0;
  cursor: ew-resize;
  touch-action: none;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);

  &.timelineHidden {
    opacity: 0;
    pointer-events: none;
  }
}

.ticksTrack {
  position: relative;
  height: 30px;
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  padding-top: 8px;
  box-sizing: border-box;
}

.hoverTickLabel {
  position: absolute;
  top: -16px;
  transform: translateX(-50%);
  padding: 2px 7px;
  border-radius: @radius-pill;
  background-color: var(--ym-floating);
  border: 1px solid var(--ym-line-strong);
  color: var(--ym-ink);
  font-size: 10.5px;
  font-weight: 700;
  white-space: nowrap;
  pointer-events: none;
  z-index: 4;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.18);
}

.caret {
  position: absolute;
  top: 0;
  left: 0;
  width: 0;
  height: 0;
  border-left: 4px solid transparent;
  border-right: 4px solid transparent;
  border-top: 5px solid var(--ym-ink);
  pointer-events: none;
}

// Caret only moves during scrub/drag/spring settling.
.shelfRoot:not([data-still='1']) .caret {
  will-change: transform;
}

.tick {
  width: 1.5px;
  height: 20px;
  border-radius: 1px;
  background-color: var(--ym-ink);
  transform-origin: center bottom;
  backface-visibility: hidden;
}

// Tick wave only animates during scrub/drag/spring settling or pointer hover on the timeline.
.shelfRoot:not([data-still='1']) .tick,
.timelineSection:hover .tick {
  will-change: transform, opacity;
}

.markerRow {
  position: relative;
  height: 18px;
  margin-top: 6px;
}

.markerLabel {
  position: absolute;
  transform: translateX(-50%);
  font-size: 10.5px;
  font-weight: 500;
  color: var(--ym-faint);
  .mixin-tabular-nums();
  white-space: nowrap;

  &:first-child {
    transform: translateX(0);
  }

  &:last-child {
    transform: translateX(-100%);
  }
}
</style>
