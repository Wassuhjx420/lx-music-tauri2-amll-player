<template>
  <Teleport to="body">
    <Transition name="tcm">
      <div
        v-if="show && track"
        ref="panelRef"
        :class="$style.panel"
        :style="panelStyle"
        role="menu"
        class="no-select"
        @contextmenu.prevent
      >
        <div :class="$style.header">
          <div :class="$style.cover">
            <img
              v-if="displayUrl"
              :class="$style.coverImg"
              :src="displayUrl"
              decoding="async"
              draggable="false"
              alt=""
              @error="handlePicError"
            >
            <div v-else :class="$style.coverEmpty">
              <Disc3 :size="16" :stroke-width="1.8" aria-hidden="true" />
            </div>
          </div>
          <div :class="$style.meta">
            <div :class="$style.title" :title="track.name">{{ track.name }}</div>
            <div :class="$style.subtitle" :title="track.singer">{{ track.singer }}</div>
          </div>
        </div>

        <div :class="$style.divider" />

        <button type="button" role="menuitem" :class="$style.row" @click="invoke('play')">
          <Play :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
          <span :class="$style.label">播放</span>
        </button>
        <button type="button" role="menuitem" :class="$style.row" @click="invoke('play-next')">
          <FastForward :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
          <span :class="$style.label">下一首播放</span>
        </button>
        <button type="button" role="menuitem" :class="$style.row" @click="invoke('add-to-queue')">
          <ListPlus :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
          <span :class="$style.label">加入播放队列</span>
        </button>

        <template v-if="showLikeAction || showAddToPlaylist || showMoveTo">
          <div :class="$style.divider" />
          <button
            v-if="showLikeAction"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('toggle-like')"
          >
            <Heart
              :class="[ $style.icon, liked ? $style.heartLiked : null ]"
              :size="17"
              :stroke-width="2"
              :fill="liked ? 'currentColor' : 'none'"
              aria-hidden="true"
            />
            <span :class="$style.label">{{ liked ? '取消喜欢' : '喜欢' }}</span>
          </button>
          <button
            v-if="showAddToPlaylist"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('add-to-playlist')"
          >
            <Plus :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">添加到歌单...</span>
          </button>
          <button
            v-if="showMoveTo"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('move-to')"
          >
            <FolderInput :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">移动到歌单...</span>
          </button>
        </template>

        <template v-if="showDownload || showToggleSource || showCopyName">
          <div :class="$style.divider" />
          <button
            v-if="showDownload"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('download')"
          >
            <Download :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">下载</span>
          </button>
          <button
            v-if="showToggleSource"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('toggle-source')"
          >
            <ArrowLeftRight :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">歌曲换源</span>
          </button>
          <button
            v-if="showCopyName"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('copy-name')"
          >
            <Copy :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">复制歌曲名</span>
          </button>
        </template>

        <template v-if="canOpenAlbum || artistList.length > 0">
          <div :class="$style.divider" />
          <button
            v-if="canOpenAlbum"
            type="button"
            role="menuitem"
            :class="$style.row"
            @click="invoke('open-album')"
          >
            <Music :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">查看专辑</span>
          </button>
          <button
            v-if="artistList.length > 0"
            ref="artistRowRef"
            type="button"
            role="menuitem"
            :class="[ $style.row, subOpen && hasMultiArtist ? $style.rowActive : null ]"
            :aria-haspopup="hasMultiArtist ? 'menu' : undefined"
            :aria-expanded="hasMultiArtist ? subOpen : undefined"
            @mouseenter="handleArtistEnter"
            @mouseleave="scheduleSubClose"
            @click="handleArtistClick"
          >
            <User :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">查看艺人</span>
            <ChevronRight
              v-if="hasMultiArtist"
              :class="$style.chevron"
              :size="15"
              :stroke-width="2"
              aria-hidden="true"
            />
          </button>
        </template>

        <template v-if="showRemove">
          <div :class="$style.divider" />
          <button
            type="button"
            role="menuitem"
            :class="[ $style.row, $style.rowDanger ]"
            @click="invoke('remove')"
          >
            <Trash2 :class="$style.icon" :size="17" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">从歌单移除</span>
          </button>
        </template>
      </div>
    </Transition>
  </Teleport>

  <Teleport to="body">
    <Transition name="tcm-sub">
      <div
        v-if="show && track && subOpen && hasMultiArtist"
        ref="subPanelRef"
        :class="$style.subPanel"
        :style="subPanelStyle"
        role="menu"
        class="no-select"
        @mouseenter="clearSubCloseTimer"
        @mouseleave="scheduleSubClose"
      >
        <button
          v-for="artist in artistList"
          :key="artist"
          type="button"
          role="menuitem"
          :class="$style.row"
          @click="selectArtist(artist)"
        >
          <User :class="$style.icon" :size="15" :stroke-width="2" aria-hidden="true" />
          <span :class="$style.label">{{ artist }}</span>
        </button>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from '@common/utils/vueTools'
