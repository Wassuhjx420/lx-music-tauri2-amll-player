<template>
  <div :class="$style.songsRoot">
    <div v-if="tracks.length" :class="$style.actionBar">
      <div :class="$style.actionLeft">
        <button type="button" :class="$style.playBtn" @click="handlePlayAll">
          <Play :size="15" fill="currentColor" :stroke-width="2" aria-hidden="true" />
          <span>播放</span>
        </button>
        <button type="button" :class="$style.shuffleBtn" @click="handleShuffleAll">
          <Shuffle :size="15" :stroke-width="2" aria-hidden="true" />
          <span>随机播放</span>
        </button>
        <div :class="$style.filterBox">
          <Search :size="14" :stroke-width="2" :class="$style.filterIcon" aria-hidden="true" />
          <input
            v-model="filterQuery"
            type="text"
            :class="$style.filterInput"
            placeholder="筛选歌曲、艺人或专辑"
            aria-label="筛选歌曲"
            ignore-tip
          >
          <button
            v-if="filterQuery"
            type="button"
            :class="$style.clearFilterBtn"
            aria-label="清空筛选"
            ignore-tip
            @click="filterQuery = ''"
          >
            <X :size="13" :stroke-width="2.2" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div v-if="totalDurationLabel" :class="$style.durationLabel">
        {{ totalDurationLabel }}
      </div>
    </div>

    <div v-if="tracks.length" :class="$style.bodyWrap">
      <div
        ref="scrollRef"
        v-scroll-edge-fade
        class="scroll"
        :class="$style.scrollArea"
        @scroll.passive="handleScroll"
      >
        <div v-if="flatRows.length" :class="$style.virtualCanvas" :style="{ height: `${totalHeight}px` }">
          <template v-for="row in visibleRows" :key="row.key">
            <div
              v-if="row.kind === 'header'"
              :class="$style.groupHeader"
              :style="{ transform: `translate3d(0, ${row.top}px, 0)` }"
            >
              <span :class="$style.groupTitle">{{ row.label }}</span>
              <span :class="$style.groupCount">{{ row.count }} 首</span>
            </div>

            <div
              v-else
              :class="[
                $style.trackRow,
                {
                  [$style.trackRowPlaying]: isTrackPlaying(row.track),
                  [$style.trackRowMenuOpen]: menuVisible && menuTarget?.track.id === row.track.id,
                },
              ]"
              :style="{ transform: `translate3d(0, ${row.top}px, 0)` }"
              @dblclick="handlePlayTrack(row.originalIndex)"
              @contextmenu.prevent="handleRowContextMenu($event, row.track, row.originalIndex)"
            >
              <div :class="$style.indexCell">
                <span :class="$style.indexNum">
                  <PlayingBars v-if="isTrackPlaying(row.track)" :playing="isPlay" :size="14" />
                  <template v-else>{{ row.displayIndex + 1 }}</template>
                </span>
                <button
                  type="button"
                  :class="$style.rowPlayBtn"
                  aria-label="播放歌曲"
                  ignore-tip
                  @click.stop="handlePlayTrack(row.originalIndex)"
                >
                  <Play :size="14" fill="currentColor" :stroke-width="2" aria-hidden="true" />
                </button>
              </div>

              <div :class="$style.mainCell">
                <div :class="$style.coverBox">
                  <img
                    v-if="getThumbUrl(row.track.meta?.picUrl) && !failedCoverKeys.has(row.key)"
                    :src="getThumbUrl(row.track.meta?.picUrl)"
                    :alt="row.track.name"
                    :class="$style.coverImg"
                    loading="lazy"
                    decoding="async"
                    @error="handleCoverError(row.key)"
                  >
                  <div v-else :class="$style.coverFallback" aria-hidden="true">
                    <Music2 :size="16" :stroke-width="1.8" />
                  </div>
                </div>
                <div :class="$style.titleBlock">
                  <div :class="$style.trackName" :title="row.track.name">{{ row.track.name }}</div>
                  <div :class="$style.artistPlain">
                    <common-singer-links
                      v-if="row.track.singer"
                      :source="row.track.source"
                      :singer="row.track.singer"
                    />
                    <template v-else>未知艺人</template>
                  </div>
                </div>
              </div>

              <div :class="$style.albumCell">
                <button
                  v-if="canOpenAlbum(row.track)"
                  type="button"
                  :class="$style.albumLink"
                  :title="row.track.meta?.albumName"
                  @click.stop="handleOpenAlbum(row.track)"
                >
                  {{ row.track.meta?.albumName }}
                </button>
                <span v-else :class="$style.albumPlain" :title="row.track.meta?.albumName">
                  {{ row.track.meta?.albumName || '' }}
                </span>
              </div>

              <div :class="$style.dateCell">
                {{ formatAddedDate(row.track.addedAt) }}
              </div>

              <div :class="$style.trailingCell">
                <button
                  type="button"
                  :class="[$style.heartBtn, isTrackLiked(row.track.id) ? null : $style.heartBtnUnliked]"
                  :aria-label="isTrackLiked(row.track.id) ? '取消喜欢' : '重新喜欢'"
                  @click.stop="handleToggleLikeTrack(row.track)"
                >
                  <Heart
                    :size="15"
                    :fill="isTrackLiked(row.track.id) ? 'currentColor' : 'none'"
                    :stroke-width="1.9"
                    aria-hidden="true"
                  />
                </button>
                <span :class="$style.intervalText">{{ row.track.interval || '--:--' }}</span>
              </div>
            </div>
          </template>
        </div>

        <div v-else :class="$style.emptyFilter">
          没有匹配“{{ filterQuery }}”的歌曲
        </div>
      </div>

      <div v-if="scrubberMarkers.length > 0 && flatRows.length > 10" :class="$style.scrubberDock">
        <LibraryYearScrubber
          :markers="scrubberMarkers"
          :scroll-ratio="scrollRatio"
          :label-at="getScrubberHoverLabel"
          @scrub="handleScrub"
        />
      </div>
    </div>

    <div v-else :class="$style.emptyState">
      <div :class="$style.emptyTitle">还没有喜欢的歌曲</div>
      <button type="button" :class="$style.emptyCta" @click="emit('open-discover')">
        去发现
      </button>
    </div>

    <TrackContextMenu
      v-model:show="menuVisible"
      :x="menuLocation.x"
      :y="menuLocation.y"
      :track="menuTarget?.track ?? null"
      :liked="isMenuTrackLiked"
      :show-like-action="true"
      :show-add-to-playlist="true"
      :show-download="menuCanDownload"
      :show-toggle-source="menuCanToggleSource"
      :show-copy-name="true"
      :can-open-album="menuCanOpenAlbum"
      @play="handleMenuPlay"
      @add-to-queue="handleMenuAddToQueue"
      @toggle-like="handleMenuToggleLike"
      @add-to-playlist="handleMenuAddToPlaylist"
      @download="handleMenuDownload"
      @toggle-source="handleMenuToggleSource"
      @copy-name="handleMenuCopyName"
      @open-album="handleMenuOpenAlbum"
      @open-artist="handleMenuOpenArtist"
    />

    <common-list-add-modal
      v-model:show="showAddModal"
      :music-info="modalTrack"
      :exclude-list-id="[LIST_IDS.LOVE]"
    />

    <common-download-modal
      v-model:show="showDownloadModal"
      :music-info="downloadTrack"
      :list-id="LIST_IDS.LOVE"
    />

    <MusicToggleModal
      v-model:show="showToggleSourceModal"
      :music-info="toggleSourceTrack ?? undefined"
      @toggle="handleConfirmToggleSource"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { Heart, Music2, Play, Search, Shuffle, X } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { arrShuffle } from '@common/utils/common'
