<template>
  <div
    ref="rootRef"
    :class="$style.coverFlowRoot"
    tabindex="0"
    @keydown="handleKeydown"
  >
    <div v-if="!embedded" :class="$style.topBar">
      <div :class="$style.topBarSpacer" aria-hidden="true" />

      <div ref="pillBarRef" :class="$style.pillBar" role="tablist" :aria-label="$t('my_list')">
        <div
          v-show="navPillVisible"
          :class="[$style.slidingNavPill, { [$style.navPillAnimate]: navPillAnimate }]"
          :style="navPillStyle"
          aria-hidden="true"
        />
        <button
          v-for="pl in visiblePlaylists"
          :key="pl.id"
          :data-indicator-key="pl.id"
          type="button"
          role="tab"
          :aria-selected="pl.id === listId"
          :class="[$style.navPill, { [$style.activePill]: pl.id === listId }]"
          @click="emit('select-list', pl.id)"
        >
          <span :class="$style.navPillText">{{ pl.name }}</span>
        </button>
        <div v-if="extraPlaylists.length" :class="$style.moreWrap">
          <button
            type="button"
            data-indicator-key="__more__"
            :class="[$style.navPill, { [$style.activePill]: isExtraActive }]"
            @click.stop="showMoreLists = !showMoreLists"
          >
            <span :class="$style.navPillText">{{ isExtraActive ? activePlaylistName : $t('list__shelf_more_lists') }}</span>
            <ChevronDown :size="12" :stroke-width="2" :class="$style.navPillIcon" aria-hidden="true" />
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

      <div :class="$style.modeSwitchSlot" aria-hidden="true" />
    </div>

    <div
      ref="stageRef"
      :class="[$style.flowStage, { [$style.stageUnready]: !isStageReady, [$style.flowDragging]: isDraggingFlow, [$style.flowAnimating]: isFlowAnimating }]"
      @wheel.prevent="handleWheel"
    >
      <transition
        :enter-active-class="$style.flowSwitchEnterActive"
        :enter-from-class="flowTransitionDir === 'next' ? $style.flowSwitchEnterFromNext : $style.flowSwitchEnterFromPrev"
        :leave-active-class="$style.flowSwitchLeaveActive"
        :leave-to-class="flowTransitionDir === 'next' ? $style.flowSwitchLeaveToNext : $style.flowSwitchLeaveToPrev"
      >
        <div v-if="displayItems.length" :key="`flow:${flowKey}`" :class="$style.flowPane">
          <div :class="$style.cardsPlane" :style="{ '--cf-card-size': `${cardSize}px` }">
            <div
              v-for="slot in visibleWindow"
              :key="slot.item.key"
              :ref="getCardRefBinder(slot.item.key)"
              :class="[$style.flowCard, { [$style.centerCard]: slot.index === windowCenter, [$style.isActive]: slot.index === windowCenter }]"
              @click="handleCardClick(slot)"
            >
              <div
                :class="[$style.coverFrame, { [$style.circularFrame]: slot.item.circular }]"
                :style="{ backgroundColor: getFallbackBg(slot.item.key) }"
              >
                <div :class="$style.coverFallback">
                  <Disc3 :size="48" :stroke-width="1.5" aria-hidden="true" />
                </div>
                <transition
                  :enter-active-class="$style.coverRevealEnterActive"
                  :enter-from-class="$style.coverRevealEnterFrom"
                >
                  <img
                    v-if="coverUrls[slot.item.key]"
                    :src="getCardCoverSrc(slot.item.key)"
                    :class="$style.coverImg"
                    :alt="slot.item.title"
                    decoding="async"
                    @error="handleCoverError(slot.item.key)"
                  >
                </transition>
                <div
                  :ref="getShadeRefBinder(slot.item.key)"
                  :class="$style.coverShade"
                  aria-hidden="true"
                />
                <div v-if="slot.index === windowCenter && slot.item.canPlay" :class="$style.centerHoverScrim">
                  <button
                    type="button"
                    data-no-drag
                    :class="$style.centerPlayBtn"
                    :aria-label="isItemPlaying(slot.item) && isPlay ? $t('player__pause') : $t('player__play')"
                    @click.stop="handlePlayItem(slot.item)"
                  >
                    <span :class="$style.centerPlayStage" aria-hidden="true">
                      <span :class="[$style.centerPlaySlot, { [$style.centerPlayVisible]: isItemPlaying(slot.item) && isPlay }]">
                        <Pause :size="22" :stroke-width="2.3" fill="currentColor" />
                      </span>
                      <span :class="[$style.centerPlaySlot, $style.centerPlayOptical, { [$style.centerPlayVisible]: !(isItemPlaying(slot.item) && isPlay) }]">
                        <Play :size="22" :stroke-width="2.3" fill="currentColor" />
                      </span>
                    </span>
                  </button>
                </div>
              </div>

              <div
                :ref="getReflectionRefBinder(slot.item.key)"
                :class="[$style.reflectionFrame, { [$style.circularFrame]: slot.item.circular }]"
                aria-hidden="true"
              >
                <div :class="$style.reflectionFallback" :style="{ backgroundColor: getFallbackBg(slot.item.key) }" />
                <img
                  v-if="coverUrls[slot.item.key]"
                  :src="getCardCoverSrc(slot.item.key)"
                  :class="$style.reflectionImg"
                  alt=""
                  decoding="async"
                  @error="handleCoverError(slot.item.key)"
                >
              </div>
            </div>
          </div>
        </div>

        <div v-else :key="`empty:${flowKey}`" :class="$style.emptyState">
          <Disc3 :size="40" :stroke-width="1.5" aria-hidden="true" />
          <p>{{ $t('no_item') }}</p>
        </div>
      </transition>
    </div>

    <div :class="$style.bottomMetaShell">
      <transition
        :enter-active-class="$style.metaEnterActive"
        :enter-from-class="metaSlideDir === 'next' ? $style.metaEnterFromNext : metaSlideDir === 'prev' ? $style.metaEnterFromPrev : $style.metaFade"
        :leave-active-class="$style.metaLeaveActive"
        :leave-to-class="metaSlideDir === 'next' ? $style.metaLeaveToNext : metaSlideDir === 'prev' ? $style.metaLeaveToPrev : $style.metaFade"
      >
        <div v-if="activeItem" :key="`${flowKey}:${activeItem?.key ?? 'empty'}`" :class="$style.bottomMeta">
          <h2
            :class="[$style.activeTitle, { [$style.clickable]: activeItem?.canOpen }]"
            :title="activeItem?.title"
            @click="handleOpenActiveItem"
          >
            {{ activeItem?.title }}
          </h2>
          <p :class="$style.activeArtist">
            <span>{{ activeItem?.subtitle }}</span>
            <template v-if="activeItem?.metaLabel">
              <span :class="$style.dotSep">·</span>
              <span>{{ activeItem?.metaLabel }}</span>
            </template>
            <span :class="$style.dotSep">·</span>
            <span :class="$style.indexCounter">{{ activeIndex + 1 }} / {{ displayItems.length }}</span>
          </p>
        </div>
      </transition>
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
  watch,
} from '@common/utils/vueTools'
import {
  ChevronDown,
  Disc3,
  Pause,
  Play,
} from '@lucide/vue'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import { bindDrag, createScalarSpring, rubberBand, SPRING_PRESETS } from '@renderer/utils/springMotion'
import { playList, togglePlay } from '@renderer/core/player/action'
import { isPlay, playMusicInfo } from '@renderer/store/player/state'
import { getCachedCoverTone, useCoverTone } from '@renderer/utils/coverTone'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'
import useAlbumLink from '@renderer/utils/useAlbumLink'
import {
  buildLibraryRecordGroups,
  getCachedTrackPicUrl,
  getFallbackSpinePalette,
  resolveTrackPicUrl,
  type LibraryRecordGroup,
  type PlaylistOption,
} from '@renderer/utils/libraryRecords'
import { resolveAlbumDisplayTrackCount } from '@renderer/store/library/selectors'

