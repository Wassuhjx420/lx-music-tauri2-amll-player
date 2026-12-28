<template>
  <div :class="$style.playlistsRoot">
    <div v-if="playlists.length" v-scroll-edge-fade class="scroll" :class="$style.scrollArea">
      <div :class="$style.grid">
        <article
          v-for="pl in playlists"
          :key="pl.id"
          :class="$style.card"
          :style="getCardStyle(pl)"
          @click="emit('open-playlist', pl.id)"
          @contextmenu.prevent="handleContextMenu($event, pl)"
        >
          <div :class="$style.coverWrap">
            <img
              v-if="getCoverUrl(pl)"
              :src="getCoverUrl(pl)!"
              :alt="pl.name"
              :class="$style.coverImg"
              loading="lazy"
              decoding="async"
            >
            <div v-else :class="$style.coverPlaceholder" aria-hidden="true">
              <ListMusic :size="38" :stroke-width="1.6" />
            </div>

            <button
              type="button"
              :class="$style.playCircle"
              aria-label="播放歌单"
              ignore-tip
              @click.stop="handlePlayPlaylist(pl)"
            >
              <Play :size="18" fill="currentColor" :stroke-width="2" aria-hidden="true" />
            </button>
          </div>

          <div :class="$style.meta">
            <div :class="$style.title" :title="pl.name">{{ pl.name }}</div>
            <div :class="$style.subRow">
              <span :class="$style.countText">{{ getTrackCountLabel(pl.id) }}</span>
              <span :class="$style.kindTag">{{ getKindLabel(pl) }}</span>
            </div>
          </div>
        </article>
      </div>
    </div>

    <div v-else :class="$style.emptyState">
      <div :class="$style.emptyTitle">{{ emptyTitle }}</div>
      <div :class="$style.emptyActions">
        <button
          v-if="filter !== 'collected'"
          type="button"
          :class="$style.emptyPrimary"
          @click="emit('create-playlist')"
        >
          新建歌单
        </button>
        <button type="button" :class="$style.emptySecondary" @click="emit('open-discover')">
          去发现
        </button>
      </div>
    </div>

    <base-menu
      v-model="menuVisible"
      :menus="contextMenus"
      :xy="menuLocation"
      @menu-click="handleMenuAction"
    />

    <material-modal
      :show="renameModalVisible"
      :bg-close="true"
      max-width="400px"
      min-width="320px"
      @close="renameModalVisible = false"
    >
      <div :class="$style.modalBody">
        <h3 :class="$style.modalTitle">编辑歌单</h3>
        <input
          v-model="renameName"
          type="text"
          :class="$style.modalInput"
          placeholder="输入歌单名称"
          maxlength="64"
          @keyup.enter="handleConfirmRename"
        >
        <textarea
          v-model="renameDesc"
          :class="$style.modalTextarea"
          placeholder="歌单简介（可选）"
          rows="3"
          maxlength="300"
        />
        <div :class="$style.modalFooter">
          <button type="button" :class="$style.modalCancel" @click="renameModalVisible = false">取消</button>
          <button type="button" :class="$style.modalConfirm" :disabled="!renameName.trim()" @click="handleConfirmRename">保存</button>
        </div>
      </div>
    </material-modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { ListMusic, Play } from '@lucide/vue'
import { allMusicList } from '@renderer/store/list/state'
import { getListMusics, removeUserList, updateUserList } from '@renderer/store/list/action'
import syncSourceList from '@renderer/store/list/syncSourceList'
import { playList } from '@renderer/core/player/action'
import { getCachedCoverTone, resolveCoverTone } from '@renderer/utils/coverTone'
import { dialog } from '@renderer/plugins/Dialog'

const SOURCE_LABELS: Record<string, string> = {
  wy: '网易云',
  tx: 'QQ 音乐',
  kw: '酷我',
  kg: '酷狗',
  mg: '咪咕',
}

const props = defineProps<{
  playlists: LX.List.UserListInfo[]
  filter: 'all' | 'created' | 'collected'
  active: boolean
}>()

const emit = defineEmits<{
  'open-playlist': [id: string]
  'open-discover': []
  'create-playlist': []
}>()

const cardCovers = reactive<Record<string, string>>({})
const cardCounts = reactive<Record<string, number>>({})
const cardTones = reactive<Record<string, { bg: string, fg: string }>>({})
const loadedIds = new Set<string>()
const tonedUrls = new Set<string>()