import { isPlay, playMusicInfo } from '@renderer/store/player/state'
import { addTempPlayList } from '@renderer/store/player/action'
import { addListMusics, removeListMusics, setTempList, updateListMusicsPosition } from '@renderer/store/list/action'
import {
  cancelPendingUnlike,
  flushPendingUnlikes,
  isPendingUnlike,
  markPendingUnlike,
  prunePendingUnlikes,
} from '@renderer/store/library/pendingUnlike'
import { playListById } from '@renderer/core/player'
import { playList } from '@renderer/core/player/action'
import { showToast } from '@renderer/utils/toast'
import { clipboardWriteText } from '@common/utils/electron'
import { formatMusicName } from '@renderer/utils/index'
import { appSetting } from '@renderer/store/setting'
import { assertApiSupport } from '@renderer/store/utils'
import { dialog } from '@renderer/plugins/Dialog'
import { useI18n } from '@renderer/plugins/i18n'
import PlayingBars from '@renderer/components/common/PlayingBars.vue'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'
import TrackContextMenu from '@renderer/components/common/TrackContextMenu.vue'
import MusicToggleModal from '../MusicList/components/MusicToggleModal.vue'
import LibraryYearScrubber from './LibraryYearScrubber.vue'
import {
  comparePinyin,
  formatAddedDate,
  formatTotalDuration,
  getMonthGroupMeta,
  getSortInitial,
} from '../utils/librarySort'