export interface CoverFlowEntityItem {
  key: string
  title: string
  subtitle: string
  metaLabel?: string
  coverUrl?: string | null
  circular?: boolean
  leadTrack?: LX.Music.MusicInfo | null
  canOpen?: boolean
  canPlay?: boolean
  onOpen?: () => void
  onPlay?: () => void
  isPlaying?: () => boolean
}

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
  items: {
    type: Array as PropType<CoverFlowEntityItem[]>,
    default: undefined,
  },
  scopeKey: {
    type: String,
    default: '',
  },
  embedded: {
    type: Boolean,
    default: false,
  },
  playlists: {
    type: Array as PropType<PlaylistOption[]>,
    default: () => [],
  },
  active: {
    type: Boolean,
    default: true,
  },
})

const emit = defineEmits<{
  'select-list': [listId: string]
  exit: []
}>()

const { canOpenAlbum, toAlbum } = useAlbumLink()

const rootRef = ref<HTMLElement | null>(null)
const pillBarRef = ref<HTMLElement | null>(null)
const stageRef = ref<HTMLElement | null>(null)
const activeIndex = ref(0)
const windowCenter = ref(0)
const isDraggingFlow = ref(false)
const isFlowAnimating = ref(false)
const cardSize = ref(280)
const isStageReady = ref(false)
const showMoreLists = ref(false)
const flowTransitionDir = ref<'next' | 'prev'>('next')
const metaSlideDir = ref<'next' | 'prev' | 'none'>('none')
const coverUrls = reactive<Record<string, string>>({})
const resolvingKeys = new Set<string>()
const cardElMap = new Map<string, HTMLElement>()
const shadeElMap = new Map<string, HTMLElement>()
const reflectionElMap = new Map<string, HTMLElement>()
interface CardPaintState {
  opacity: number
  zIndex: number
  shadeOpacity: number
  refOpacity: number
  refHidden: boolean
}
const cardPaintCache = new Map<string, CardPaintState>()
let currentPos = 0
let suppressClickUntil = 0
let disposeStageDrag: (() => void) | null = null