import {
  ArrowLeftRight,
  ChevronRight,
  Copy,
  Disc3,
  Download,
  FastForward,
  FolderInput,
  Heart,
  ListPlus,
  Music,
  Play,
  Plus,
  Trash2,
  User,
} from '@lucide/vue'
import { getCachedPic, loadPic, toThumbPicUrl } from './musicPicLoader'

const props = withDefaults(defineProps<{
  show: boolean
  x: number
  y: number
  track: LX.Music.MusicInfo | null
  liked?: boolean
  showLikeAction?: boolean
  showAddToPlaylist?: boolean
  showMoveTo?: boolean
  showDownload?: boolean
  showToggleSource?: boolean
  showCopyName?: boolean
  canOpenAlbum?: boolean
  showRemove?: boolean
}>(), {
  liked: false,
  showLikeAction: true,
  showAddToPlaylist: true,
  showMoveTo: false,
  showDownload: false,
  showToggleSource: false,
  showCopyName: true,
  canOpenAlbum: false,
  showRemove: false,
})

const emit = defineEmits<{
  'update:show': [value: boolean]
  'play': []
  'play-next': []
  'add-to-queue': []
  'toggle-like': []
  'add-to-playlist': []
  'move-to': []
  'download': []
  'toggle-source': []
  'copy-name': []
  'open-album': []
  'open-artist': [artistName: string]
  'remove': []
}>()

type MenuAction =
  | 'play'
  | 'play-next'
  | 'add-to-queue'
  | 'toggle-like'
  | 'add-to-playlist'
  | 'move-to'
  | 'download'
  | 'toggle-source'
  | 'copy-name'
  | 'open-album'
  | 'remove'

const VIEWPORT_GAP = 8
const PANEL_GAP = 6
const SUB_CLOSE_DELAY = 160
const FALLBACK_PANEL_WIDTH = 248
const FALLBACK_PANEL_HEIGHT = 420
const FALLBACK_SUB_WIDTH = 200
const FALLBACK_SUB_HEIGHT = 200

const panelRef = ref<HTMLElement | null>(null)
const subPanelRef = ref<HTMLElement | null>(null)
const artistRowRef = ref<HTMLElement | null>(null)

const panelPosition = ref({ left: 0, top: 0 })
const subPosition = ref({ left: 0, top: 0 })
const panelSize = ref({ width: FALLBACK_PANEL_WIDTH, height: FALLBACK_PANEL_HEIGHT })
const subSize = ref({ width: FALLBACK_SUB_WIDTH, height: FALLBACK_SUB_HEIGHT })
const subOpen = ref(false)

const artistList = computed<string[]>(() => {
  const track = props.track
  if (!track || track.source === 'local') return []
  const seen = new Set<string>()
  const names: string[] = []
  for (const raw of (track.singer ?? '').split(/[、/&]|,\s+/)) {
    const name = raw.trim()
    if (!name) continue
    const key = name.toLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    names.push(name)
  }
  return names
})
const hasMultiArtist = computed(() => artistList.value.length > 1)

const panelStyle = computed(() => ({
  left: `${panelPosition.value.left}px`,
  top: `${panelPosition.value.top}px`,
}))
const subPanelStyle = computed(() => ({
  left: `${subPosition.value.left}px`,
  top: `${subPosition.value.top}px`,
}))

// ---- cover image ----
const picUrl = ref<string | null>(null)
const useRawPicUrl = ref(false)
const displayUrl = computed(() => {
  if (!picUrl.value) return null
  return useRawPicUrl.value ? picUrl.value : toThumbPicUrl(picUrl.value, 90)
})
let picTimer: ReturnType<typeof setTimeout> | null = null
let isUnmounted = false

const clearPicTimer = () => {
  if (picTimer != null) {
    clearTimeout(picTimer)
    picTimer = null
  }
}