export type LibrarySongSortBy = 'added' | 'title' | 'artist' | 'album'

interface HeaderRow {
  kind: 'header'
  key: string
  label: string
  count: number
  yearMarker: string
  hoverLabel: string
  top: number
  height: number
}

interface TrackRow {
  kind: 'track'
  key: string
  track: LX.Music.MusicInfo
  displayIndex: number
  originalIndex: number
  sectionHoverLabel: string
  top: number
  height: number
}

type VirtualRow = HeaderRow | TrackRow

interface ScrubberMarker {
  label: string
  ratio: number
  hoverLabel?: string
}

const HEADER_HEIGHT = 44
const TRACK_HEIGHT = 54
const OVERSCAN_PX = 440

const props = withDefaults(defineProps<{
  tracks: LX.Music.MusicInfo[]
  sortBy: LibrarySongSortBy
  sortAsc?: boolean
  scrollIndex?: number
  locateTrackId?: string
  locateToken?: number
  active: boolean
}>(), {
  sortAsc: true,
  scrollIndex: -1,
  locateTrackId: '',
  locateToken: 0,
})

const emit = defineEmits<{
  'open-discover': []
}>()

const route = useRoute()
const router = useRouter()
const scrollRef = ref<HTMLElement | null>(null)
const scrollTop = ref(0)
const viewportHeight = ref(680)
const filterQuery = ref('')

const menuVisible = ref(false)
const menuLocation = ref({ x: 0, y: 0 })
const menuTarget = ref<{ track: LX.Music.MusicInfo, originalIndex: number } | null>(null)
const menuCanOpenAlbum = computed(() => Boolean(menuTarget.value && canOpenAlbum(menuTarget.value.track)))
const showAddModal = ref(false)
const modalTrack = ref<LX.Music.MusicInfo | null>(null)

const t = useI18n()
const showDownloadModal = ref(false)
const downloadTrack = ref<LX.Music.MusicInfo | null>(null)
const showToggleSourceModal = ref(false)
const toggleSourceTrack = ref<LX.Music.MusicInfo | null>(null)

const menuCanDownload = computed(() => {
  const track = menuTarget.value?.track
  return !!track && !!appSetting['download.enable'] && track.source !== 'local' && assertApiSupport(track.source)
})
const menuCanToggleSource = computed(() => {
  const track = menuTarget.value?.track
  return !!track && track.source !== 'local'
})

let resizeObserver: ResizeObserver | null = null
let scrollRafId: number | null = null

const currentPlayingId = computed(() => {
  const info = playMusicInfo.musicInfo
  if (!info) return null
  return 'progress' in info ? info.metadata.musicInfo.id : info.id
})

const isTrackPlaying = (track: LX.Music.MusicInfo) => currentPlayingId.value === track.id

// 40x40 行封面走 120px 缩略图，减少带宽与主线程解码
const ROW_COVER_SIZE = 120
const failedCoverKeys = reactive(new Set<string>())
const getThumbUrl = (url?: string | null): string => (url ? toThumbPicUrl(url, ROW_COVER_SIZE) : '')
const handleCoverError = (rowKey: string) => {
  failedCoverKeys.add(rowKey)
}

// 取消喜欢采用全局共享的「延迟批量提交」：点击仅本地标记（心形立刻镂空、0ms 无闪烁），
// 离开页面 / 切 tab / 卸载时提交非正在播放歌曲的删除；正在播放歌曲延迟到切歌或退出时提交。
const flushNonPlayingUnlikes = () => {
  void flushPendingUnlikes({
    excludeIds: currentPlayingId.value ? [currentPlayingId.value] : [],
  })
}

watch(() => props.tracks, (tracks) => {
  const presentIds = new Set<string>(tracks.map((item: LX.Music.MusicInfo): string => item.id))
  prunePendingUnlikes(presentIds)
})