type RefBinder = (el: unknown) => void
const cardRefBinders = new Map<string, RefBinder>()
const shadeRefBinders = new Map<string, RefBinder>()
const reflectionRefBinders = new Map<string, RefBinder>()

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

const getCardRefBinder = (key: string): RefBinder => {
  let binder = cardRefBinders.get(key)
  if (!binder) {
    binder = (el: unknown) => {
      if (el instanceof HTMLElement) {
        cardElMap.set(key, el)
        cardPaintCache.delete(key)
      } else {
        cardElMap.delete(key)
        cardPaintCache.delete(key)
        cardRefBinders.delete(key)
      }
    }
    cardRefBinders.set(key, binder)
  }
  return binder
}
const getShadeRefBinder = (key: string): RefBinder => makeRefBinder(shadeElMap, shadeRefBinders, key)
const getReflectionRefBinder = (key: string): RefBinder => makeRefBinder(reflectionElMap, reflectionRefBinders, key)

const visiblePlaylists = computed(() => (props.playlists ?? []).slice(0, 4))
const extraPlaylists = computed(() => (props.playlists ?? []).slice(4))
const isExtraActive = computed(() => extraPlaylists.value.some(p => p.id === props.listId))
const activePlaylistName = computed(() => {
  return (props.playlists ?? []).find(p => p.id === props.listId)?.name ?? ''
})
const activePlaylistTabKey = computed(() => (isExtraActive.value ? '__more__' : props.listId))

const {
  pillVisible: navPillVisible,
  pillAnimate: navPillAnimate,
  pillStyle: navPillStyle,
  sync: syncNavPill,
} = useSlidingIndicator(pillBarRef, () => activePlaylistTabKey.value, {
  mode: '2d',
  watchSource: () => [visiblePlaylists.value.length, isExtraActive.value ? activePlaylistName.value : ''],
})

interface NormalizedFlowItem {
  key: string
  title: string
  subtitle: string
  metaLabel: string
  coverUrl: string
  circular: boolean
  leadTrack: LX.Music.MusicInfo | null
  canOpen: boolean
  canPlay: boolean
  record?: LibraryRecordGroup
  onOpen?: () => void
  onPlay?: () => void
  isPlaying?: () => boolean
}

const records = computed(() => props.records ?? buildLibraryRecordGroups(props.tracks))
const flowKey = computed(() => props.scopeKey || props.listId)

const displayItems = computed<NormalizedFlowItem[]>(() => {
  if (props.items !== undefined) {
    return props.items.map(item => ({
      key: item.key,
      title: item.title,
      subtitle: item.subtitle,
      metaLabel: item.metaLabel ?? '',
      coverUrl: item.coverUrl?.trim() ?? '',
      circular: Boolean(item.circular),
      leadTrack: item.leadTrack ?? null,
      canOpen: item.canOpen ?? Boolean(item.onOpen),
      canPlay: item.canPlay ?? Boolean(item.onPlay),
      onOpen: item.onOpen,
      onPlay: item.onPlay,
      isPlaying: item.isPlaying,
    }))
  }
  return records.value.map(rec => {
    const displayTrackCount = resolveAlbumDisplayTrackCount(rec.songCount, rec.tracks.length)
    return {
      key: rec.key,
      title: rec.title,
      subtitle: rec.artist,
      metaLabel: displayTrackCount != null ? `${displayTrackCount} 首` : '',
      coverUrl: '',
      circular: false,
      leadTrack: rec.leadTrack,
      canOpen: canOpenAlbum(rec.leadTrack),
      canPlay: true,
      record: rec,
    }
  })
})

const activeItem = computed<NormalizedFlowItem | null>(() => {
  return displayItems.value[activeIndex.value] ?? null
})

const activeCoverUrl = computed(() => {
  const item = activeItem.value
  if (!item) return ''
  if (coverUrls[item.key]) return coverUrls[item.key]
  if (item.coverUrl) return item.coverUrl
  return item.leadTrack ? getCachedTrackPicUrl(item.leadTrack) : ''
})

// Ambient tone extraction (offscreen canvas pixel scan) is deferred until the flow settles.
const settledCoverUrl = ref('')
let coverToneTimer: ReturnType<typeof setTimeout> | null = null

const cancelCoverToneDelay = () => {
  if (coverToneTimer != null) {
    clearTimeout(coverToneTimer)
    coverToneTimer = null
  }
}

const canUpdateCoverTone = (): boolean => (
  props.active && !isDraggingFlow.value && !isFlowAnimating.value
)

const scheduleCoverTone = () => {
  cancelCoverToneDelay()
  if (!canUpdateCoverTone()) return
  const url = activeCoverUrl.value
  if (!url) {
    settledCoverUrl.value = ''
    return
  }
  if (getCachedCoverTone(url)) {
    settledCoverUrl.value = url
    return
  }
  coverToneTimer = setTimeout(() => {
    coverToneTimer = null
    if (!canUpdateCoverTone()) return
    settledCoverUrl.value = activeCoverUrl.value
  }, 110)
}