const handlePicError = () => {
  if (picUrl.value && !useRawPicUrl.value && displayUrl.value !== picUrl.value) {
    useRawPicUrl.value = true
    return
  }
  picUrl.value = null
}

const schedulePicLoad = () => {
  clearPicTimer()
  useRawPicUrl.value = false
  const track = props.track
  if (!track) {
    picUrl.value = null
    return
  }
  const cached = getCachedPic(track)
  const nextUrl = cached ?? (track.meta?.picUrl ?? null)
  if (picUrl.value !== nextUrl) picUrl.value = nextUrl
  if (cached !== undefined) return
  picTimer = setTimeout(() => {
    picTimer = null
    void loadPic(track).then(pic => {
      if (isUnmounted || props.track?.id !== track.id) return
      if (pic) picUrl.value = pic
    })
  }, 50)
}

// ---- positioning ----
const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max))
const positiveOr = (value: number, fallback: number) => value > 0 ? value : fallback

const updatePanelPosition = () => {
  const vw = window.innerWidth
  const vh = window.innerHeight
  const w = panelSize.value.width || FALLBACK_PANEL_WIDTH
  const h = panelSize.value.height || FALLBACK_PANEL_HEIGHT
  let left = props.x
  if (left + w > vw - VIEWPORT_GAP) left = props.x - w
  let top = props.y
  if (top + h > vh - VIEWPORT_GAP) top = vh - VIEWPORT_GAP - h
  panelPosition.value = {
    left: clamp(left, VIEWPORT_GAP, vw - VIEWPORT_GAP - w),
    top: clamp(top, VIEWPORT_GAP, vh - VIEWPORT_GAP - h),
  }
}

const updateSubPosition = () => {
  const rowEl = artistRowRef.value
  const panelEl = panelRef.value
  if (!rowEl || !panelEl) return
  const rowRect = rowEl.getBoundingClientRect()
  const panelRect = panelEl.getBoundingClientRect()
  const vw = window.innerWidth
  const vh = window.innerHeight
  const subEl = subPanelRef.value
  const sw = positiveOr(subEl?.offsetWidth ?? 0, positiveOr(subSize.value.width, FALLBACK_SUB_WIDTH))
  const sh = positiveOr(subEl?.offsetHeight ?? 0, positiveOr(subSize.value.height, FALLBACK_SUB_HEIGHT))

  let left = panelRect.right + PANEL_GAP
  if (left + sw > vw - VIEWPORT_GAP) {
    const flipped = panelRect.left - sw - PANEL_GAP
    left = flipped >= VIEWPORT_GAP ? flipped : vw - VIEWPORT_GAP - sw
  }
  let top = rowRect.top - 6
  if (top + sh > vh - VIEWPORT_GAP) top = vh - VIEWPORT_GAP - sh
  subPosition.value = {
    left: clamp(left, VIEWPORT_GAP, vw - VIEWPORT_GAP - sw),
    top: clamp(top, VIEWPORT_GAP, vh - VIEWPORT_GAP - sh),
  }
}

const measureAndPosition = async() => {
  await nextTick()
  if (!props.show) return
  const panelEl = panelRef.value
  if (panelEl) {
    panelSize.value = {
      width: positiveOr(panelEl.offsetWidth, FALLBACK_PANEL_WIDTH),
      height: positiveOr(panelEl.offsetHeight, FALLBACK_PANEL_HEIGHT),
    }
  }
  updatePanelPosition()
  if (subOpen.value) {
    const subEl = subPanelRef.value
    if (subEl) {
      subSize.value = {
        width: positiveOr(subEl.offsetWidth, FALLBACK_SUB_WIDTH),
        height: positiveOr(subEl.offsetHeight, FALLBACK_SUB_HEIGHT),
      }
    }
    updateSubPosition()
  }
}

// ---- submenu hover/click ----
let subCloseTimer: ReturnType<typeof setTimeout> | null = null

const clearSubCloseTimer = () => {
  if (subCloseTimer != null) {
    clearTimeout(subCloseTimer)
    subCloseTimer = null
  }
}

const scheduleSubClose = () => {
  clearSubCloseTimer()
  subCloseTimer = setTimeout(() => {
    subCloseTimer = null
    subOpen.value = false
  }, SUB_CLOSE_DELAY)
}

const openSub = () => {
  clearSubCloseTimer()
  if (!hasMultiArtist.value) return
  if (!subOpen.value) {
    subOpen.value = true
    void measureAndPosition()
  }
}

const closeSubNow = () => {
  clearSubCloseTimer()
  subOpen.value = false
}

