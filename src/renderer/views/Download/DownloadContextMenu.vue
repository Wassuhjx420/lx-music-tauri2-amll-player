<template>
  <Teleport to="body">
    <Transition name="dcm">
      <div
        v-if="show && task"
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
            <div :class="$style.title" :title="musicInfo.name">{{ musicInfo.name }}</div>
            <div :class="$style.subtitle" :title="musicInfo.singer">{{ musicInfo.singer }}</div>
          </div>
        </div>

        <div :class="$style.divider" />

        <template v-for="(group, gIdx) in visibleGroups" :key="gIdx">
          <div v-if="gIdx > 0" :class="$style.divider" />
          <button
            v-for="item in group"
            :key="item.action"
            type="button"
            role="menuitem"
            :disabled="item.disabled"
            :class="[$style.row, { [$style.rowDanger]: item.action === 'remove' }]"
            @click="handleSelect(item)"
          >
            <component :is="iconFor(item.action)" :class="$style.icon" :size="16" :stroke-width="2" aria-hidden="true" />
            <span :class="$style.label">{{ item.name }}</span>
          </button>
        </template>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from '@common/utils/vueTools'
import {
  Disc3,
  ExternalLink,
  FolderOpen,
  ListPlus,
  Pause,
  Play,
  Plus,
  Search,
  Trash2,
} from '@lucide/vue'
import { getCachedPic, loadPic, toThumbPicUrl } from '@renderer/components/common/musicPicLoader'

export interface DownloadMenuItem {
  name: string
  action: string
  hide?: boolean
  disabled?: boolean
}

const props = withDefaults(defineProps<{
  show: boolean
  x: number
  y: number
  task: LX.Download.ListItem | null
  menus: DownloadMenuItem[]
}>(), {
  task: null,
  menus: () => [],
})

const emit = defineEmits<{
  'update:show': [value: boolean]
  'select': [item: DownloadMenuItem]
}>()

const VIEWPORT_GAP = 8
const FALLBACK_WIDTH = 240
const FALLBACK_HEIGHT = 320

const panelRef = ref<HTMLElement | null>(null)
const panelPosition = ref({ left: 0, top: 0 })
const panelSize = ref({ width: FALLBACK_WIDTH, height: FALLBACK_HEIGHT })

const musicInfo = computed(() => props.task?.metadata?.musicInfo ?? { name: '', singer: '', id: '', source: 'local' } as unknown as LX.Music.MusicInfo)

const visibleGroups = computed<DownloadMenuItem[][]>(() => {
  const visible = props.menus.filter((item: DownloadMenuItem) => !item.hide)
  const primary = visible.filter((item: DownloadMenuItem) => ['play', 'start', 'pause', 'playLater'].includes(item.action))
  const secondary = visible.filter((item: DownloadMenuItem) => ['file', 'addTo', 'sourceDetail', 'search'].includes(item.action))
  const danger = visible.filter((item: DownloadMenuItem) => item.action === 'remove')
  return [primary, secondary, danger].filter(group => group.length > 0)
})

const iconFor = (action: string) => {
  switch (action) {
    case 'play':
    case 'start':
      return Play
    case 'pause':
      return Pause
    case 'playLater':
      return ListPlus
    case 'file':
      return FolderOpen
    case 'addTo':
      return Plus
    case 'sourceDetail':
      return ExternalLink
    case 'search':
      return Search
    case 'remove':
      return Trash2
    default:
      return Play
  }
}

const panelStyle = computed(() => ({
  left: `${panelPosition.value.left}px`,
  top: `${panelPosition.value.top}px`,
}))

// Cover image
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
  const track = props.task?.metadata?.musicInfo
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
      if (isUnmounted || props.task?.metadata?.musicInfo?.id !== track.id) return
      if (pic) picUrl.value = pic
    })
  }, 50)
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max))