const activeCoverToneUrl = computed(() => (props.active ? settledCoverUrl.value : ''))
useCoverTone(activeCoverToneUrl, { syncAmbient: true })

const SIDE_LIMIT = 6
const visibleWindow = computed(() => {
  const list = displayItems.value
  if (!list.length) return []
  const center = Math.max(0, Math.min(list.length - 1, windowCenter.value))
  const start = Math.max(0, center - SIDE_LIMIT)
  const end = Math.min(list.length - 1, center + SIDE_LIMIT)
  const out: Array<{ index: number, item: NormalizedFlowItem }> = []
  for (let i = start; i <= end; i++) {
    out.push({
      index: i,
      item: list[i],
    })
  }
  return out
})

const getFallbackBg = (key: string): string => {
  return getFallbackSpinePalette(key).bg
}

// 封面展示走 CDN 缩略图（约 500px），coverUrls 仍保存原始地址以便色调解缓存命中
const CARD_COVER_SIZE = 500
const getCardCoverSrc = (key: string): string => {
  const url = coverUrls[key]
  return url ? toThumbPicUrl(url, CARD_COVER_SIZE) : ''
}

const getShadeOpacity = (offset: number): number => {
  return Number(Math.min(0.08 * Math.abs(offset), 0.48).toFixed(3))
}

const getReflectionOpacity = (offset: number): number => {
  const abs = Math.abs(offset)
  return abs >= 3.5 ? 0 : Number((0.24 * (1 - abs / 3.5)).toFixed(3))
}

const computeCardTransform = (offset: number) => {
  const abs = Math.abs(offset)
  const k = Math.min(abs, 1)
  const sign = offset < 0 ? -1 : 1
  const gap1 = cardSize.value * 0.62
  const step = cardSize.value * 0.25
  const shift = abs < 0.0005
    ? 0
    : sign * (k * gap1 + (abs > 1 ? (abs - 1) * step : 0))
  const zDepth = -(k * 110 + (abs > 1 ? (abs - 1) * 32 : 0))
  const angle = abs < 0.0005
    ? 0
    : -sign * Math.min(60, k * 48 + (abs > 1 ? (abs - 1) * 2.5 : 0))
  const scale = 1 - k * 0.12 - (abs > 1 ? Math.min(0.12, (abs - 1) * 0.028) : 0)
  // Fade seamlessly to 0 at the window edge (no CSS transition, pure per-frame rAF).
  const opacity = abs >= SIDE_LIMIT
    ? 0
    : abs >= SIDE_LIMIT - 1
      ? Number((1 - (abs - (SIDE_LIMIT - 1))).toFixed(3))
      : 1
  return {
    zIndex: Math.max(1, 30 - Math.round(abs * 3)),
    opacity,
    transform: `translate3d(calc(-50% + ${shift.toFixed(1)}px), -50%, ${zDepth.toFixed(1)}px) rotateY(${angle.toFixed(2)}deg) scale(${scale.toFixed(3)})`,
  }
}

const paintCardsAtPos = (pos: number) => {
  currentPos = pos
  if (!props.active) return
  const max = Math.max(0, displayItems.value.length - 1)
  const nextCenter = Math.max(0, Math.min(max, Math.round(pos)))
  if (nextCenter !== windowCenter.value) {
    windowCenter.value = nextCenter
  }
  const win = visibleWindow.value
  for (let i = 0; i < win.length; i++) {
    const slot = win[i]
    const key = slot.item.key
    const offset = slot.index - pos
    const cardEl = cardElMap.get(key)
    if (!cardEl) continue
    const prev = cardPaintCache.get(key)
    const m = computeCardTransform(offset)
    // Transform is GPU-only: always write so cards stay glued to the spring.
    cardEl.style.transform = m.transform
    if (!prev || prev.opacity !== m.opacity) {
      cardEl.style.opacity = String(m.opacity)
    }
    if (!prev || prev.zIndex !== m.zIndex) {
      cardEl.style.zIndex = String(m.zIndex)
    }
    const shadeOpacity = getShadeOpacity(offset)
    const shadeEl = shadeElMap.get(key)
    if (shadeEl && (!prev || prev.shadeOpacity !== shadeOpacity)) {
      shadeEl.style.opacity = String(shadeOpacity)
    }
    const refOpacity = getReflectionOpacity(offset)
    const refHidden = refOpacity <= 0.005
    const refEl = reflectionElMap.get(key)
    if (refEl) {
      if (!prev || prev.refOpacity !== refOpacity) {
        refEl.style.opacity = String(refOpacity)
      }
      if (!prev || prev.refHidden !== refHidden) {
        refEl.style.visibility = refHidden ? 'hidden' : 'visible'
      }
    }
    cardPaintCache.set(key, {
      opacity: m.opacity,
      zIndex: m.zIndex,
      shadeOpacity,
      refOpacity,
      refHidden,
    })
  }
  if (isFlowAnimating.value && !posSpring.animating) {
    isFlowAnimating.value = false
  }
}

const posSpring = createScalarSpring(0, paintCardsAtPos, {
  ...SPRING_PRESETS.shelf,
  precision: 0.0005,
  velocityPrecision: 0.005,
})

