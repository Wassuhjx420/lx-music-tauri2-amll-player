<template>
  <div :class="$style.page">
    <div :class="$style.hero">
      <div :class="$style.coverWrap">
        <img
          v-if="coverUrl"
          :src="coverUrl"
          :alt="playlist?.name || ''"
          :class="$style.coverImg"
        >
        <div v-else :class="$style.coverFallback" aria-hidden="true">
          <ListMusic :size="48" :stroke-width="1.6" />
        </div>
      </div>

      <div :class="$style.info">
        <div :class="$style.badgeRow">
          <span :class="$style.badge">{{ isCollected ? '收藏歌单' : '自建歌单' }}</span>
          <span v-if="playlist?.creator" :class="$style.creator">by {{ playlist?.creator }}</span>
        </div>

        <h1 :class="$style.title">{{ playlist?.name || '歌单' }}</h1>

        <p v-if="playlist?.description" :class="$style.desc">{{ playlist?.description }}</p>

        <div :class="$style.metaRow">
          <span>{{ tracks.length }} 首歌曲</span>
          <span v-if="durationText">· {{ durationText }}</span>
        </div>

        <div :class="$style.actions">
          <button
            type="button"
            :class="$style.playBtn"
            :disabled="!tracks.length"
            @click="handlePlayAll"
          >
            <Play :size="15" fill="currentColor" :stroke-width="2" aria-hidden="true" />
            <span>播放</span>
          </button>

          <button
            type="button"
            :class="$style.softBtn"
            :disabled="!tracks.length"
            @click="handleShufflePlay"
          >
            <Shuffle :size="15" :stroke-width="2" aria-hidden="true" />
            <span>随机播放</span>
          </button>

          <button
            v-if="!isCollected && playlist"
            type="button"
            :class="$style.softBtn"
            @click="openEditModal"
          >
            <Pencil :size="14" :stroke-width="2" aria-hidden="true" />
            <span>编辑</span>
          </button>

          <button
            v-if="isCollected && playlist?.source && playlist?.sourceListId"
            type="button"
            :class="$style.softBtn"
            :disabled="isFetching"
            @click="handleSyncSource"
          >
            <RefreshCw :size="14" :stroke-width="2" :class="{ [$style.spinning]: isFetching }" aria-hidden="true" />
            <span>{{ isFetching ? '同步中...' : '刷新来源' }}</span>
          </button>

          <button
            v-if="playlist"
            type="button"
            :class="$style.dangerBtn"
            @click="handleDeletePlaylist"
          >
            <Trash2 :size="14" :stroke-width="2" aria-hidden="true" />
            <span>{{ isCollected ? '取消收藏' : '删除' }}</span>
          </button>
        </div>
      </div>
    </div>

    <div :class="$style.listContainer">
      <MusicList
        v-if="playlistId"
        :list-id="playlistId"
      />
    </div>

    <material-modal
      :show="editModalVisible"
      :bg-close="true"
      max-width="400px"
      min-width="320px"
      @close="editModalVisible = false"
    >
      <div :class="$style.modalBody">
        <h3 :class="$style.modalTitle">编辑歌单</h3>
        <input
          v-model="editName"
          type="text"
          :class="$style.modalInput"
          placeholder="输入歌单名称"
          maxlength="64"
          @keyup.enter="handleSaveEdit"
        >
        <textarea
          v-model="editDesc"
          :class="$style.modalTextarea"
          placeholder="歌单简介（可选）"
          rows="3"
          maxlength="300"
        />
        <div :class="$style.modalFooter">
          <button type="button" :class="$style.modalCancel" @click="editModalVisible = false">取消</button>
          <button type="button" :class="$style.modalConfirm" :disabled="!editName.trim()" @click="handleSaveEdit">保存</button>
        </div>
      </div>
    </material-modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { ListMusic, Pencil, Play, RefreshCw, Shuffle, Trash2 } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { arrShuffle } from '@common/utils/common'
import { allMusicList, fetchingListStatus, userLists } from '@renderer/store/list/state'
import { getListMusics, removeUserList, setTempList, updateUserList } from '@renderer/store/list/action'
import syncSourceList from '@renderer/store/list/syncSourceList'
import { playList } from '@renderer/core/player/action'
import { dialog } from '@renderer/plugins/Dialog'
import MusicList from '@renderer/views/List/MusicList/index.vue'
import { formatTotalDuration } from '@renderer/views/List/utils/librarySort'

defineOptions({
  name: 'PlaylistDetail',
})

const route = useRoute()
const router = useRouter()

const editModalVisible = ref(false)
const editName = ref('')
const editDesc = ref('')

