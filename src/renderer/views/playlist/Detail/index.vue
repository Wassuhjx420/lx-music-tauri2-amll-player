<template>
  <div :class="$style.page">
    <aside :class="$style.leftCol">
      <div :class="$style.heroCard" :style="cardStyle">
        <div :class="$style.coverWrap">
          <div v-if="collageCovers.length === 4" :class="$style.coverCollage">
            <img
              v-for="(src, idx) in collageCovers"
              :key="idx"
              :src="src"
              :class="$style.collageImg"
              alt=""
              loading="eager"
              decoding="async"
            >
          </div>
          <img
            v-else-if="coverUrl"
            :src="coverUrl"
            :alt="playlist?.name || ''"
            :class="$style.coverImg"
            loading="eager"
            decoding="async"
          >
          <div v-else :class="$style.coverFallback" aria-hidden="true">
            <ListMusic :size="46" :stroke-width="1.5" />
          </div>
        </div>

        <div :class="$style.heroMeta">
          <div :class="$style.overlineRow">
            <span :class="$style.overline">{{ isCollected ? '收藏歌单' : '自建歌单' }}</span>
            <span v-if="updatedLabel" :class="$style.updatedLabel">{{ updatedLabel }}</span>
          </div>

          <h1 :class="$style.title" :title="playlist?.name || '歌单'">{{ playlist?.name || '歌单' }}</h1>

          <div :class="$style.subMeta">
            <span v-if="playlist?.creator" :class="$style.metaChip">{{ playlist?.creator }}</span>
            <span :class="$style.metaChip">{{ tracks.length }} 首</span>
            <span v-if="durationText" :class="$style.metaChip">{{ durationText }}</span>
            <span v-if="uniqueArtistCount > 0" :class="$style.metaChip">{{ uniqueArtistCount }} 位艺人</span>
          </div>

          <p v-if="playlist?.description" :class="$style.desc" :title="playlist?.description ?? ''">
            {{ playlist?.description }}
          </p>

          <div v-if="topArtists.length || (!isCollected && playlist && !playlist?.description)" :class="$style.profileSection">
            <div v-if="topArtists.length" :class="$style.artistsBlock">
              <span :class="$style.sectionLabel">常驻艺人</span>
              <div :class="$style.artistChips">
                <button
                  v-for="artist in topArtists"
                  :key="artist.name"
                  type="button"
                  :class="[$style.artistChip, { [$style.artistClickable]: Boolean(artist.source) }]"
                  :disabled="!artist.source"
                  ignore-tip
                  @click="handleOpenArtist(artist)"
                >
                  {{ artist.name }}
                </button>
              </div>
            </div>

            <button
              v-if="!isCollected && playlist && !playlist?.description"
              type="button"
              :class="$style.addDescBtn"
              ignore-tip
              @click="openEditModal(true)"
            >
              <Plus :size="13" :stroke-width="2.2" aria-hidden="true" />
              <span>添加歌单简介</span>
            </button>
          </div>
        </div>

        <div :class="$style.ctaRow">
          <button
            type="button"
            :class="$style.playPill"
            :disabled="!tracks.length"
            ignore-tip
            @click="handlePlayAll"
          >
            <Play :size="15" fill="currentColor" :stroke-width="2.2" aria-hidden="true" />
            <span>播放</span>
          </button>

          <button
            type="button"
            :class="$style.circleBtn"
            :disabled="!tracks.length"
            aria-label="随机播放"
            @click="handleShufflePlay"
          >
            <Shuffle :size="16" :stroke-width="2" aria-hidden="true" />
          </button>

          <button
            v-if="!isCollected && playlist"
            type="button"
            :class="$style.circleBtn"
            aria-label="编辑歌单"
            @click="openEditModal(false)"
          >
            <Pencil :size="15" :stroke-width="2" aria-hidden="true" />
          </button>

          <button
            v-if="isCollected && playlist?.source && playlist?.sourceListId"
            type="button"
            :class="$style.circleBtn"
            :disabled="isFetching"
            :aria-label="isFetching ? '同步中...' : '刷新来源'"
            @click="handleSyncSource"
          >
            <RefreshCw :size="15" :stroke-width="2" :class="{ [$style.spinning]: isFetching }" aria-hidden="true" />
          </button>

          <button
            v-if="playlist"
            type="button"
            :class="[$style.circleBtn, $style.dangerCircleBtn]"
            :aria-label="isCollected ? '取消收藏' : '删除歌单'"
            @click="handleDeletePlaylist"
          >
            <Trash2 :size="15" :stroke-width="2" aria-hidden="true" />
          </button>
        </div>
      </div>
    </aside>

    <section :class="$style.rightCol">
      <MusicList
        v-if="playlistId"
        :list-id="playlistId"
        :hide-title="true"
      />
    </section>

    <material-modal
      :show="editModalVisible"
      :close-btn="false"
      :bg-close="true"
      max-width="calc(100vw - 32px)"
      @close="editModalVisible = false"
    >
      <div :class="$style.modalMain">
        <header :class="$style.modalHeader">
          <h3 :class="$style.modalTitle">编辑歌单</h3>
          <button type="button" :class="$style.modalCloseBtn" :aria-label="$t('close')" @click="editModalVisible = false">
            <X :size="16" :stroke-width="2.1" aria-hidden="true" />
          </button>
        </header>
        <div :class="$style.modalBody">
          <input
            ref="nameInputRef"
            v-model="editName"
            type="text"
            :class="$style.modalInput"
            placeholder="输入歌单名称"
            maxlength="64"
            ignore-tip
            @keyup.enter="handleSaveEdit"
          >
          <textarea
            ref="descInputRef"
            v-model="editDesc"
            :class="$style.modalTextarea"
            placeholder="歌单简介（可选）"
            rows="3"
            maxlength="300"
            ignore-tip
          />
        </div>
        <footer :class="$style.modalFooter">
          <button type="button" :class="$style.modalCancel" @click="editModalVisible = false">取消</button>
          <button type="button" :class="$style.modalConfirm" :disabled="!editName.trim()" @click="handleSaveEdit">保存</button>
        </footer>
      </div>
    </material-modal>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { ListMusic, Pencil, Play, Plus, RefreshCw, Shuffle, Trash2, X } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { arrShuffle } from '@common/utils/common'