const menuVisible = ref(false)
const menuLocation = ref({ x: 0, y: 0 })
const menuTarget = ref<LX.List.UserListInfo | null>(null)

const renameModalVisible = ref(false)
const renameTarget = ref<LX.List.UserListInfo | null>(null)
const renameName = ref('')
const renameDesc = ref('')

const emptyTitle = computed(() => {
  if (props.filter === 'created') return '还没有自建歌单'
  if (props.filter === 'collected') return '还没有收藏歌单'
  return '还没有歌单'
})

const isCollectedPlaylist = (pl: LX.List.UserListInfo) => {
  return (pl.kind ?? (pl.sourceListId ? 'collected' : 'created')) === 'collected'
}

const getKindLabel = (pl: LX.List.UserListInfo) => {
  if (!isCollectedPlaylist(pl)) return '自建'
  if (pl.source && SOURCE_LABELS[pl.source]) return SOURCE_LABELS[pl.source]
  return '收藏'
}

const getCoverUrl = (pl: LX.List.UserListInfo): string | null => {
  const direct = pl.coverUrl?.trim()
  if (direct) return direct
  return cardCovers[pl.id] || null
}

const getTrackCountLabel = (id: string): string => {
  if (cardCounts[id] != null) return `${cardCounts[id]} 首`
  const cached = allMusicList.get(id)
  if (cached) return `${cached.length} 首`
  return '歌单'
}

const getCardStyle = (pl: LX.List.UserListInfo): Record<string, string> => {
  const url = getCoverUrl(pl)
  if (url && cardTones[url]) {
    return {
      backgroundColor: cardTones[url].bg,
      color: cardTones[url].fg,
    }
  }
  if (url) {
    const cached = getCachedCoverTone(url)
    if (cached?.card && cached?.onCard) {
      return {
        backgroundColor: cached.card,
        color: cached.onCard,
      }
    }
  }
  return {}
}

const ensurePlaylistMeta = async(pl: LX.List.UserListInfo) => {
  if (!loadedIds.has(pl.id)) {
    try {
      const tracks = await getListMusics(pl.id)
      loadedIds.add(pl.id)
      cardCounts[pl.id] = tracks.length
      if (!pl.coverUrl) {
        const firstPic = tracks.find(t => t.meta?.picUrl)?.meta?.picUrl
        cardCovers[pl.id] = firstPic ?? ''
      }
    } catch {
      // transient failure: allow a later retry
      loadedIds.delete(pl.id)
    }
  }
  const coverUrl = getCoverUrl(pl)
  if (coverUrl && !tonedUrls.has(coverUrl)) {
    tonedUrls.add(coverUrl)
    try {
      const tone = await resolveCoverTone(coverUrl)
      if (tone?.sourceUrl && tone.card && tone.onCard) {
        cardTones[coverUrl] = { bg: tone.card, fg: tone.onCard }
      } else {
        tonedUrls.delete(coverUrl)
      }
    } catch {
      tonedUrls.delete(coverUrl)
    }
  }
}

watch(
  () => [props.active, props.playlists.map((p: LX.List.UserListInfo) => `${p.id}:${p.coverUrl ?? ''}`).join('|')] as const,
  ([active]) => {
    if (!active) return
    for (const pl of props.playlists) {
      const cached = allMusicList.get(pl.id)
      if (cached) {
        cardCounts[pl.id] = cached.length
        if (!pl.coverUrl && !cardCovers[pl.id]) {
          const firstPic = cached.find(t => t.meta?.picUrl)?.meta?.picUrl
          if (firstPic) cardCovers[pl.id] = firstPic
        }
      }
      void ensurePlaylistMeta(pl)
    }
  },
  { immediate: true },
)

const handleMyListUpdate = (ids: string[]) => {
  if (!ids?.length) return
  const updatedIds = new Set(ids)
  for (const pl of props.playlists) {
    if (!updatedIds.has(pl.id)) continue
    loadedIds.delete(pl.id)
    void ensurePlaylistMeta(pl)
  }
}

onMounted(() => {
  window.app_event.on('myListUpdate', handleMyListUpdate)
})

onBeforeUnmount(() => {
  window.app_event.off('myListUpdate', handleMyListUpdate)
})

const handlePlayPlaylist = async(pl: LX.List.UserListInfo) => {
  const tracks = await getListMusics(pl.id)
  if (!tracks.length) return
  playList(pl.id, 0)
}

