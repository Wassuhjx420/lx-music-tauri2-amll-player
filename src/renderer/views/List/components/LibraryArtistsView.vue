<template>
  <div :class="$style.artistsRoot">
    <div
      v-if="artists.length"
      ref="scrollRef"
      v-scroll-edge-fade
      class="scroll"
      :class="$style.scrollArea"
      @scroll.passive="handleScroll"
    >
      <div :class="$style.cloudCanvas" :style="{ height: `${totalHeight}px` }">
        <button
          v-for="node in visibleNodes"
          :key="node.artist.id"
          type="button"
          :class="[$style.artistNode, { [$style.artistPlaying]: isPlayingArtist(node.artist) }]"
          :style="{
            width: `${cellWidth}px`,
            transform: `translate3d(${node.x}px, ${node.y}px, 0)`,
          }"
          @click="handleOpenArtist(node.artist)"
          @contextmenu.prevent="handleContextMenu($event, node.artist)"
        >
          <span :class="$style.avatarRing" :style="{ width: `${circleSize}px`, height: `${circleSize}px` }">
            <img
              v-if="getArtistImage(node.artist)"
              :src="getArtistImage(node.artist)!"
              :alt="node.artist.name"
              :class="$style.avatarImg"
              loading="lazy"
              decoding="async"
              @error="handleImageError(node.artist.id)"
            >
            <span
              v-else
              :class="$style.avatarFallback"
              :style="{ background: getFallbackGradient(node.artist.name) }"
              aria-hidden="true"
            >
              {{ getInitialChar(node.artist.name) }}
            </span>
          </span>
          <span :class="$style.artistName" :title="node.artist.name">{{ node.artist.name }}</span>
        </button>
      </div>
    </div>

    <div v-else :class="$style.emptyState">
      <div :class="$style.emptyTitle">还没有艺人</div>
      <button type="button" :class="$style.emptyCta" @click="emit('open-discover')">
        去发现
      </button>
    </div>

    <base-menu
      v-model="menuVisible"
      :menus="contextMenus"
      :xy="menuLocation"
      @menu-click="handleMenuAction"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { useRouter } from '@common/utils/vueRouter'
import { playMusicInfo } from '@renderer/store/player/state'
import {
  queueArtistAvatarFetch,
  removeLibraryArtist,
  toggleLibraryArtist,
} from '@renderer/store/library'

const FALLBACK_GRADIENTS = [
  'linear-gradient(135deg, #334155, #1e293b)',
  'linear-gradient(135deg, #4c1d95, #1e1b4b)',
  'linear-gradient(135deg, #0f766e, #134e4a)',
  'linear-gradient(135deg, #9a3412, #431407)',
  'linear-gradient(135deg, #1d4ed8, #1e3a8a)',
  'linear-gradient(135deg, #9d174d, #500724)',
  'linear-gradient(135deg, #3f6212, #1a2e05)',
  'linear-gradient(135deg, #6d28d9, #3b0764)',
]

// Organic wave-stagger pattern matching YesPlayMusic's circular artist constellation
const COLUMN_STAGGER = [44, 0, 56, 12, 48, 4, 52, 18, 42]

const ROW_STEP = 166
const HORIZONTAL_PADDING = 36
const TOP_PADDING = 14
const OVERSCAN_PX = 380

const props = defineProps<{
  artists: LX.Library.ResolvedLibraryArtist[]
  active: boolean
}>()

const emit = defineEmits<{
  'open-discover': []
}>()

const router = useRouter()
const scrollRef = ref<HTMLElement | null>(null)
const containerWidth = ref(1120)
const viewportHeight = ref(680)
const scrollTop = ref(0)
const brokenImages = reactive<Record<string, boolean>>({})

const menuVisible = ref(false)
const menuLocation = ref({ x: 0, y: 0 })
const menuTarget = ref<LX.Library.ResolvedLibraryArtist | null>(null)

let resizeObserver: ResizeObserver | null = null
let scrollRafId: number | null = null

const colCount = computed(() => {
  const usable = Math.max(360, containerWidth.value - HORIZONTAL_PADDING * 2)
  return Math.max(3, Math.min(9, Math.floor(usable / 138)))
})