import { allMusicList, fetchingListStatus, userLists } from '@renderer/store/list/state'
import { getListMusics, removeUserList, setTempList, updateUserList } from '@renderer/store/list/action'
import syncSourceList from '@renderer/store/list/syncSourceList'
import { playList } from '@renderer/core/player/action'
import { dialog } from '@renderer/plugins/Dialog'
import { useCoverTone } from '@renderer/utils/coverTone'
import MusicList from '@renderer/views/List/MusicList/index.vue'
import { formatTotalDuration } from '@renderer/views/List/utils/librarySort'

interface TopArtist {
  name: string
  source: LX.OnlineSource | null
  count: number
}

defineOptions({
  name: 'PlaylistDetail',
})

const route = useRoute()
const router = useRouter()

const editModalVisible = ref(false)
const editName = ref('')
const editDesc = ref('')
const nameInputRef = ref<HTMLInputElement | null>(null)
const descInputRef = ref<HTMLTextAreaElement | null>(null)

const playlistId = computed(() => (typeof route.query.id === 'string' ? route.query.id : ''))
const playlist = computed(() => userLists.find((l: LX.List.UserListInfo) => l.id === playlistId.value) ?? null)
const tracks = shallowRef<LX.Music.MusicInfo[]>([])
const isCollected = computed(() => {
  const pl = playlist.value
  if (!pl) return false
  return (pl.kind ?? (pl.sourceListId ? 'collected' : 'created')) === 'collected'
})
const isFetching = computed(() => Boolean(playlistId.value && fetchingListStatus[playlistId.value]))