const invalidateCardPaintCache = () => {
  cardPaintCache.clear()
}

watch([windowCenter, cardSize], () => {
  paintCardsAtPos(currentPos)
}, { flush: 'post' })

const COVER_PREFETCH_DELAY = 16
let coverPrefetchTimer: ReturnType<typeof setTimeout> | null = null

const canResolveCovers = (): boolean => (
  props.active && !isDraggingFlow.value && !isFlowAnimating.value
)

const cancelCoverPrefetch = () => {
  if (coverPrefetchTimer != null) {
    clearTimeout(coverPrefetchTimer)
    coverPrefetchTimer = null
  }
}

const resolveWindowPics = () => {
  coverPrefetchTimer = null
  if (!canResolveCovers()) return
  for (const { item } of visibleWindow.value) {
    if (coverUrls[item.key] || resolvingKeys.has(item.key)) continue
    if (item.coverUrl) {
      coverUrls[item.key] = item.coverUrl
      continue
    }
    if (!item.leadTrack) continue
    resolvingKeys.add(item.key)
    const targetKey = item.key
    const targetTrack = item.leadTrack
    const currentListId = props.listId
    void resolveTrackPicUrl(targetTrack, currentListId)
      .then((url) => {
        if (url) coverUrls[targetKey] = url
      })
      .finally(() => {
        resolvingKeys.delete(targetKey)
      })
  }
}

const scheduleCoverPrefetch = () => {
  cancelCoverPrefetch()
  if (!canResolveCovers()) return
  coverPrefetchTimer = setTimeout(resolveWindowPics, COVER_PREFETCH_DELAY)
}

const handleCoverError = (key: string) => {
  // 缩略图加载失败时回退到占位图（避免坏链接反复渲染）
  if (coverUrls[key]) coverUrls[key] = ''
}

const prefetchWindowCovers = () => {
  for (const { item } of visibleWindow.value) {
    if (coverUrls[item.key]) continue
    if (item.coverUrl) {
      coverUrls[item.key] = item.coverUrl
      continue
    }
    if (item.leadTrack) {
      const cached = getCachedTrackPicUrl(item.leadTrack)
      if (cached) coverUrls[item.key] = cached
    }
  }
  scheduleCoverPrefetch()
}

watch(visibleWindow, prefetchWindowCovers, { immediate: true })

watch([() => props.active, isDraggingFlow, isFlowAnimating], () => {
  if (canResolveCovers()) scheduleCoverPrefetch()
  else cancelCoverPrefetch()
  if (canUpdateCoverTone()) scheduleCoverTone()
  else cancelCoverToneDelay()
})

watch(activeCoverUrl, () => {
  if (canUpdateCoverTone()) scheduleCoverTone()
})

watch(displayItems, (next) => {
  metaSlideDir.value = 'none'
  invalidateCardPaintCache()
  if (!next.length) {
    activeIndex.value = 0
    posSpring.set(0)
    void nextTick(() => { paintCardsAtPos(currentPos) })
    return
  }
  const playingId = playMusicInfo.musicInfo?.id
  if (props.items === undefined && playMusicInfo.listId === props.listId && playingId) {
    const found = next.findIndex(item => item.record?.tracks.some(tr => tr.musicInfo.id === playingId))
    if (found >= 0) {
      activeIndex.value = found
      posSpring.set(found)
      void nextTick(() => { paintCardsAtPos(currentPos) })
      return
    }
  }
  if (activeIndex.value >= next.length) {
    activeIndex.value = next.length - 1
  }
  posSpring.set(activeIndex.value)
  void nextTick(() => { paintCardsAtPos(currentPos) })
}, { immediate: true })

watch(flowKey, () => {
  cancelCoverPrefetch()
  cancelCoverToneDelay()
  activeIndex.value = 0
  windowCenter.value = 0
  isFlowAnimating.value = false
  metaSlideDir.value = 'none'
  posSpring.set(0)
  invalidateCardPaintCache()
  void nextTick(() => {
    paintCardsAtPos(0)
    scheduleCoverPrefetch()
    scheduleCoverTone()
  })
}, { flush: 'post' })

watch(() => props.listId, (nextId, prevId) => {
  showMoreLists.value = false
  metaSlideDir.value = 'none'
  if (nextId && prevId && nextId !== prevId) {
    const prevIdx = props.playlists.findIndex(p => p.id === prevId)
    const nextIdx = props.playlists.findIndex(p => p.id === nextId)
    if (prevIdx >= 0 && nextIdx >= 0) {
      flowTransitionDir.value = nextIdx >= prevIdx ? 'next' : 'prev'
    }
  }
})

const selectIndex = (idx: number, velocity?: number) => {
  const max = Math.max(0, displayItems.value.length - 1)
  const clamped = Math.max(0, Math.min(max, idx))
  if (clamped !== activeIndex.value) {
    metaSlideDir.value = clamped > activeIndex.value ? 'next' : 'prev'
  }
  activeIndex.value = clamped
  isFlowAnimating.value = true
  posSpring.to(clamped, velocity)
  if (!posSpring.animating) isFlowAnimating.value = false
}