watch(() => props.active, (active) => {
  if (!active) flushNonPlayingUnlikes()
})

watch(() => route.fullPath, () => {
  flushNonPlayingUnlikes()
})

const isTrackLiked = (id: string) => !isPendingUnlike(id)
const isMenuTrackLiked = computed(() => {
  const target = menuTarget.value
  return target ? isTrackLiked(target.track.id) : false
})

const indexedTracks = computed(() => {
  const q = filterQuery.value.trim().toLowerCase()
  const out: Array<{ track: LX.Music.MusicInfo, originalIndex: number }> = []
  const tracks = props.tracks
  for (let i = 0; i < tracks.length; i++) {
    const track = tracks[i]
    if (q) {
      const hay = `${track.name} ${track.singer} ${track.meta?.albumName ?? ''}`.toLowerCase()
      if (!hay.includes(q)) continue
    }
    out.push({ track, originalIndex: i })
  }
  return out
})

const sortedEntries = computed(() => {
  const list = [...indexedTracks.value]
  const dir = props.sortAsc ? 1 : -1
  if (props.sortBy === 'added') {
    list.sort((a, b) => {
      const ta = a.track.addedAt ?? 0
      const tb = b.track.addedAt ?? 0
      if (ta !== tb) return tb - ta
      return a.originalIndex - b.originalIndex
    })
  } else if (props.sortBy === 'title') {
    list.sort((a, b) => dir * comparePinyin(a.track.name, b.track.name) || a.originalIndex - b.originalIndex)
  } else if (props.sortBy === 'artist') {
    list.sort((a, b) => dir * comparePinyin(a.track.singer, b.track.singer) || comparePinyin(a.track.name, b.track.name))
  } else if (props.sortBy === 'album') {
    list.sort((a, b) => dir * comparePinyin(a.track.meta?.albumName ?? '', b.track.meta?.albumName ?? '') || comparePinyin(a.track.name, b.track.name))
  }
  return list
})

const totalDurationLabel = computed(() => formatTotalDuration(indexedTracks.value.map(item => item.track)))

const layoutData = computed(() => {
  const entries = sortedEntries.value
  const rows: VirtualRow[] = []
  const markerMap = new Map<string, { topY: number, hoverLabel: string }>()

  let y = 0
  let currentGroupKey: string | null = null
  let currentHeader: HeaderRow | null = null

  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i]
    let groupKey: string
    let groupLabel: string
    let yearMarker: string
    let hoverLabel: string

    if (props.sortBy === 'added') {
      const meta = getMonthGroupMeta(entry.track.addedAt)
      groupKey = meta.key
      groupLabel = meta.label
      yearMarker = meta.yearMarker
      hoverLabel = meta.hoverLabel
    } else if (props.sortBy === 'title') {
      const initial = getSortInitial(entry.track.name)
      groupKey = initial
      groupLabel = initial
      yearMarker = initial
      hoverLabel = initial
    } else if (props.sortBy === 'artist') {
      const initial = getSortInitial(entry.track.singer)
      groupKey = initial
      groupLabel = initial
      yearMarker = initial
      hoverLabel = initial
    } else {
      const initial = getSortInitial(entry.track.meta?.albumName ?? '')
      groupKey = initial
      groupLabel = initial
      yearMarker = initial
      hoverLabel = initial
    }

    if (groupKey !== currentGroupKey) {
      currentGroupKey = groupKey
      currentHeader = {
        kind: 'header',
        key: `h:${groupKey}`,
        label: groupLabel,
        count: 0,
        yearMarker,
        hoverLabel,
        top: y,
        height: HEADER_HEIGHT,
      }
      if (!markerMap.has(yearMarker)) {
        markerMap.set(yearMarker, { topY: y, hoverLabel })
      }
      rows.push(currentHeader)
      y += HEADER_HEIGHT
    }

    if (currentHeader) currentHeader.count++
    rows.push({
      kind: 'track',
      key: `t:${entry.track.id}`,
      track: entry.track,
      displayIndex: i,
      originalIndex: entry.originalIndex,
      sectionHoverLabel: hoverLabel,
      top: y,
      height: TRACK_HEIGHT,
    })
    y += TRACK_HEIGHT
  }

  const totalHeight = y + 110 // bottom padding above floating PlayBar
  const maxScroll = Math.max(1, totalHeight - viewportHeight.value)
  const markers: ScrubberMarker[] = []
  for (const [label, info] of markerMap.entries()) {
    markers.push({
      label,
      ratio: Math.max(0, Math.min(1, info.topY / maxScroll)),
      hoverLabel: info.hoverLabel,
    })
  }

  return { rows, totalHeight, markers }
})