const collageCovers = computed<string[]>(() => {
  if (isCollected.value) return []
  if (playlist.value?.coverUrl?.trim()) return []
  const seenUrls = new Set<string>()
  const seenAlbums = new Set<string>()
  const result: string[] = []
  for (const track of tracks.value) {
    const pic = track.meta?.picUrl?.trim()
    if (!pic || seenUrls.has(pic)) continue
    const albumKey = (track.meta?.albumName ?? '').trim().toLowerCase()
    if (albumKey && seenAlbums.has(albumKey)) continue
    seenUrls.add(pic)
    if (albumKey) seenAlbums.add(albumKey)
    result.push(pic)
    if (result.length >= 4) break
  }
  if (result.length < 4) {
    for (const track of tracks.value) {
      const pic = track.meta?.picUrl?.trim()
      if (!pic || seenUrls.has(pic)) continue
      seenUrls.add(pic)
      result.push(pic)
      if (result.length >= 4) break
    }
  }
  return result.length === 4 ? result : []
})

const coverUrl = computed(() => {
  const direct = playlist.value?.coverUrl?.trim()
  if (direct) return direct
  return tracks.value.find((t: LX.Music.MusicInfo) => t.meta?.picUrl)?.meta?.picUrl ?? ''
})

const { tone } = useCoverTone(coverUrl)

const cardStyle = computed(() => ({
  '--pl-card-bg': tone.value.card,
  '--pl-card-ink': tone.value.onCard,
  '--pl-card-muted': tone.value.cardMuted,
  '--pl-card-btn-bg': tone.value.isLightCard ? '#0b0b0d' : '#ffffff',
  '--pl-card-btn-ink': tone.value.isLightCard ? '#ffffff' : '#0b0b0d',
  '--pl-card-ghost': tone.value.isLightCard ? 'rgba(11, 11, 13, 0.11)' : 'rgba(255, 255, 255, 0.14)',
  '--pl-card-ghost-hover': tone.value.isLightCard ? 'rgba(11, 11, 13, 0.2)' : 'rgba(255, 255, 255, 0.24)',
  '--pl-card-divider': tone.value.isLightCard ? 'rgba(11, 11, 13, 0.1)' : 'rgba(255, 255, 255, 0.12)',
}))

const durationText = computed(() => formatTotalDuration(tracks.value))

const updatedLabel = computed(() => {
  const ts = playlist.value?.updatedAt ?? playlist.value?.createdAt
  if (!ts || !Number.isFinite(ts)) return ''
  const date = new Date(ts)
  if (Number.isNaN(date.getTime())) return ''
  const now = new Date()
  const month = date.getMonth() + 1
  const day = date.getDate()
  if (date.getFullYear() === now.getFullYear()) return `更新于 ${month}/${day}`
  return `${date.getFullYear()}/${month}/${day}`
})

const artistStats = computed<{ uniqueCount: number, top: TopArtist[] }>(() => {
  const map = new Map<string, TopArtist>()
  for (const track of tracks.value) {
    const rawSinger = track.singer ?? ''
    const parts = rawSinger.split(/[、/&]|,\s+/)
    const trackSeen = new Set<string>()
    for (const raw of parts) {
      const name = raw.trim()
      if (!name) continue
      const key = name.toLowerCase()
      if (trackSeen.has(key)) continue
      trackSeen.add(key)
      const existing = map.get(key)
      const onlineSource = track.source !== 'local' ? track.source : null
      if (existing) {
        existing.count += 1
        if (!existing.source && onlineSource) existing.source = onlineSource
      } else {
        map.set(key, { name, source: onlineSource, count: 1 })
      }
    }
  }
  const sorted = [...map.values()].sort((a, b) => b.count - a.count)
  return {
    uniqueCount: map.size,
    top: sorted.slice(0, 5),
  }
})

const uniqueArtistCount = computed(() => artistStats.value.uniqueCount)
const topArtists = computed(() => artistStats.value.top)

let isUnmounted = false
let loadToken = 0
const loadTracks = async() => {
  const id = playlistId.value
  const token = ++loadToken
  if (!id) {
    tracks.value = []
    return
  }
  const cached = allMusicList.get(id)
  tracks.value = cached ? [...cached] : []
  const loaded = await getListMusics(id)
  if (token !== loadToken || playlistId.value !== id) return
  tracks.value = [...loaded]
}

const handleMyListUpdate = (ids: string[]) => {
  if (playlistId.value && ids.includes(playlistId.value)) void loadTracks()
}