const isItemPlaying = (item: NormalizedFlowItem): boolean => {
  if (item.isPlaying) return item.isPlaying()
  if (item.record) {
    if (playMusicInfo.listId !== props.listId || !playMusicInfo.musicInfo) return false
    return item.record.tracks.some(tr => tr.musicInfo.id === playMusicInfo.musicInfo?.id)
  }
  return false
}

const handlePlayItem = (item: NormalizedFlowItem) => {
  if (item.onPlay) {
    item.onPlay()
    return
  }
  if (item.record) {
    if (isItemPlaying(item)) {
      togglePlay()
      return
    }
    playList(props.listId, item.record.firstIndex)
  }
}

const openItem = (item: NormalizedFlowItem) => {
  if (item.onOpen) {
    item.onOpen()
    return
  }
  if (item.record && canOpenAlbum(item.record.leadTrack)) {
    toAlbum(item.record.leadTrack)
  }
}

const handleOpenActiveItem = () => {
  if (!activeItem.value) return
  openItem(activeItem.value)
}

const handleCardClick = (slot: { index: number, item: NormalizedFlowItem }) => {
  if (performance.now() < suppressClickUntil) return
  if (slot.index !== activeIndex.value || Math.abs(slot.index - currentPos) >= 0.48) {
    selectIndex(slot.index)
    return
  }
  openItem(slot.item)
}