const contextMenus = computed(() => {
  const pl = menuTarget.value
  if (!pl) return []
  const collected = isCollectedPlaylist(pl)
  return [
    { action: 'play', name: '播放歌单' },
    { action: 'open', name: '打开歌单' },
    { action: 'edit', name: '编辑名称与简介', hide: collected },
    { action: 'sync', name: '刷新在线歌单', hide: !collected || !pl.source || !pl.sourceListId },
    { action: 'delete', name: collected ? '取消收藏歌单' : '删除歌单' },
  ]
})

const handleContextMenu = (e: MouseEvent, pl: LX.List.UserListInfo) => {
  menuTarget.value = pl
  menuLocation.value = { x: e.clientX, y: e.clientY }
  menuVisible.value = true
}

const handleMenuAction = async(item: { action: string } | null) => {
  menuVisible.value = false
  const pl = menuTarget.value
  if (!item || !pl) return
  switch (item.action) {
    case 'play':
      await handlePlayPlaylist(pl)
      break
    case 'open':
      emit('open-playlist', pl.id)
      break
    case 'edit':
      renameTarget.value = pl
      renameName.value = pl.name
      renameDesc.value = pl.description ?? ''
      renameModalVisible.value = true
      break
    case 'sync':
      void syncSourceList(pl)
      break
    case 'delete': {
      const collected = isCollectedPlaylist(pl)
      const confirmed = await dialog.confirm({
        message: collected ? `确定取消收藏歌单「${pl.name}」吗？` : `确定删除歌单「${pl.name}」及其内曲目吗？`,
        cancelButtonText: '取消',
        confirmButtonText: '确定',
      })
      if (confirmed) {
        await removeUserList([pl.id])
      }
      break
    }
  }
}

const handleConfirmRename = async() => {
  const pl = renameTarget.value
  const nextName = renameName.value.trim()
  if (!pl || !nextName) return
  await updateUserList([{
    ...pl,
    name: nextName,
    description: renameDesc.value.trim() || null,
    updatedAt: Date.now(),
  }])
  renameModalVisible.value = false
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.playlistsRoot {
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
  padding: 6px 36px 110px;
  box-sizing: border-box;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(212px, 1fr));
  gap: 22px;
}

.card {
  position: relative;
  display: flex;
  flex-direction: column;
  padding: 12px;
  border-radius: 18px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  cursor: pointer;
  user-select: none;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.14);
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    .coverImg {
      transform: translate3d(0, 0, 0) scale3d(1.04, 1.04, 1);
    }

    .playCircle {
      opacity: 1;
      transform: translate3d(0, 0, 0);
    }
  }
}

.coverWrap {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 12px;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  background-color: rgba(128, 128, 128, 0.14);
}

.coverImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  backface-visibility: hidden;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition: transform var(--motion-dur-fast) var(--motion-ease-out);
}

.coverPlaceholder {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0.42;
}

.playCircle {
  position: absolute;
  right: 12px;
  bottom: 12px;
  width: 42px;
  height: 42px;
  padding: 0;
  margin: 0;
  line-height: 0;
  box-sizing: border-box;
  border: none;
  border-radius: 50%;
  background-color: #ffffff;
  color: #111114;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.28);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transform: translate3d(0, 6px, 0);
  transition:
    opacity var(--motion-dur-fast) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);

  svg {
    display: block;
    flex: none;
  }
}

.meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 12px 4px 4px;
  min-height: 58px;
}

.title {
  font-size: 14.5px;
  font-weight: 700;
  line-height: 1.3;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.subRow {
  margin-top: auto;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  font-weight: 600;
  opacity: 0.68;
}

.countText {
  font-variant-numeric: tabular-nums;
}

.kindTag {
  font-size: 11px;
  padding: 2px 7px;
  border-radius: 999px;
  background-color: rgba(128, 128, 128, 0.18);
}

.emptyState {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 18px;
  padding-bottom: 64px;
}

.emptyTitle {
  font-size: 22px;
  font-weight: 700;
  color: var(--color-font);
}

.emptyActions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.emptyPrimary,
.emptySecondary {
  height: 36px;
  padding: 0 22px;
  border: none;
  border-radius: 999px;
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out),
    opacity var(--motion-dur-fast) var(--motion-ease-out);
}

.emptyPrimary {
  background-color: var(--color-font);
  color: var(--color-content-background);

  &:hover {
    opacity: 0.9;
  }
}

.emptySecondary {
  background-color: var(--color-button-background);
  color: var(--color-font);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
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