watch(playlistId, () => {
  void loadTracks()
}, { immediate: true })

onMounted(() => {
  window.app_event.on('myListUpdate', handleMyListUpdate)
})

onBeforeUnmount(() => {
  isUnmounted = true
  window.app_event.off('myListUpdate', handleMyListUpdate)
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

const handleOpenArtist = (artist: TopArtist) => {
  if (!artist.source) return
  void router.push({
    path: '/singer/detail',
    query: {
      source: artist.source,
      name: artist.name,
    },
  })
}

const openEditModal = (focusDesc = false) => {
  if (!playlist.value) return
  editName.value = playlist.value.name
  editDesc.value = playlist.value.description ?? ''
  editModalVisible.value = true
  void nextTick(() => {
    if (focusDesc) descInputRef.value?.focus()
    else nameInputRef.value?.focus()
  })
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
  const deletingListId = playlistId.value
  const confirmed = await dialog.confirm({
    message: isCollected.value ? `确定取消收藏歌单「${pl.name}」吗？` : `确定删除歌单「${pl.name}」及其内曲目吗？`,
    cancelButtonText: '取消',
    confirmButtonText: '确定',
  })
  if (!confirmed) return
  await removeUserList([pl.id])
  if (!isUnmounted && playlistId.value === deletingListId) {
    void router.replace({ path: '/list', query: { tab: 'playlists' } })
  }
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.page {
  width: 100%;
  height: 100%;
  display: flex;
  flex-flow: row nowrap;
  gap: 24px;
  padding: 6px 24px 0;
  box-sizing: border-box;
  overflow: hidden;
  contain: layout style paint;
}

.leftCol {
  flex: none;
  width: clamp(244px, 24vw, 294px);
  display: flex;
  flex-direction: column;
  padding-bottom: 104px;
  min-height: 0;
  box-sizing: border-box;
}

.heroCard {
  flex: 1 1 auto;
  min-height: 0;
  max-height: 100%;
  overflow-y: auto;
  border-radius: 24px;
  padding: 18px;
  box-sizing: border-box;
  background-color: var(--pl-card-bg);
  color: var(--pl-card-ink);
  box-shadow: 0 18px 40px -12px rgba(0, 0, 0, 0.35);
  display: flex;
  flex-direction: column;
  gap: 14px;
  transition: background-color 480ms cubic-bezier(0.22, 1, 0.36, 1), color 240ms ease;

  &::-webkit-scrollbar {
    width: 0;
  }
}

.coverWrap {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 16px;
  overflow: hidden;
  flex: none;
  background-color: rgba(0, 0, 0, 0.16);
  box-shadow: 0 12px 28px rgba(0, 0, 0, 0.28);
}

.coverCollage {
  width: 100%;
  height: 100%;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-rows: repeat(2, minmax(0, 1fr));
  gap: 2px;
  background-color: rgba(0, 0, 0, 0.22);
}

.collageImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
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
  color: var(--pl-card-muted);
}

.heroMeta {
  display: flex;
  flex-direction: column;
  gap: 7px;
  min-height: 0;
}

.overlineRow {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.overline {
  font-size: 12px;
  font-weight: 600;
  color: var(--pl-card-muted);
  letter-spacing: 0.02em;
}

.updatedLabel {
  font-size: 11px;
  font-weight: 500;
  color: var(--pl-card-muted);
  opacity: 0.78;
  .mixin-tabular-nums();
}

.title {
  margin: 0;
  font-size: clamp(20px, 2vw, 25px);
  font-weight: 800;
  line-height: 1.15;
  letter-spacing: -0.025em;
  color: var(--pl-card-ink);
  .mixin-ellipsis-2();
  word-break: normal;
  overflow-wrap: break-word;
}

.subMeta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 2px;
}

.metaChip {
  display: inline-flex;
  align-items: center;
  padding: 3px 9px;
  border-radius: 999px;
  background-color: var(--pl-card-ghost);
  color: var(--pl-card-ink);
  font-size: 11.5px;
  font-weight: 600;
  max-width: 100%;
  .mixin-tabular-nums();
  .mixin-ellipsis-1();
}

.desc {
  margin: 4px 0 0;
  font-size: 12.5px;
  line-height: 1.48;
  color: var(--pl-card-muted);
  .mixin-ellipsis(3);
  word-break: normal;
  overflow-wrap: break-word;
}

.profileSection {
  margin-top: 6px;
  padding-top: 12px;
  border-top: 1px solid var(--pl-card-divider);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.artistsBlock {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.sectionLabel {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
  color: var(--pl-card-muted);
  opacity: 0.85;
}

.artistChips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.artistChip {
  max-width: 100%;
  height: 24px;
  padding: 0 9px;
  border: none;
  border-radius: 999px;
  background-color: var(--pl-card-ghost);
  color: var(--pl-card-ink);
  font-size: 11.5px;
  font-weight: 500;
  line-height: 24px;
  text-align: left;
  cursor: default;
  outline: none;
  .mixin-ellipsis-1();
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.artistClickable {
  cursor: pointer;

  &:hover {
    background-color: var(--pl-card-ghost-hover);
  }
}

.addDescBtn {
  align-self: flex-start;
  height: 26px;
  padding: 0 2px;
  border: none;
  background: transparent;
  color: var(--pl-card-muted);
  font-size: 12px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  outline: none;
  opacity: 0.8;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out), color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    opacity: 1;
    color: var(--pl-card-ink);
  }
}

.ctaRow {
  margin-top: auto;
  padding-top: 6px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.playPill {
  height: 40px;
  padding: 0 20px;
  border: none;
  border-radius: 999px;
  background-color: var(--pl-card-btn-bg);
  color: var(--pl-card-btn-ink);
  font-size: 13.5px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  cursor: pointer;
  outline: none;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);

  svg {
    display: block;
    flex: none;
  }

  &:hover:not(:disabled) {
    opacity: 0.9;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.circleBtn {
  width: 40px;
  height: 40px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background-color: var(--pl-card-ghost);
  color: var(--pl-card-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out),
    transform var(--motion-dur-press) var(--motion-spring-30);

  svg {
    display: block;
    flex: none;
  }

  &:hover:not(:disabled) {
    background-color: var(--pl-card-ghost-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function:
      var(--motion-ease-out),
      var(--motion-ease-out),
      var(--motion-ease-press-down);
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.dangerCircleBtn {
  &:hover:not(:disabled) {
    background-color: rgba(239, 68, 68, 0.22);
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

.rightCol {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.modalMain {
  width: 380px;
  max-width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
}

.modalHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  box-sizing: border-box;
  border-bottom: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.modalTitle {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--color-font);
}

.modalCloseBtn {
  width: 30px;
  height: 30px;
  flex: none;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);
  }
}

.modalBody {
  padding: 16px 20px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.modalInput,
.modalTextarea {
  width: 100%;
  box-sizing: border-box;
  border: 1px solid var(--ym-line-strong);
  border-radius: 12px;
  background-color: var(--color-button-background);
  color: var(--color-font);
  padding: 10px 12px;
  font-size: 13.5px;
  outline: none;
  font-family: inherit;
  transition: border-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:focus {
    border-color: var(--ym-ink, var(--color-font));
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
  padding: 12px 20px 16px;
  box-sizing: border-box;
  border-top: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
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
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.modalCancel {
  background-color: var(--color-button-background);
  color: var(--color-font);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}

.modalConfirm {
  background-color: var(--ym-ink, var(--color-font));
  color: var(--color-content-background);

  &:hover:not(:disabled) {
    opacity: 0.88;
  }

  &:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
}

@media (max-width: 820px) {
  .page {
    flex-direction: column;
    gap: 12px;
    padding: 4px 16px 0;
  }

  .leftCol {
    width: 100%;
    padding-bottom: 0;
  }

  .heroCard {
    flex-direction: row;
    align-items: center;
    padding: 14px;
    max-height: none;
  }

  .coverWrap {
    width: 104px;
    height: 104px;
  }

  .desc,
  .profileSection {
    display: none;
  }

  .ctaRow {
    margin-top: 0;
    margin-left: auto;
  }
}
</style>