const cellWidth = computed(() => {
  const usable = Math.max(360, containerWidth.value - HORIZONTAL_PADDING * 2)
  return Math.floor(usable / colCount.value)
})

const circleSize = computed(() => {
  return Math.max(88, Math.min(116, cellWidth.value - 22))
})

const totalRows = computed(() => {
  if (!props.artists.length) return 0
  return Math.ceil(props.artists.length / colCount.value)
})

const totalHeight = computed(() => {
  if (!totalRows.value) return 0
  return TOP_PADDING + totalRows.value * ROW_STEP + 64 + 110
})

const visibleNodes = computed(() => {
  const list = props.artists
  const cols = colCount.value
  const cWidth = cellWidth.value
  if (!list.length || cols <= 0) return []

  const minY = Math.max(0, scrollTop.value - OVERSCAN_PX)
  const maxY = scrollTop.value + viewportHeight.value + OVERSCAN_PX

  const startRow = Math.max(0, Math.floor((minY - TOP_PADDING - 60) / ROW_STEP))
  const endRow = Math.min(totalRows.value - 1, Math.ceil((maxY - TOP_PADDING) / ROW_STEP))

  const nodes: Array<{ artist: LX.Library.ResolvedLibraryArtist, x: number, y: number }> = []
  for (let row = startRow; row <= endRow; row++) {
    for (let col = 0; col < cols; col++) {
      const idx = row * cols + col
      if (idx >= list.length) break
      const stagger = COLUMN_STAGGER[col % COLUMN_STAGGER.length]
      const x = HORIZONTAL_PADDING + col * cWidth
      const y = TOP_PADDING + row * ROW_STEP + stagger
      nodes.push({ artist: list[idx], x, y })
    }
  }
  return nodes
})

// Background low-concurrency avatar fetch ONLY for visible artists that lack a cached real avatar
watch(
  () => [props.active, visibleNodes.value.map(n => n.artist.id).join(',')] as const,
  ([active]) => {
    if (!active) return
    for (const node of visibleNodes.value) {
      const artist = node.artist
      if (!artist.avatarUrl && artist.source !== 'local') {
        queueArtistAvatarFetch({
          source: artist.source,
          name: artist.name,
          singerId: artist.singerId,
        })
      }
    }
  },
  { immediate: true },
)

const playingArtistSet = computed(() => {
  const info = playMusicInfo.musicInfo
  if (!info) return new Set<string>()
  const singer = 'progress' in info ? info.metadata.musicInfo.singer : info.singer
  const set = new Set<string>()
  for (const part of (singer || '').split(/、|\/|&|,\s+/)) {
    const clean = part.trim().toLowerCase()
    if (clean) set.add(clean)
  }
  return set
})

const isPlayingArtist = (artist: LX.Library.ResolvedLibraryArtist) => {
  return playingArtistSet.value.has(artist.name.trim().toLowerCase())
}

const getArtistImage = (artist: LX.Library.ResolvedLibraryArtist): string | null => {
  if (brokenImages[artist.id]) return null
  if (artist.avatarUrl) return artist.avatarUrl
  if (artist.fallbackCoverUrl) return artist.fallbackCoverUrl
  return null
}

const handleImageError = (id: string) => {
  brokenImages[id] = true
}

const getInitialChar = (name: string) => {
  const trimmed = (name || '').trim()
  return trimmed ? trimmed[0].toUpperCase() : '?'
}

const getFallbackGradient = (name: string) => {
  let hash = 0
  for (let i = 0; i < name.length; i++) {
    hash = ((hash << 5) - hash + name.charCodeAt(i)) | 0
  }
  return FALLBACK_GRADIENTS[Math.abs(hash) % FALLBACK_GRADIENTS.length]
}

const handleOpenArtist = (artist: LX.Library.ResolvedLibraryArtist) => {
  if (artist.source === 'local') return
  const query: Record<string, string> = {
    source: artist.source,
    name: artist.name,
  }
  if (artist.singerId) query.id = artist.singerId
  void router.push({
    path: '/singer/detail',
    query,
  })
}