const handlePickExtraList = (id: string) => {
  showMoreLists.value = false
  emit('select-list', id)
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

const setupStageDrag = (el: HTMLElement | null) => {
  disposeStageDrag?.()
  disposeStageDrag = null
  if (!el) return
  let dragOriginPos = 0
  let moved = false
  disposeStageDrag = bindDrag(el, {
    axis: 'x',
    deferCapture: true,
    dragThreshold: 5,
    ignoreSelector: '[data-no-drag]',
    focusOnStart: false,
    enabled: () => displayItems.value.length > 1,
    start() {
      posSpring.stop()
      dragOriginPos = currentPos
      moved = false
      isDraggingFlow.value = true
    },
    move(_, { dx }) {
      const pace = Math.max(84, cardSize.value * 0.42)
      if (Math.abs(dx) > 5) moved = true
      if (!moved) return
      const max = Math.max(0, displayItems.value.length - 1)
      const raw = dragOriginPos - dx / pace
      const bounded = rubberBand(raw, 0, max, 0.42, 0.55)
      // Do NOT mutate activeIndex while dragging (avoids per-card-crossed meta/ambient churn).
      posSpring.set(bounded)
    },
    end(_, info) {
      isDraggingFlow.value = false
      if (!moved) return
      suppressClickUntil = performance.now() + 80
      const pace = Math.max(84, cardSize.value * 0.42)
      const max = Math.max(0, displayItems.value.length - 1)
      const projected = currentPos - (info.vx / pace) * 0.15
      const target = Math.max(0, Math.min(max, Math.round(projected)))
      selectIndex(target, -info.vx / pace)
    },
  })
}

const handleKeydown = (event: KeyboardEvent) => {
  if (event.key === 'ArrowRight') {
    event.preventDefault()
    selectIndex(activeIndex.value + 1)
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    selectIndex(activeIndex.value - 1)
  } else if (event.key === ' ') {
    const item = activeItem.value
    if (item && item.canPlay) {
      event.preventDefault()
      handlePlayItem(item)
    }
  } else if (event.key === 'Enter') {
    const target = event.target as HTMLElement | null
    if (target && target !== rootRef.value && /^(BUTTON|A|INPUT|SELECT|TEXTAREA)$/.test(target.tagName)) return
    event.preventDefault()
    handleOpenActiveItem()
  } else if (event.key === 'Escape') {
    showMoreLists.value = false
    if (props.embedded) emit('exit')
  }
}

const handleDocClick = () => {
  showMoreLists.value = false
}

let stageObserver: ResizeObserver | null = null

let readyRafId: number | null = null

const updateCardSizeFromBox = (width: number, height: number) => {
  if (width <= 0 || height <= 0) return
  const byHeight = Math.round(height * 0.68)
  const byWidth = Math.round(width * 0.3)
  cardSize.value = Math.max(196, Math.min(340, Math.min(byHeight, byWidth)))
  if (!isStageReady.value) {
    if (readyRafId != null) cancelAnimationFrame(readyRafId)
    readyRafId = requestAnimationFrame(() => {
      readyRafId = null
      isStageReady.value = true
    })
  }
}

const activateFlow = () => {
  showMoreLists.value = false
  if (stageRef.value) {
    updateCardSizeFromBox(stageRef.value.clientWidth, stageRef.value.clientHeight)
  }
  invalidateCardPaintCache()
  paintCardsAtPos(currentPos)
  syncNavPill(false)
}

watch(() => props.active, (active) => {
  if (active) activateFlow()
  else {
    posSpring.stop()
    isFlowAnimating.value = false
    cancelCoverPrefetch()
    cancelCoverToneDelay()
    cancelWheelIdle()
    settledCoverUrl.value = ''
    showMoreLists.value = false
  }
}, { flush: 'post' })

watch(stageRef, (el) => {
  stageObserver?.disconnect()
  stageObserver = null
  setupStageDrag(el)
  if (!el) return
  updateCardSizeFromBox(el.clientWidth, el.clientHeight)
  if (typeof ResizeObserver !== 'undefined') {
    stageObserver = new ResizeObserver((entries) => {
      if (!props.active) return
      const rect = entries[0]?.contentRect
      if (!rect) return
      updateCardSizeFromBox(rect.width, rect.height)
    })
    stageObserver.observe(el)
  }
})

onMounted(() => {
  document.addEventListener('click', handleDocClick)
  if (stageRef.value) {
    setupStageDrag(stageRef.value)
    updateCardSizeFromBox(stageRef.value.clientWidth, stageRef.value.clientHeight)
  }
  invalidateCardPaintCache()
  paintCardsAtPos(currentPos)
})

onBeforeUnmount(() => {
  document.removeEventListener('click', handleDocClick)
  disposeStageDrag?.()
  disposeStageDrag = null
  cancelCoverPrefetch()
  cancelCoverToneDelay()
  cancelWheelIdle()
  posSpring.destroy()
  if (readyRafId != null) {
    cancelAnimationFrame(readyRafId)
    readyRafId = null
  }
  stageObserver?.disconnect()
  stageObserver = null
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.coverFlowRoot {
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
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(calc(var(--ym-lib-switch-w, 248px) + 12px), 1fr);
  align-items: center;
  gap: 12px;
  min-height: 38px;
}

.topBarSpacer {
  min-width: 0;
}

.pillBar {
  position: relative;
  isolation: isolate;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  flex-wrap: nowrap;
  max-width: 100%;
}

.slidingNavPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-pill;
  background-color: #ffffff;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
  pointer-events: none;
  z-index: 1;
  transition: none;
  .mixin-motion-crisp();

  &.navPillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.navPill {
  position: relative;
  z-index: auto;
  height: 32px;
  padding: 0 15px;
  border-radius: @radius-pill;
  border: none;
  background-color: transparent;
  color: var(--ym-ink);
  opacity: 0.82;
  font-size: 13px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;
  transition: color var(--motion-dur-quick) var(--motion-ease-out),
    opacity var(--motion-dur-quick) var(--motion-ease-out);

  &::before {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: @radius-pill;
    background-color: var(--ym-glass-surface);
    z-index: 0;
    pointer-events: none;
    transition: background-color 140ms ease;
  }

  &:hover {
    opacity: 1;

    &::before {
      background-color: var(--ym-glass-raised);
    }
  }

  &.activePill {
    opacity: 1;
    color: #101014;

    .pillCount {
      color: rgba(16, 16, 20, 0.62);
    }
  }
}

.navPillText {
  max-width: 128px;
  .mixin-ellipsis-1();
}

.navPillText,
.navPillIcon,
.pillCount {
  position: relative;
  z-index: 2;
}

.pillCount {
  font-size: 10px;
  font-weight: 600;
  color: var(--ym-faint);
  .mixin-tabular-nums();
  transform: translateY(-2px);
}

.moreWrap {
  position: relative;
}

.moreDropdown {
  position: absolute;
  top: 38px;
  left: 0;
  min-width: 170px;
  max-height: 240px;
  overflow-y: auto;
  padding: 6px;
  border-radius: 14px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  z-index: 35;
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

.modeSwitchSlot {
  justify-self: end;
  min-width: calc(var(--ym-lib-switch-w, 248px) + 12px);
}

.flowStage {
  position: relative;
  z-index: 1;
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
  cursor: grab;
  touch-action: pan-y;

  &.flowDragging {
    cursor: grabbing;
  }

  // Promote visible cards only while dragging or spring-settling on the compositor.
  &.flowDragging .flowCard,
  &.flowAnimating .flowCard {
    will-change: transform;
  }

  &.stageUnready .flowCard {
    transition: none !important;
  }
}

.flowPane {
  position: relative;
  width: 100%;
  height: 100%;
}

.flowSwitchEnterActive {
  z-index: 2;
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-normal) var(--motion-ease-out),
    transform var(--motion-dur-normal) var(--motion-ease-out);
}

.flowSwitchLeaveActive {
  position: absolute !important;
  inset: 0;
  z-index: 1;
  pointer-events: none;
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-exit),
    transform var(--motion-dur-quick) var(--motion-ease-exit);
}

.flowSwitchEnterFromNext {
  opacity: 0;
  transform: translate3d(26px, 0, 0);
}

.flowSwitchEnterFromPrev {
  opacity: 0;
  transform: translate3d(-26px, 0, 0);
}

.flowSwitchLeaveToNext {
  opacity: 0;
  transform: translate3d(-18px, 0, 0);
}

.flowSwitchLeaveToPrev {
  opacity: 0;
  transform: translate3d(18px, 0, 0);
}

.cardsPlane {
  position: relative;
  width: 100%;
  height: 100%;
  perspective: 1120px;
  perspective-origin: 50% 44%;
  transform-style: preserve-3d;
}

.flowCard {
  position: absolute;
  left: 50%;
  top: 46%;
  width: var(--cf-card-size, 280px);
  contain: layout style;
  cursor: pointer;

  &.isActive,
  &:hover {
    will-change: transform;
  }

  &.centerCard {
    .coverFrame {
      box-shadow: 0 26px 58px rgba(0, 0, 0, 0.48);

      &:hover .centerHoverScrim {
        opacity: 1;

        .centerPlayBtn {
          transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
        }
      }
    }
  }
}

.coverFrame {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 12px;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  box-shadow: 0 14px 32px rgba(0, 0, 0, 0.34);
}

.circularFrame {
  border-radius: 50%;
}

.coverImg {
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

.coverFallback {
  position: absolute;
  inset: 0;
  z-index: 0;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: rgba(255, 255, 255, 0.48);
}

.coverShade {
  position: absolute;
  inset: 0;
  z-index: 2;
  background-color: #000000;
  pointer-events: none;
}

.centerHoverScrim {
  position: absolute;
  inset: 0;
  z-index: 3;
  background-color: rgba(0, 0, 0, 0.25);
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity var(--motion-dur-fast-xs) ease;
}

.centerPlayBtn {
  width: 60px;
  height: 60px;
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
  box-shadow: 0 12px 30px rgba(0, 0, 0, 0.38);
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(0.88, 0.88, 1);
  .mixin-motion-crisp();
  transition: transform var(--motion-dur-press) var(--motion-spring-30);

  svg {
    display: block;
    flex: none;
  }

  &:hover {
    transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1) !important;
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1) !important;
    transition-timing-function: var(--motion-ease-press-down);
  }
}

.centerPlayStage {
  position: relative;
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.centerPlaySlot {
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

  &.centerPlayVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  }
}

.centerPlayOptical svg {
  transform: translateX(1px);
}

.reflectionFrame {
  position: relative;
  margin-top: 2px;
  width: 100%;
  height: 52px;
  overflow: hidden;
  border-radius: 10px 10px 0 0;
  opacity: 0.24;
  pointer-events: none;
  -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.7) 0%, rgba(0, 0, 0, 0) 92%);
  mask-image: linear-gradient(to bottom, rgba(0, 0, 0, 0.7) 0%, rgba(0, 0, 0, 0) 92%);
}