const flatRows = computed(() => layoutData.value.rows)
const totalHeight = computed(() => layoutData.value.totalHeight)
const scrubberMarkers = computed(() => layoutData.value.markers)

const scrollRatio = computed(() => {
  const el = scrollRef.value
  const domMax = el ? el.scrollHeight - el.clientHeight : 0
  const maxScroll = Math.max(1, domMax > 0 ? domMax : totalHeight.value - viewportHeight.value)
  return Math.max(0, Math.min(1, scrollTop.value / maxScroll))
})

const getScrubberHoverLabel = (ratio: number): string => {
  const rows = flatRows.value
  if (!rows.length) return ''
  const el = scrollRef.value
  const domMax = el ? el.scrollHeight - el.clientHeight : 0
  const maxScroll = Math.max(0, domMax > 0 ? domMax : totalHeight.value - viewportHeight.value)
  const targetY = Math.max(0, Math.min(totalHeight.value, ratio * maxScroll))
  let lo = 0
  let hi = rows.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >>> 1
    if (rows[mid].top + rows[mid].height <= targetY) lo = mid + 1
    else hi = mid
  }
  const row = rows[lo]
  return row.kind === 'header' ? row.hoverLabel : row.sectionHoverLabel
}

const visibleRows = computed(() => {
  const rows = flatRows.value
  if (!rows.length) return []
  const minY = Math.max(0, scrollTop.value - OVERSCAN_PX)
  const maxY = scrollTop.value + viewportHeight.value + OVERSCAN_PX

  // Binary search first row with top + height >= minY
  let lo = 0
  let hi = rows.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >>> 1
    if (rows[mid].top + rows[mid].height < minY) lo = mid + 1
    else hi = mid
  }

  const out: VirtualRow[] = []
  for (let i = lo; i < rows.length; i++) {
    const r = rows[i]
    if (r.top > maxY) break
    out.push(r)
  }
  return out
})

const handleScroll = () => {
  if (scrollRafId != null) return
  scrollRafId = window.requestAnimationFrame(() => {
    scrollRafId = null
    if (scrollRef.value) {
      scrollTop.value = scrollRef.value.scrollTop
    }
  })
}

const handleScrub = (ratio: number) => {
  const el = scrollRef.value
  if (!el) return
  const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight)
  el.scrollTop = Math.round(ratio * maxScroll)
  scrollTop.value = el.scrollTop
}

const pendingLocate = ref<{ trackId: string, scrollIndex: number } | null>(null)

const tryExecutePendingLocate = () => {
  const req = pendingLocate.value
  if (!req || !props.active || !scrollRef.value || props.tracks.length === 0) return

  const rows = flatRows.value
  let target = req.trackId
    ? rows.find((r): r is TrackRow => r.kind === 'track' && r.track.id === req.trackId)
    : undefined
  if (!target && req.scrollIndex >= 0) {
    target = rows.find((r): r is TrackRow => r.kind === 'track' && r.originalIndex === req.scrollIndex)
  }

  if (!target) {
    const trackExists = Boolean(req.trackId) && props.tracks.some((item: LX.Music.MusicInfo) => item.id === req.trackId)
    if (trackExists && filterQuery.value.trim()) {
      // 筛选条件遮蔽了目标歌曲，先清空筛选，等列表重算后再定位
      filterQuery.value = ''
      void nextTick(() => {
        tryExecutePendingLocate()
      })
      return
    }
    pendingLocate.value = null
    return
  }

  pendingLocate.value = null
  const targetTop = Math.max(0, target.top - Math.max(0, (viewportHeight.value - TRACK_HEIGHT) / 2))
  void nextTick(() => {
    scrollRef.value?.scrollTo({ top: targetTop, behavior: 'smooth' })
  })
}