const contextMenus = computed(() => {
  const artist = menuTarget.value
  if (!artist) return []
  return [
    { action: 'open', name: '打开艺人主页', hide: artist.source === 'local' },
    { action: 'toggleSave', name: artist.isSaved ? '取消收藏艺人' : '收藏艺人', hide: artist.source === 'local' },
  ]
})

const handleContextMenu = (e: MouseEvent, artist: LX.Library.ResolvedLibraryArtist) => {
  menuTarget.value = artist
  menuLocation.value = { x: e.clientX, y: e.clientY }
  menuVisible.value = true
}

const handleMenuAction = async(item: { action: string } | null) => {
  menuVisible.value = false
  const artist = menuTarget.value
  if (!item || !artist) return
  if (item.action === 'open') {
    handleOpenArtist(artist)
    return
  }
  if (item.action === 'toggleSave') {
    if (artist.isSaved) {
      await removeLibraryArtist(artist.id)
    } else {
      await toggleLibraryArtist({
        id: artist.id,
        source: artist.source,
        singerId: artist.singerId ?? null,
        name: artist.name,
        avatarUrl: artist.avatarUrl ?? artist.fallbackCoverUrl ?? null,
        addedAt: Date.now(),
      })
    }
  }
}

const handleScroll = () => {
  if (scrollRafId != null) return
  scrollRafId = window.requestAnimationFrame(() => {
    scrollRafId = null
    if (scrollRef.value) {
      scrollTop.value = scrollRef.value.scrollTop
    }
  })
}

onMounted(() => {
  const el = scrollRef.value
  if (el) {
    containerWidth.value = el.clientWidth || 1120
    viewportHeight.value = el.clientHeight || 680
    if (typeof ResizeObserver !== 'undefined') {
      resizeObserver = new ResizeObserver(() => {
        if (!scrollRef.value) return
        containerWidth.value = scrollRef.value.clientWidth || 1120
        viewportHeight.value = scrollRef.value.clientHeight || 680
      })
      resizeObserver.observe(el)
    }
  }
})

onBeforeUnmount(() => {
  if (scrollRafId != null) {
    window.cancelAnimationFrame(scrollRafId)
    scrollRafId = null
  }
  resizeObserver?.disconnect()
  resizeObserver = null
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.artistsRoot {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  contain: layout style paint;
}

.scrollArea {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
}

.cloudCanvas {
  position: relative;
  width: 100%;
}

.artistNode {
  position: absolute;
  top: 0;
  left: 0;
  padding: 0 6px;
  box-sizing: border-box;
  border: none;
  background: transparent;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 9px;
  color: var(--color-font);
  cursor: pointer;
  user-select: none;

  &:hover {
    .avatarImg {
      transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1);
    }

    .avatarRing {
      box-shadow: 0 10px 26px rgba(0, 0, 0, 0.34);
    }

    .artistName {
      opacity: 1;
    }
  }

  &.artistPlaying {
    .avatarRing {
      box-shadow: 0 0 0 2.5px var(--color-primary), 0 8px 22px rgba(0, 0, 0, 0.28);
    }

    .artistName {
      color: var(--color-primary);
      opacity: 1;
    }
  }
}

.avatarRing {
  display: block;
  border-radius: 50%;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  background-color: var(--color-button-background);
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
  transition: box-shadow var(--motion-dur-fast) var(--motion-ease-out);
}

.avatarImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  backface-visibility: hidden;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition: transform var(--motion-dur-fast) var(--motion-ease-out);
}

.avatarFallback {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: rgba(255, 255, 255, 0.9);
  font-size: 32px;
  font-weight: 700;
}

.artistName {
  max-width: 100%;
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.3;
  color: var(--color-font);
  opacity: 0.86;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: center;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);
}

.emptyState {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 16px;
  padding-bottom: 64px;
}

.emptyTitle {
  font-size: 20px;
  font-weight: 700;
  color: var(--color-font);
}

.emptyCta {
  height: 36px;
  padding: 0 22px;
  border: none;
  border-radius: 999px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}
</style>