.reflectionFallback {
  position: absolute;
  inset: 0;
  width: 100%;
  aspect-ratio: 1 / 1;
  transform: scaleY(-1);
  display: block;
}

.reflectionImg {
  position: relative;
  z-index: 1;
  width: 100%;
  aspect-ratio: 1 / 1;
  object-fit: cover;
  transform: scaleY(-1);
  display: block;
}

.bottomMetaShell {
  position: relative;
  flex: none;
  height: 58px;
}

.bottomMeta {
  width: 100%;
  box-sizing: border-box;
  text-align: center;
  padding: 2px 16px 4px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
}

.metaEnterActive {
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-normal) var(--motion-ease-out-cubic),
    transform var(--motion-dur-normal) var(--motion-ease-out-cubic);
}

.metaLeaveActive {
  position: absolute;
  inset: 0;
  pointer-events: none;
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-in-cubic),
    transform var(--motion-dur-quick) var(--motion-ease-in-cubic);
}

.metaEnterFromNext {
  opacity: 0;
  transform: translate3d(72px, 0, 0);
}

.metaEnterFromPrev {
  opacity: 0;
  transform: translate3d(-72px, 0, 0);
}

.metaLeaveToNext {
  opacity: 0;
  transform: translate3d(-72px, 0, 0);
}

.metaLeaveToPrev {
  opacity: 0;
  transform: translate3d(72px, 0, 0);
}

.metaFade {
  opacity: 0;
  transform: translate3d(0, 4px, 0);
}

.activeTitle {
  margin: 0;
  max-width: min(640px, 82vw);
  font-size: 24px;
  line-height: 1.2;
  font-weight: 800;
  letter-spacing: -0.025em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();

  &.clickable {
    cursor: pointer;

    &:hover {
      text-decoration: underline;
    }
  }
}

.activeArtist {
  margin: 0;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13.5px;
  font-weight: 500;
  color: var(--ym-muted);
}

.dotSep {
  opacity: 0.45;
}

.indexCounter {
  font-size: 12px;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.emptyState {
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
}

:global(:root.disableAnimation) .centerPlaySlot {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .centerPlaySlot {
    transition: none;
  }
}

@media (max-width: 1060px) {
  .topBar {
    grid-template-columns: minmax(0, 1fr) auto;
  }

  .topBarSpacer {
    display: none;
  }

  .pillBar {
    justify-content: flex-start;
    justify-self: start;
    gap: 4px;
  }

  .navPill {
    padding: 0 11px;
    font-size: 12.5px;
  }

  .navPillText {
    max-width: 108px;
  }
}
</style>