const handleArtistEnter = () => {
  if (!hasMultiArtist.value) return
  openSub()
}

const handleArtistClick = () => {
  if (hasMultiArtist.value) {
    if (subOpen.value) closeSubNow()
    else openSub()
    return
  }
  const name = artistList.value[0]
  if (name) selectArtist(name)
}

const selectArtist = (artistName: string) => {
  closeSubNow()
  emit('update:show', false)
  emit('open-artist', artistName)
}

// ---- actions ----
const invoke = (action: MenuAction) => {
  closeSubNow()
  emit('update:show', false)
  switch (action) {
    case 'play':
      emit('play')
      break
    case 'play-next':
      emit('play-next')
      break
    case 'add-to-queue':
      emit('add-to-queue')
      break
    case 'toggle-like':
      emit('toggle-like')
      break
    case 'add-to-playlist':
      emit('add-to-playlist')
      break
    case 'move-to':
      emit('move-to')
      break
    case 'download':
      emit('download')
      break
    case 'toggle-source':
      emit('toggle-source')
      break
    case 'copy-name':
      emit('copy-name')
      break
    case 'open-album':
      if (props.canOpenAlbum) emit('open-album')
      break
    case 'remove':
      emit('remove')
      break
  }
}

// ---- dismissal ----
const handlePointerDown = (event: PointerEvent) => {
  const target = event.target as Node | null
  if (!target) return
  if ((panelRef.value?.contains(target) ?? false) || (subPanelRef.value?.contains(target) ?? false)) return
  closeSubNow()
  emit('update:show', false)
}

const handleKeyDown = (event: KeyboardEvent) => {
  if (event.key !== 'Escape') return
  if (subOpen.value) {
    closeSubNow()
    return
  }
  emit('update:show', false)
}

const handleResize = () => {
  closeSubNow()
  emit('update:show', false)
}

const handleWindowBlur = () => {
  closeSubNow()
  emit('update:show', false)
}

const handleScroll = (event: Event) => {
  const target = event.target
  if (target instanceof Node && ((panelRef.value?.contains(target) ?? false) || (subPanelRef.value?.contains(target) ?? false))) return
  closeSubNow()
  emit('update:show', false)
}

let listenersAttached = false

const addListeners = () => {
  if (listenersAttached) return
  listenersAttached = true
  window.addEventListener('pointerdown', handlePointerDown, true)
  window.addEventListener('keydown', handleKeyDown)
  window.addEventListener('resize', handleResize)
  window.addEventListener('blur', handleWindowBlur)
  window.addEventListener('scroll', handleScroll, true)
}

const removeListeners = () => {
  if (!listenersAttached) return
  listenersAttached = false
  window.removeEventListener('pointerdown', handlePointerDown, true)
  window.removeEventListener('keydown', handleKeyDown)
  window.removeEventListener('resize', handleResize)
  window.removeEventListener('blur', handleWindowBlur)
  window.removeEventListener('scroll', handleScroll, true)
}

watch(() => props.show, show => {
  if (show) {
    addListeners()
    schedulePicLoad()
    closeSubNow()
    updatePanelPosition()
    void measureAndPosition()
  } else {
    removeListeners()
    closeSubNow()
  }
}, { immediate: true })

watch(() => [
  props.x,
  props.y,
  props.track,
  props.showLikeAction,
  props.showAddToPlaylist,
  props.showMoveTo,
  props.showDownload,
  props.showToggleSource,
  props.showCopyName,
  props.canOpenAlbum,
  props.showRemove,
  artistList.value.length,
], () => {
  if (!props.show) return
  updatePanelPosition()
  void measureAndPosition()
})

watch(() => props.track?.id, () => {
  if (props.show) schedulePicLoad()
})

watch(() => subOpen.value, open => {
  if (!open) return
  void nextTick(() => {
    const subEl = subPanelRef.value
    if (subEl) {
      subSize.value = {
        width: positiveOr(subEl.offsetWidth, FALLBACK_SUB_WIDTH),
        height: positiveOr(subEl.offsetHeight, FALLBACK_SUB_HEIGHT),
      }
    }
    updateSubPosition()
  })
})

