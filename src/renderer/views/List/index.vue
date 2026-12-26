<template>
  <div id="my-list" :class="$style.container">
    <LibraryHeader
      :active-tab="activeTab"
      :counts="tabCounts"
      :right-tabs="currentRightTabs"
      :active-right-tab="activeRightTab"
      :cover-flow-active="coverFlowOpen"
      @update:active-tab="setActiveTab"
      @select-right-tab="handleSelectRightTab"
      @toggle-coverflow="toggleCoverFlow"
    >
      <template #right-extra>
        <button
          v-if="activeTab === 'playlists' && !coverFlowOpen"
          type="button"
          :class="$style.newPlaylistBtn"
          @click="openCreatePlaylistModal"
        >
          <Plus :size="14" :stroke-width="2.2" aria-hidden="true" />
          <span>新建歌单</span>
        </button>
      </template>
    </LibraryHeader>

    <div :class="$style.stage">
      <transition
        :enter-active-class="$style.paneEnterActive"
        :enter-from-class="$style.paneFadeHidden"
        :leave-active-class="$style.paneLeaveActive"
        :leave-to-class="$style.paneFadeHidden"
      >
        <CoverFlowView
          v-if="mountedPanes.coverflow"
          v-show="coverFlowOpen"
          :list-id="LIST_IDS.LOVE"
          :tracks="loveTracks"
          :items="coverFlowItems"
          :scope-key="`cf:${activeTab}`"
          :embedded="true"
          :playlists="[]"
          :active="coverFlowOpen"
          @exit="handleExitCoverFlow"
        />
      </transition>

      <transition
        :enter-active-class="$style.paneEnterActive"
        :enter-from-class="$style.paneFadeHidden"
        :leave-active-class="$style.paneLeaveActive"
        :leave-to-class="$style.paneFadeHidden"
      >
        <LibrarySongsView
          v-if="mountedPanes.songs"
          v-show="!coverFlowOpen && activeTab === 'songs'"
          :tracks="loveTracks"
          :sort-by="songSortBy"
          :sort-asc="songSortAsc"
          :scroll-index="pendingScrollIndex"
          :locate-track-id="pendingLocateTrackId"
          :locate-token="pendingLocateToken"
          :active="activeTab === 'songs' && !coverFlowOpen"
          @open-discover="handleOpenDiscover"
        />
      </transition>

      <transition
        :enter-active-class="$style.paneEnterActive"
        :enter-from-class="$style.paneFadeHidden"
        :leave-active-class="$style.paneLeaveActive"
        :leave-to-class="$style.paneFadeHidden"
      >
        <RecordShelfView
          v-if="mountedPanes.albums"
          v-show="!coverFlowOpen && activeTab === 'albums'"
          :list-id="LIST_IDS.LOVE"
          :tracks="loveTracks"
          :playlists="[]"
          :albums="resolvedAlbums"
          :external-sort-mode="albumSortBy"
          :embedded="true"
          :active="activeTab === 'albums' && !coverFlowOpen"
          @open-discover="handleOpenDiscover"
        />
      </transition>

      <transition
        :enter-active-class="$style.paneEnterActive"
        :enter-from-class="$style.paneFadeHidden"
        :leave-active-class="$style.paneLeaveActive"
        :leave-to-class="$style.paneFadeHidden"
      >
        <LibraryPlaylistsView
          v-if="mountedPanes.playlists"
          v-show="!coverFlowOpen && activeTab === 'playlists'"
          :playlists="filteredPlaylists"
          :filter="playlistFilter"
          :active="activeTab === 'playlists' && !coverFlowOpen"
          @open-playlist="handleOpenPlaylist"
          @open-discover="handleOpenDiscover"
          @create-playlist="openCreatePlaylistModal"
        />
      </transition>

      <transition
        :enter-active-class="$style.paneEnterActive"
        :enter-from-class="$style.paneFadeHidden"
        :leave-active-class="$style.paneLeaveActive"
        :leave-to-class="$style.paneFadeHidden"
      >
        <LibraryArtistsView
          v-if="mountedPanes.artists"
          v-show="!coverFlowOpen && activeTab === 'artists'"
          :artists="resolvedArtists"
          :active="activeTab === 'artists' && !coverFlowOpen"
          @open-discover="handleOpenDiscover"
        />
      </transition>
    </div>

    <material-modal
      :show="createModalVisible"
      :bg-close="true"
      max-width="400px"
      min-width="320px"
      @close="createModalVisible = false"
    >
      <div :class="$style.modalBody">
        <h3 :class="$style.modalTitle">新建歌单</h3>
        <input
          v-model="newPlaylistName"
          type="text"
          :class="$style.modalInput"
          placeholder="输入歌单名称"
          maxlength="64"
          @keyup.enter="handleCreatePlaylist"
        >
        <textarea
          v-model="newPlaylistDesc"
          :class="$style.modalTextarea"
          placeholder="歌单简介（可选）"
          rows="3"
          maxlength="300"
        />
        <div :class="$style.modalFooter">
          <button type="button" :class="$style.modalCancel" @click="createModalVisible = false">取消</button>
          <button type="button" :class="$style.modalConfirm" :disabled="!newPlaylistName.trim()" @click="handleCreatePlaylist">创建</button>
        </div>
      </div>
    </material-modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { Plus } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { allMusicList, tempListMeta, userLists } from '@renderer/store/list/state'