watch(
  [() => props.locateToken, () => props.locateTrackId, () => props.scrollIndex],
  ([locateToken, locateTrackId, scrollIndex]) => {
    if (locateToken > 0 && (locateTrackId || scrollIndex >= 0)) {
      pendingLocate.value = { trackId: locateTrackId, scrollIndex }
    } else if (scrollIndex >= 0 && !locateToken) {
      pendingLocate.value = { trackId: '', scrollIndex }
    }
  },
  { immediate: true },
)

watch(
  [() => props.active, () => flatRows.value.length, pendingLocate],
  () => {
    tryExecutePendingLocate()
  },
  { flush: 'post' },
)

const canOpenAlbum = (track: LX.Music.MusicInfo): boolean => {
  const meta = track.meta as Partial<LX.Music.MusicInfoMeta_online>
  if ((meta?.albumName ?? '').trim()) return true
  if (track.source === 'local') return false
  const albumId = meta?.albumId != null ? String(meta.albumId).trim() : ''
  return Boolean(albumId && albumId !== '0')
}

const handleOpenAlbum = (track: LX.Music.MusicInfo) => {
  if (!canOpenAlbum(track)) return
  const meta = track.meta as Partial<LX.Music.MusicInfoMeta_online>
  const rawId = meta?.albumId != null ? String(meta.albumId).trim() : ''
  const albumId = rawId && rawId !== '0' ? rawId : ''
  const albumName = (meta?.albumName ?? '').trim()
  const picUrl = meta?.picUrl && /^https?:\/\//.test(meta.picUrl) ? meta.picUrl : ''
  void router.push({
    path: '/album/detail',
    query: {
      source: track.source,
      ...(albumId ? { id: albumId } : {}),
      ...(albumName ? { name: albumName } : {}),
      ...(track.singer ? { singer: track.singer } : {}),
      ...(picUrl ? { picUrl } : {}),
    },
  })
}

const handlePlayTrack = (originalIndex: number) => {
  if (originalIndex < 0 || originalIndex >= props.tracks.length) return
  playList(LIST_IDS.LOVE, originalIndex)
}

const handlePlayAll = () => {
  const entries = sortedEntries.value
  const first = entries.find(item => !isPendingUnlike(item.track.id)) ?? entries[0]
  if (!first) return
  playList(LIST_IDS.LOVE, first.originalIndex)
}

const handleShuffleAll = async() => {
  const entries = sortedEntries.value
  const liked = entries.filter(item => !isPendingUnlike(item.track.id))
  const onlineOrAll = (liked.length > 0 ? liked : entries).map(item => item.track)
  if (!onlineOrAll.length) return
  const shuffled = arrShuffle([...onlineOrAll]) as LX.Music.MusicInfoOnline[]
  await setTempList('library__songs_shuffle', shuffled)
  playList(LIST_IDS.TEMP, 0)
}

const handleToggleLikeTrack = (track: LX.Music.MusicInfo) => {
  if (cancelPendingUnlike(track.id)) {
    showToast('已重新喜欢')
    return
  }
  markPendingUnlike(track.id)
  showToast('已取消喜欢')
}

const handleRowContextMenu = (e: MouseEvent, track: LX.Music.MusicInfo, originalIndex: number) => {
  menuTarget.value = { track, originalIndex }
  menuLocation.value = { x: e.clientX, y: e.clientY }
  menuVisible.value = true
}

const handleMenuPlay = () => {
  if (!menuTarget.value) return
  handlePlayTrack(menuTarget.value.originalIndex)
}

const handleMenuAddToQueue = () => {
  if (!menuTarget.value) return
  addTempPlayList([{ listId: LIST_IDS.LOVE, musicInfo: menuTarget.value.track, isTop: false }])
  showToast('已加入播放队列')
}

const handleMenuToggleLike = () => {
  const target = menuTarget.value
  if (!target) return
  handleToggleLikeTrack(target.track)
}

const handleMenuAddToPlaylist = () => {
  if (!menuTarget.value) return
  modalTrack.value = menuTarget.value.track
  showAddModal.value = true
}

const handleMenuDownload = () => {
  const track = menuTarget.value?.track
  if (!track) return
  downloadTrack.value = track
  showDownloadModal.value = true
}

const handleMenuCopyName = () => {
  const track = menuTarget.value?.track
  if (!track) return
  clipboardWriteText(formatMusicName(appSetting['download.fileName'], track.name, track.singer))
  showToast('已复制歌曲名')
}