onBeforeUnmount(() => {
  isUnmounted = true
  removeListeners()
  clearSubCloseTimer()
  clearPicTimer()
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.panel {
  position: fixed;
  z-index: 9500;
  width: 248px;
  max-height: calc(100vh - 16px);
  overflow-y: auto;
  padding: 6px 0;
  border-radius: 14px;
  box-sizing: border-box;
  background-color: #ffffff;
  border: 1px solid rgba(11, 11, 13, 0.08);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.16);
  color: var(--ym-ink, #0b0b0d);
  font-family: inherit;
  user-select: none;
  -webkit-user-select: none;

  :global(html.theme-dark) & {
    background-color: #17171a;
    border-color: rgba(255, 255, 255, 0.08);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.52);
  }
}

.subPanel {
  position: fixed;
  z-index: 9501;
  min-width: 184px;
  max-width: 240px;
  max-height: 280px;
  overflow-y: auto;
  padding: 6px 0;
  border-radius: 14px;
  box-sizing: border-box;
  background-color: #ffffff;
  border: 1px solid rgba(11, 11, 13, 0.08);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.16);
  color: var(--ym-ink, #0b0b0d);
  font-family: inherit;
  user-select: none;
  -webkit-user-select: none;

  :global(html.theme-dark) & {
    background-color: #17171a;
    border-color: rgba(255, 255, 255, 0.08);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.52);
  }
}

.header {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 14px 10px;
}

.cover {
  flex: none;
  width: 36px;
  height: 36px;
  border-radius: 6px;
  overflow: hidden;
  background-color: var(--ym-raised, #e4e4e7);
}

.coverImg {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.coverEmpty {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  color: var(--ym-muted, #52525b);
}

.meta {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.title {
  font-size: 14px;
  font-weight: 700;
  line-height: 1.3;
  color: var(--ym-ink, #0b0b0d);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.subtitle {
  font-size: 12px;
  font-weight: 500;
  line-height: 1.3;
  color: var(--ym-muted, #52525b);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.divider {
  height: 1px;
  margin: 4px 12px;
  background-color: var(--ym-line, rgba(11, 11, 13, 0.065));
}

.row {
  display: flex;
  align-items: center;
  gap: 10px;
  width: calc(100% - 12px);
  height: 34px;
  margin: 0 6px;
  padding: 0 10px;
  box-sizing: border-box;
  border: none;
  border-radius: 8px;
  background-color: transparent;
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  line-height: 1;
  color: var(--ym-ink, #0b0b0d);
  text-align: left;
  cursor: pointer;
  outline: none;
  -webkit-appearance: none;
  appearance: none;

  &:hover,
  &:focus-visible {
    background-color: var(--ym-surface, #f4f4f5);
  }

  &:focus-visible {
    box-shadow: inset 0 0 0 1.5px var(--ym-line-strong, rgba(11, 11, 13, 0.13));
  }

  :global(html.theme-dark) & {

    &:hover,
    &:focus-visible {
      background-color: #232327;
    }
  }
}

.rowActive {
  background-color: var(--ym-surface, #f4f4f5);

  :global(html.theme-dark) & {
    background-color: #232327;
  }
}

.rowDanger {
  color: #e5484d;

  .icon {
    color: #e5484d;
  }

  :global(html.theme-dark) & {
    color: #ff6b72;

    .icon {
      color: #ff6b72;
    }
  }
}

.icon {
  flex: none;
  color: var(--ym-muted, #52525b);
}

.heartLiked {
  color: var(--ym-heart, #ff5c7a);
}

.label {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.chevron {
  flex: none;
  margin-left: auto;
  color: var(--ym-muted, #52525b);
}

:global(.tcm-enter-active),
:global(.tcm-leave-active),
:global(.tcm-sub-enter-active),
:global(.tcm-sub-leave-active) {
  transition: opacity 160ms var(--motion-ease-out-cubic), transform 160ms var(--motion-ease-out-cubic);
}

:global(.tcm-enter-from),
:global(.tcm-leave-to) {
  opacity: 0;
  transform: translate3d(0, -4px, 0);
}

:global(.tcm-sub-enter-from),
:global(.tcm-sub-leave-to) {
  opacity: 0;
  transform: translate3d(-4px, 0, 0);
}

:global(html.disableAnimation .tcm-enter-active),
:global(html.disableAnimation .tcm-leave-active),
:global(html.disableAnimation .tcm-sub-enter-active),
:global(html.disableAnimation .tcm-sub-leave-active) {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  :global(.tcm-enter-active),
  :global(.tcm-leave-active),
  :global(.tcm-sub-enter-active),
  :global(.tcm-sub-leave-active) {
    transition: none;
  }
}
</style>