const playlistId = computed(() => (typeof route.query.id === 'string' ? route.query.id : ''))
const playlist = computed(() => userLists.find(l => l.id === playlistId.value) ?? null)
const tracks = computed(() => (playlistId.value ? (allMusicList.get(playlistId.value) ?? []) : []))
const isCollected = computed(() => {
  const pl = playlist.value
  if (!pl) return false
  return (pl.kind ?? (pl.sourceListId ? 'collected' : 'created')) === 'collected'
})
const isFetching = computed(() => Boolean(playlistId.value && fetchingListStatus[playlistId.value]))

const coverUrl = computed(() => {
  const direct = playlist.value?.coverUrl?.trim()
  if (direct) return direct
  return tracks.value.find(t => t.meta?.picUrl)?.meta?.picUrl ?? ''
})

const durationText = computed(() => formatTotalDuration(tracks.value))

const loadTracks = async() => {
  if (!playlistId.value) return
  await getListMusics(playlistId.value)
}

watch(playlistId, () => {
  void loadTracks()
})

onMounted(() => {
  void loadTracks()
})

const handlePlayAll = () => {
  if (!playlistId.value || !tracks.value.length) return
  playList(playlistId.value, 0)
}

const handleShufflePlay = async() => {
  if (!tracks.value.length) return
  const shuffled = arrShuffle([...tracks.value]) as LX.Music.MusicInfoOnline[]
  await setTempList(`playlist_shuffle__${playlistId.value}`, shuffled)
  playList(LIST_IDS.TEMP, 0)
}

const openEditModal = () => {
  if (!playlist.value) return
  editName.value = playlist.value.name
  editDesc.value = playlist.value.description ?? ''
  editModalVisible.value = true
}

const handleSaveEdit = async() => {
  const pl = playlist.value
  const nextName = editName.value.trim()
  if (!pl || !nextName) return
  await updateUserList([{
    ...pl,
    name: nextName,
    description: editDesc.value.trim() || null,
    updatedAt: Date.now(),
  }])
  editModalVisible.value = false
}

const handleSyncSource = () => {
  if (!playlist.value) return
  void syncSourceList(playlist.value)
}

const handleDeletePlaylist = async() => {
  const pl = playlist.value
  if (!pl) return
  const confirmed = await dialog.confirm({
    message: isCollected.value ? `确定取消收藏歌单「${pl.name}」吗？` : `确定删除歌单「${pl.name}」及其内曲目吗？`,
    cancelButtonText: '取消',
    confirmButtonText: '确定',
  })
  if (!confirmed) return
  await removeUserList([pl.id])
  void router.replace({ path: '/list', query: { tab: 'playlists' } })
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.page {
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  contain: layout style paint;
}

.hero {
  flex: none;
  display: flex;
  align-items: flex-end;
  gap: 24px;
  padding: 20px 36px 18px;
}

.coverWrap {
  width: 164px;
  height: 164px;
  border-radius: 16px;
  overflow: hidden;
  flex: none;
  background-color: var(--color-button-background);
  box-shadow: 0 12px 30px rgba(0, 0, 0, 0.24);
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

.info {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.badgeRow {
  display: flex;
  align-items: center;
  gap: 10px;
}

.badge {
  font-size: 11.5px;
  font-weight: 700;
  padding: 3px 10px;
  border-radius: 999px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  opacity: 0.85;
}

.creator {
  font-size: 12.5px;
  color: var(--color-font);
  opacity: 0.56;
}

.title {
  margin: 0;
  font-size: 28px;
  font-weight: 800;
  line-height: 1.2;
  color: var(--color-font);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.desc {
  margin: 0;
  font-size: 13px;
  line-height: 1.45;
  color: var(--color-font);
  opacity: 0.62;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.metaRow {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--color-font);
  opacity: 0.52;
  font-variant-numeric: tabular-nums;
}

.actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  margin-top: 6px;
}

.playBtn,
.softBtn,
.dangerBtn {
  height: 36px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  font-size: 13px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out),
    opacity var(--motion-dur-fast) var(--motion-ease-out);

  svg {
    display: block;
    flex: none;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.playBtn {
  background-color: var(--color-font);
  color: var(--color-content-background);

  &:hover:not(:disabled) {
    opacity: 0.9;
  }
}

.softBtn {
  background-color: var(--color-button-background);
  color: var(--color-font);

  &:hover:not(:disabled) {
    background-color: var(--color-button-background-hover);
  }
}

.dangerBtn {
  background-color: var(--color-button-background);
  color: var(--color-font);
  opacity: 0.78;

  &:hover {
    opacity: 1;
    color: #ef4444;
  }
}

.spinning {
  animation: playlistSpin 0.9s linear infinite;
}

@keyframes playlistSpin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.listContainer {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 0 16px;
  box-sizing: border-box;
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