const updatePosition = () => {
  const vw = window.innerWidth
  const vh = window.innerHeight
  const w = panelSize.value.width || FALLBACK_WIDTH
  const h = panelSize.value.height || FALLBACK_HEIGHT
  let left = props.x
  if (left + w > vw - VIEWPORT_GAP) left = props.x - w
  let top = props.y
  if (top + h > vh - VIEWPORT_GAP) top = vh - VIEWPORT_GAP - h
  panelPosition.value = {
    left: clamp(left, VIEWPORT_GAP, vw - VIEWPORT_GAP - w),
    top: clamp(top, VIEWPORT_GAP, vh - VIEWPORT_GAP - h),
  }
}

const measureAndPosition = async() => {
  await nextTick()
  if (!props.show) return
  const el = panelRef.value
  if (el) {
    panelSize.value = {
      width: el.offsetWidth || FALLBACK_WIDTH,
      height: el.offsetHeight || FALLBACK_HEIGHT,
    }
  }
  updatePosition()
}

const handleSelect = (item: DownloadMenuItem) => {
  if (item.disabled) return
  emit('update:show', false)
  emit('select', item)
}

const close = () => {
  emit('update:show', false)
}

const handlePointerDown = (event: PointerEvent) => {
  const target = event.target as Node | null
  if (target && (panelRef.value?.contains(target) ?? false)) return
  close()
}

const handleKeyDown = (event: KeyboardEvent) => {
  if (event.key === 'Escape') close()
}

const handleScroll = (event: Event) => {
  const target = event.target
  if (target instanceof Node && (panelRef.value?.contains(target) ?? false)) return
  close()
}

let listenersAttached = false
const addListeners = () => {
  if (listenersAttached) return
  listenersAttached = true
  window.addEventListener('pointerdown', handlePointerDown, true)
  window.addEventListener('keydown', handleKeyDown)
  window.addEventListener('resize', close)
  window.addEventListener('blur', close)
  window.addEventListener('scroll', handleScroll, true)
}

const removeListeners = () => {
  if (!listenersAttached) return
  listenersAttached = false
  window.removeEventListener('pointerdown', handlePointerDown, true)
  window.removeEventListener('keydown', handleKeyDown)
  window.removeEventListener('resize', close)
  window.removeEventListener('blur', close)
  window.removeEventListener('scroll', handleScroll, true)
}

watch(() => props.show, show => {
  if (show) {
    addListeners()
    schedulePicLoad()
    updatePosition()
    void measureAndPosition()
  } else {
    removeListeners()
  }
}, { immediate: true })

watch(() => [props.x, props.y, props.task?.id, props.menus], () => {
  if (!props.show) return
  updatePosition()
  void measureAndPosition()
})

onBeforeUnmount(() => {
  isUnmounted = true
  removeListeners()
  clearPicTimer()
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.panel {
  position: fixed;
  z-index: 9500;
  width: 240px;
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
  .mixin-ellipsis-1();
}

.subtitle {
  font-size: 12px;
  font-weight: 500;
  line-height: 1.3;
  color: var(--ym-muted, #52525b);
  .mixin-ellipsis-1();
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
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover:not(:disabled),
  &:focus-visible:not(:disabled) {
    background-color: var(--ym-surface, #f4f4f5);
  }

  &:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  :global(html.theme-dark) & {
    &:hover:not(:disabled),
    &:focus-visible:not(:disabled) {
      background-color: #232327;
    }
  }
}

.rowDanger {
  color: #e5484d;

  &:hover:not(:disabled),
  &:focus-visible:not(:disabled) {
    background-color: rgba(229, 72, 77, 0.1);
  }
}

.icon {
  flex: none;
  opacity: 0.85;
}

.label {
  flex: 1;
  min-width: 0;
  .mixin-ellipsis-1();
}

:global(.dcm-enter-active) {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
}

:global(.dcm-leave-active) {
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

:global(.dcm-enter-from),
:global(.dcm-leave-to) {
  opacity: 0;
}

:global(:root.disableAnimation) :global(.dcm-enter-active),
:global(:root.disableAnimation) :global(.dcm-leave-active) {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  :global(.dcm-enter-active),
  :global(.dcm-leave-active) {
    transition: none;
  }
}
</style>