import { createUserList, getListMusics } from '@renderer/store/list/action'
import { playList, togglePlay } from '@renderer/core/player/action'
import { playMusicInfo } from '@renderer/store/player/state'
import { playAlbumDetail } from '@renderer/views/album/Detail/action'
import {
  artistAvatarCache,
  buildResolvedLibraryAlbums,
  buildResolvedLibraryArtists,
  bumpLibraryRevision,
  filterUserPlaylists,
  libraryRevision,
  resolveAlbumDisplayTrackCount,
  savedAlbums,
  savedArtists,
} from '@renderer/store/library'
import { queueAlbumCountEnrichment } from '@renderer/store/library/albumCountEnrichment'
import LibraryHeader from './components/LibraryHeader.vue'
import LibrarySongsView from './components/LibrarySongsView.vue'
import RecordShelfView from './components/RecordShelfView.vue'
import LibraryPlaylistsView from './components/LibraryPlaylistsView.vue'
import LibraryArtistsView from './components/LibraryArtistsView.vue'
import CoverFlowView from './components/CoverFlowView.vue'

// 与以下组件导出的类型保持一致（`*.vue` 模块垫片不暴露具名导出，无法直接 import type）
// LibraryRightTab <- ./components/LibraryHeader.vue
interface LibraryRightTab {
  id: string
  label: string
}
// LibrarySongSortBy <- ./components/LibrarySongsView.vue
type LibrarySongSortBy = 'added' | 'title' | 'artist' | 'album'
// CoverFlowEntityItem <- ./components/CoverFlowView.vue
interface CoverFlowEntityItem {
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

defineOptions({
  name: 'List',
})

const TAB_STORAGE_KEY = 'ym_library_active_tab'
const TAB_ORDER: LX.Library.LibraryTabId[] = ['songs', 'albums', 'playlists', 'artists']
const VALID_TABS = new Set<string>(TAB_ORDER)

const readSavedTab = (): LX.Library.LibraryTabId => {
  try {
    const raw = window.localStorage.getItem(TAB_STORAGE_KEY)
    if (raw && VALID_TABS.has(raw)) return raw as LX.Library.LibraryTabId
  } catch {
    // ignore storage read error
  }
  return 'songs'
}

const route = useRoute()
const router = useRouter()

const activeTab = ref<LX.Library.LibraryTabId>(readSavedTab())
const coverFlowOpen = ref(false)
type PaneKey = LX.Library.LibraryTabId | 'coverflow'
const PANE_KEYS: PaneKey[] = ['coverflow', 'songs', 'albums', 'playlists', 'artists']
const PANE_IDLE_UNMOUNT_MS = 45_000

const mountedPanes = reactive<Record<PaneKey, boolean>>({
  songs: activeTab.value === 'songs',
  albums: activeTab.value === 'albums',
  playlists: activeTab.value === 'playlists',
  artists: activeTab.value === 'artists',
  coverflow: false,
})

// 非可见标签页空闲一段时间后卸载，避免 500+ 专辑 DOM 树与已解码封面常驻内存
const paneEvictionTimers = new Map<PaneKey, ReturnType<typeof setTimeout>>()

const getVisiblePane = (): PaneKey => coverFlowOpen.value ? 'coverflow' : activeTab.value

const clearPaneEvictionTimer = (key: PaneKey) => {
  const timer = paneEvictionTimers.get(key)
  if (timer != null) {
    clearTimeout(timer)
    paneEvictionTimers.delete(key)
  }
}

const clearAllPaneEvictionTimers = () => {
  for (const timer of paneEvictionTimers.values()) clearTimeout(timer)
  paneEvictionTimers.clear()
}

const syncPaneEvictionTimers = () => {
  const visiblePane = getVisiblePane()
  clearPaneEvictionTimer(visiblePane)
  for (const key of PANE_KEYS) {
    if (key === visiblePane) continue
    if (!mountedPanes[key]) continue
    if (paneEvictionTimers.has(key)) continue
    paneEvictionTimers.set(key, setTimeout(() => {
      paneEvictionTimers.delete(key)
      // 定时器触发时该面板可能已重新可见，需要二次确认
      if (getVisiblePane() === key) return
      mountedPanes[key] = false
    }, PANE_IDLE_UNMOUNT_MS))
  }
}

const handleWindowDeepSleep = () => {
  clearAllPaneEvictionTimers()
  const visiblePane = getVisiblePane()
  for (const key of PANE_KEYS) {
    if (key === visiblePane) continue
    if (mountedPanes[key]) mountedPanes[key] = false
  }
}

const offWindowDeepSleep = onWindowDeepSleep(handleWindowDeepSleep)

onBeforeUnmount(() => {
  offWindowDeepSleep()
  clearAllPaneEvictionTimers()
})

watch([activeTab, coverFlowOpen], () => {
  syncPaneEvictionTimers()
})

const songSortBy = ref<LibrarySongSortBy>('added')
const songSortAsc = ref(true)
const albumSortBy = ref<'title' | 'release'>('release')
const playlistFilter = ref<'all' | 'created' | 'collected'>('all')
const pendingScrollIndex = ref<number>(-1)
const pendingLocateTrackId = ref('')
const pendingLocateToken = ref(0)

const createModalVisible = ref(false)
const newPlaylistName = ref('')
const newPlaylistDesc = ref('')

const loveTracks = computed<LX.Music.MusicInfo[]>(() => {
  void libraryRevision.value
  const list = allMusicList.get(LIST_IDS.LOVE)
  return list ? [...list] : []
})

const resolvedAlbums = computed(() => {
  void libraryRevision.value
  return buildResolvedLibraryAlbums(savedAlbums.value, loveTracks.value)
})

watch([activeTab, coverFlowOpen], () => {
  // RecordShelfView drives viewport-prioritized enrichment when active;
  // only bulk-enqueue from List when CoverFlow is shown.
  if (activeTab.value !== 'albums' || !coverFlowOpen.value) return
  for (const album of resolvedAlbums.value) {
    if (album.isSaved) queueAlbumCountEnrichment(album)
  }
}, { immediate: true })

const resolvedArtists = computed(() => {
  void libraryRevision.value
  return buildResolvedLibraryArtists(savedArtists.value, resolvedAlbums.value, loveTracks.value, artistAvatarCache)
})

const filteredPlaylists = computed(() => filterUserPlaylists(userLists, playlistFilter.value))

const tabCounts = computed<Record<LX.Library.LibraryTabId, number>>(() => ({
  songs: loveTracks.value.length,
  albums: resolvedAlbums.value.length,
  playlists: userLists.length,
  artists: resolvedArtists.value.length,
}))

const coverFlowItems = computed<CoverFlowEntityItem[]>(() => {
  void libraryRevision.value
  if (!coverFlowOpen.value) return []

  if (activeTab.value === 'songs') {
    return loveTracks.value.map((track, idx) => ({
      key: `song:${track.id}:${idx}`,
      title: track.name,
      subtitle: track.singer || '未知艺人',
      metaLabel: track.meta?.albumName ?? '',
      coverUrl: track.meta?.picUrl ?? null,
      leadTrack: track,
      canOpen: true,
      canPlay: true,
      isPlaying: () => playMusicInfo.listId === LIST_IDS.LOVE && playMusicInfo.musicInfo?.id === track.id,
      onOpen: () => {
        playList(LIST_IDS.LOVE, idx)
      },
      onPlay: () => {
        if (playMusicInfo.listId === LIST_IDS.LOVE && playMusicInfo.musicInfo?.id === track.id) {
          togglePlay()
          return
        }
        playList(LIST_IDS.LOVE, idx)
      },
    }))
  }

  if (activeTab.value === 'albums') {
    return resolvedAlbums.value.map(album => {
      const displayTrackCount = resolveAlbumDisplayTrackCount(album.songCount, album.tracks.length)
      return {
        key: `album:${album.id}`,
        title: album.name,
        subtitle: album.artist || '未知艺人',
        metaLabel: displayTrackCount != null ? `${displayTrackCount} 首` : (album.yearLabel ?? ''),
        coverUrl: album.picUrl ?? album.leadTrack?.meta?.picUrl ?? null,
        leadTrack: album.leadTrack ?? null,
        canOpen: Boolean(album.albumId || album.name?.trim()),
        canPlay: Boolean((album.albumId && album.source !== 'local') || album.tracks.length > 0),
        isPlaying: () => {
          if (playMusicInfo.listId === LIST_IDS.TEMP && album.albumId) {
            return tempListMeta.id === `${album.source}__album__${album.albumId}`
          }
          const curId = playMusicInfo.musicInfo?.id
          return Boolean(curId && album.tracks.some(t => t.id === curId))
        },
        onOpen: () => {
          const albumName = (album.name ?? '').trim()
          if (!album.albumId && !albumName) return
          const picUrl = album.picUrl && /^https?:\/\//.test(album.picUrl) ? album.picUrl : ''
          void router.push({
            path: '/album/detail',
            query: {
              source: album.source,
              ...(album.albumId ? { id: album.albumId } : {}),
              ...(albumName ? { name: albumName } : {}),
              ...(album.artist ? { singer: album.artist } : {}),
              ...(picUrl ? { picUrl } : {}),
            },
          })
        },
        onPlay: () => {
          if (album.albumId && album.source !== 'local') {
            void playAlbumDetail(album.albumId, album.source)
            return
          }
          const lead = album.leadTrack
          if (lead) {
            const idx = loveTracks.value.findIndex(t => t.id === lead.id)
            if (idx >= 0) playList(LIST_IDS.LOVE, idx)
          }
        },
      }
    })
  }

  if (activeTab.value === 'playlists') {
    return filteredPlaylists.value.map((pl: LX.List.UserListInfo) => {
      const cached = allMusicList.get(pl.id)
      const fallbackPic = cached?.find(t => t.meta?.picUrl)?.meta?.picUrl ?? null
      return {
        key: `pl:${pl.id}`,
        title: pl.name,
        subtitle: (pl.kind ?? (pl.sourceListId ? 'collected' : 'created')) === 'collected' ? '收藏歌单' : '自建歌单',
        metaLabel: cached ? `${cached.length} 首` : '',
        coverUrl: pl.coverUrl ?? fallbackPic,
        leadTrack: cached?.[0] ?? null,
        canOpen: true,
        canPlay: true,
        isPlaying: () => playMusicInfo.listId === pl.id,
        onOpen: () => {
          handleOpenPlaylist(pl.id)
        },
        onPlay: () => {
          if (playMusicInfo.listId === pl.id) {
            togglePlay()
            return
          }
          void getListMusics(pl.id).then(list => {
            if (list.length) playList(pl.id, 0)
          })
        },
      }
    })
  }

  return resolvedArtists.value.map(artist => ({
    key: `artist:${artist.id}`,
    title: artist.name,
    subtitle: artist.trackCount > 0 ? `${artist.trackCount} 首歌曲` : `${Math.max(1, artist.albumCount)} 张专辑`,
    metaLabel: artist.isSaved ? '已收藏' : '',
    coverUrl: artist.avatarUrl ?? artist.fallbackCoverUrl ?? null,
    circular: true,
    leadTrack: artist.leadTrack ?? null,
    canOpen: artist.source !== 'local',
    canPlay: false,
    onOpen: () => {
      if (artist.source === 'local') return
      const query: Record<string, string> = { source: artist.source, name: artist.name }
      if (artist.singerId) query.id = artist.singerId
      void router.push({ path: '/singer/detail', query })
    },
  }))
})

watch(
  [coverFlowOpen, activeTab, () => filteredPlaylists.value.map((p: LX.List.UserListInfo) => p.id).join(',')],
  () => {
    if (!coverFlowOpen.value || activeTab.value !== 'playlists') return
    for (const pl of filteredPlaylists.value) {
      if (allMusicList.has(pl.id)) continue
      void getListMusics(pl.id).then(() => {
        bumpLibraryRevision()
      }).catch(() => {})
    }
  },
)

const currentRightTabs = computed<LibraryRightTab[]>(() => {
  if (coverFlowOpen.value) return []
  if (activeTab.value === 'songs') {
    const dirSuffix = (id: LibrarySongSortBy) =>
      songSortBy.value === id && !songSortAsc.value ? 'Z-A' : 'A-Z'
    return [
      { id: 'added', label: '加入时间' },
      { id: 'title', label: `标题 ${dirSuffix('title')}` },
      { id: 'artist', label: `艺人 ${dirSuffix('artist')}` },
      { id: 'album', label: `专辑 ${dirSuffix('album')}` },
    ]
  }
  if (activeTab.value === 'albums') {
    return [
      { id: 'title', label: '标题 A-Z' },
      { id: 'release', label: '发行时间' },
    ]
  }
  if (activeTab.value === 'playlists') {
    return [
      { id: 'all', label: '全部' },
      { id: 'created', label: '我创建的' },
      { id: 'collected', label: '收藏的' },
    ]
  }
  return []
})

const activeRightTab = computed(() => {
  if (activeTab.value === 'songs') return songSortBy.value
  if (activeTab.value === 'albums') return albumSortBy.value
  if (activeTab.value === 'playlists') return playlistFilter.value
  return ''
})

const setActiveTab = (next: LX.Library.LibraryTabId) => {
  if (!VALID_TABS.has(next)) return
  if (!coverFlowOpen.value) mountedPanes[next] = true
  if (next === activeTab.value) return
  activeTab.value = next
  try {
    window.localStorage.setItem(TAB_STORAGE_KEY, next)
  } catch {
    // ignore
  }
}

const handleSelectRightTab = (id: string) => {
  if (activeTab.value === 'songs') {
    const nextSort = id as LibrarySongSortBy
    if (nextSort === 'added') {
      songSortBy.value = 'added'
      songSortAsc.value = false
    } else if (songSortBy.value === nextSort) {
      songSortAsc.value = !songSortAsc.value
    } else {
      songSortBy.value = nextSort
      songSortAsc.value = true
    }
    return
  }
  if (activeTab.value === 'albums') {
    if (id === 'title' || id === 'release') albumSortBy.value = id
    return
  }
  if (activeTab.value === 'playlists') {
    if (id === 'all' || id === 'created' || id === 'collected') playlistFilter.value = id
  }
}

const toggleCoverFlow = () => {
  if (!coverFlowOpen.value) {
    mountedPanes.coverflow = true
  } else {
    mountedPanes[activeTab.value] = true
  }
  coverFlowOpen.value = !coverFlowOpen.value
}

const handleExitCoverFlow = () => {
  coverFlowOpen.value = false
  mountedPanes[activeTab.value] = true
}

const handleOpenDiscover = () => {
  void router.push('/songList/list')
}

const handleOpenPlaylist = (id: string) => {
  void router.push({
    path: '/playlist/detail',
    query: { id },
  })
}

const openCreatePlaylistModal = () => {
  newPlaylistName.value = ''
  newPlaylistDesc.value = ''
  createModalVisible.value = true
}

const handleCreatePlaylist = async() => {
  const name = newPlaylistName.value.trim()
  if (!name) return
  await createUserList({
    name,
    description: newPlaylistDesc.value.trim() || null,
    kind: 'created',
  })
  createModalVisible.value = false
}

const applyRouteQuery = () => {
  const qTab = typeof route.query.tab === 'string' ? route.query.tab : ''
  const qId = typeof route.query.id === 'string' ? route.query.id : ''
  const qScroll = route.query.scrollIndex != null ? Number(route.query.scrollIndex) : null
  const qLocateTrackId = typeof route.query.locateTrackId === 'string' ? route.query.locateTrackId : ''
  const qLocateToken = typeof route.query.locateToken === 'string' ? route.query.locateToken : ''

  if (qTab && VALID_TABS.has(qTab)) {
    setActiveTab(qTab as LX.Library.LibraryTabId)
  } else if (qId === LIST_IDS.LOVE) {
    setActiveTab('songs')
  } else if (qId && userLists.some(l => l.id === qId)) {
    const forwardQuery: Record<string, string> = { id: qId }
    if (qScroll != null && Number.isFinite(qScroll)) forwardQuery.scrollIndex = String(qScroll)
    if (qLocateTrackId) forwardQuery.locateTrackId = qLocateTrackId
    if (qLocateToken) forwardQuery.locateToken = qLocateToken
    void router.replace({
      path: '/playlist/detail',
      query: forwardQuery,
    })
    return
  }

  if (qLocateTrackId || qScroll != null) {
    // 定位到具体歌曲：强制退出 CoverFlow 并切到歌曲列表页签
    coverFlowOpen.value = false
    mountedPanes.songs = true
    setActiveTab('songs')
    pendingLocateTrackId.value = qLocateTrackId
    pendingScrollIndex.value = qScroll != null && !Number.isNaN(Number(qScroll)) ? Number(qScroll) : -1
    pendingLocateToken.value++
  }
}

watch(() => route.query, () => {
  if (route.path !== '/list') return
  applyRouteQuery()
})

onMounted(() => {
  applyRouteQuery()
  void getListMusics(LIST_IDS.LOVE).then(() => {
    bumpLibraryRevision()
  })
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  contain: layout style paint;
}

.newPlaylistBtn {
  height: 30px;
  padding: 0 12px;
  border: none;
  border-radius: 999px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  font-size: 12.5px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}

.stage {
  position: relative;
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.paneEnterActive,
.paneLeaveActive {
  position: absolute;
  inset: 0;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.paneLeaveActive {
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
  pointer-events: none;
}

.paneFadeHidden {
  opacity: 0;
}

.modalBody {
  padding: 22px 24px 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.modalTitle {
  margin: 0;
  font-size: 17px;
  font-weight: 700;
  color: var(--color-font);
}

.modalInput,
.modalTextarea {
  width: 100%;
  box-sizing: border-box;
  border: 1px solid var(--color-border-subtle, rgba(128, 128, 128, 0.24));
  border-radius: 10px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  padding: 10px 12px;
  font-size: 13.5px;
  outline: none;
  font-family: inherit;

  &:focus {
    border-color: var(--color-primary);
  }
}

.modalTextarea {
  resize: vertical;
  min-height: 76px;
}

.modalFooter {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 4px;
}

.modalCancel,
.modalConfirm {
  height: 34px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.modalCancel {
  background-color: var(--color-button-background);
  color: var(--color-font);
}

.modalConfirm {
  background-color: var(--color-primary);
  color: #ffffff;

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}
</style>