const handleMenuToggleSource = () => {
  const track = menuTarget.value?.track
  if (!track) return
  toggleSourceTrack.value = track
  void nextTick(() => {
    showToggleSourceModal.value = true
  })
}

const handleConfirmToggleSource = async(toggleMusicInfo: LX.Music.MusicInfo) => {
  const oldTrack = toggleSourceTrack.value
  if (!oldTrack) return
  const oldId = oldTrack.id
  cancelPendingUnlike(oldId)
  const tracks = props.tracks
  let oldIdx = tracks.findIndex((item: LX.Music.MusicInfo) => item.id === oldId)
  if (oldIdx < 0) {
    showToggleSourceModal.value = false
    await addListMusics(LIST_IDS.LOVE, [toggleMusicInfo])
    showToast('已更换歌曲音源')
    return
  }
  const newId = toggleMusicInfo.id
  const dupIdx = tracks.findIndex((item: LX.Music.MusicInfo) => item.id === newId)
  const removeIds = [oldId]
  if (dupIdx > -1) {
    const confirmed = await dialog.confirm({
      message: t('music_toggle_duplicate_tip'),
      cancelButtonText: t('cancel_button_text'),
      confirmButtonText: t('confirm_button_text'),
    })
    if (!confirmed) return
    removeIds.push(newId)
  }
  showToggleSourceModal.value = false
  await removeListMusics({ listId: LIST_IDS.LOVE, ids: removeIds })
  await addListMusics(LIST_IDS.LOVE, [toggleMusicInfo], 'bottom')
  if (dupIdx !== -1 && dupIdx < oldIdx) oldIdx--
  await updateListMusicsPosition({ listId: LIST_IDS.LOVE, ids: [newId], position: oldIdx })
  if (playMusicInfo.listId === LIST_IDS.LOVE && playMusicInfo.musicInfo?.id === oldId) {
    playListById(LIST_IDS.LOVE, newId)
  }
  showToast('已更换歌曲音源')
}

const handleMenuOpenAlbum = () => {
  if (!menuTarget.value) return
  handleOpenAlbum(menuTarget.value.track)
}

const handleMenuOpenArtist = (artistName: string) => {
  const track = menuTarget.value?.track
  if (!track || track.source === 'local' || !artistName) return
  void router.push({
    path: '/singer/detail',
    query: {
      source: track.source,
      name: artistName,
    },
  })
}

onMounted(() => {
  const el = scrollRef.value
  if (el) {
    viewportHeight.value = el.clientHeight || 680
    if (typeof ResizeObserver !== 'undefined') {
      resizeObserver = new ResizeObserver(() => {
        if (scrollRef.value) viewportHeight.value = scrollRef.value.clientHeight || 680
      })
      resizeObserver.observe(el)
    }
  }
})

onBeforeUnmount(() => {
  flushNonPlayingUnlikes()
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

.songsRoot {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  contain: layout style paint;
}

.actionBar {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 36px 14px;
}

.actionLeft {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.playBtn,
.shuffleBtn {
  height: 36px;
  padding: 0 20px;
  border: none;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  font-size: 13.5px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
  white-space: nowrap;
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out),
    opacity var(--motion-dur-fast) var(--motion-ease-out);

  svg {
    display: block;
    flex: none;
  }
}

.playBtn {
  background-color: var(--color-font);
  color: var(--color-content-background);

  &:hover {
    opacity: 0.9;
  }
}

.shuffleBtn {
  background-color: var(--color-button-background);
  color: var(--color-font);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}

.filterBox {
  position: relative;
  display: inline-flex;
  align-items: center;
  height: 34px;
  width: 220px;
  margin-left: 4px;
  padding: 0 10px 0 12px;
  border-radius: 999px;
  background-color: var(--color-button-background);
  box-sizing: border-box;
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out),
    box-shadow var(--motion-dur-fast) var(--motion-ease-out);

  &:focus-within {
    background-color: var(--color-button-background-hover);
    box-shadow: 0 0 0 1px var(--ym-line-strong);
  }
}

.filterIcon {
  flex: none;
  opacity: 0.5;
  margin-right: 6px;
}

.filterInput {
  flex: 1 1 auto;
  min-width: 0;
  border: none;
  outline: none;
  background: transparent;
  color: var(--color-font);
  font-size: 12.5px;

  &::placeholder {
    color: var(--color-font);
    opacity: 0.42;
  }
}

.clearFilterBtn {
  flex: none;
  width: 20px;
  height: 20px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--color-font);
  opacity: 0.56;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;

  &:hover {
    opacity: 1;
  }
}

.durationLabel {
  flex: none;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--color-font);
  opacity: 0.46;
  font-variant-numeric: tabular-nums;
}

.bodyWrap {
  position: relative;
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
}

.scrollArea {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
}

.virtualCanvas {
  position: relative;
  width: 100%;
}

.groupHeader {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 44px;
  padding: 12px 124px 6px 36px;
  box-sizing: border-box;
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  font-size: 12px;
  font-weight: 600;
  color: var(--color-font);
  user-select: none;
}

.groupTitle {
  opacity: 0.46;
}

.groupCount {
  opacity: 0.42;
  font-variant-numeric: tabular-nums;
}

.trackRow {
  position: absolute;
  top: 0;
  left: 24px;
  right: 112px;
  height: 54px;
  padding: 0 12px;
  box-sizing: border-box;
  border-radius: 10px;
  display: grid;
  grid-template-columns: 36px minmax(220px, 1.6fr) minmax(120px, 1fr) 108px 86px;
  align-items: center;
  gap: 14px;
  user-select: none;
  transition: background-color var(--motion-dur-quick) var(--motion-ease-out);

  &.trackRowPlaying {
    background-color: var(--ym-surface, var(--color-primary-background));

    .indexNum {
      color: var(--ym-accent, var(--color-primary));
      opacity: 1;
    }

    .trackName {
      color: var(--ym-accent, var(--color-primary));
    }
  }

  &:hover,
  &.trackRowMenuOpen {
    background-color: var(--ym-surface, var(--color-primary-background));

    .indexNum {
      opacity: 0;
    }

    .rowPlayBtn {
      opacity: 1;
      pointer-events: auto;
    }

    .heartBtn {
      opacity: 0.85;
    }
  }
}

.indexCell {
  position: relative;
  width: 36px;
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.indexNum {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--color-font);
  opacity: 0.45;
  font-variant-numeric: tabular-nums;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.rowPlayBtn {
  position: absolute;
  inset: 0;
  padding: 0;
  margin: 0;
  line-height: 0;
  border: none;
  background: transparent;
  color: var(--color-font);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  pointer-events: none;

  svg {
    display: block;
    flex: none;
  }
}

.mainCell {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.coverBox {
  width: 40px;
  height: 40px;
  border-radius: 7px;
  overflow: hidden;
  flex: none;
  background-color: var(--color-button-background);
}

.coverImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.coverFallback {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--color-font);
  opacity: 0.4;
}

.titleBlock {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.trackName {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--color-font);
  line-height: 1.3;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.artistPlain {
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
  line-height: 1.25;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;

  // 多歌手逐个渲染，只高亮/下划线光标所在的那一个
  :global(.singer-link):hover {
    color: var(--ym-ink);
    text-decoration: underline;
  }
}

.albumCell {
  min-width: 0;
}

.albumLink,
.albumPlain {
  display: block;
  max-width: 100%;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--color-font);
  opacity: 0.58;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.albumLink {
  padding: 0;
  border: none;
  background: transparent;
  text-align: left;
  cursor: pointer;

  &:hover {
    opacity: 0.94;
    text-decoration: underline;
  }
}

.dateCell {
  font-size: 12px;
  font-weight: 500;
  color: var(--color-font);
  opacity: 0.46;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}

.trailingCell {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
}

.heartBtn {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--color-font);
  opacity: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    opacity: 1 !important;
    color: var(--color-primary);
  }
}

// 取消喜欢后保留行：镂空心形常驻可见，提示可点击撤销
.heartBtnUnliked {
  opacity: 0.46;
  color: var(--color-font);

  &:hover {
    color: var(--color-primary);
  }
}

.intervalText {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--color-font);
  opacity: 0.5;
  font-variant-numeric: tabular-nums;
  min-width: 38px;
  text-align: right;
}

.scrubberDock {
  position: absolute;
  top: 16px;
  bottom: 104px;
  right: 16px;
  z-index: 4;
  display: flex;
  align-items: flex-start;
  pointer-events: auto;
}

.emptyFilter {
  padding: 64px 24px;
  text-align: center;
  font-size: 14px;
  color: var(--color-font);
  opacity: 0.52;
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
  transition: background-color var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}
</style>
