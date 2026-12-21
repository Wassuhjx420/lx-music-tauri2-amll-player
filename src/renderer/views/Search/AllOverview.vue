<template>
  <div ref="scrollRef" :class="$style.overview" class="scroll">
    <div v-if="isAllEmpty && !isLoading" :class="$style.emptyState">
      <p>{{ emptyMessage }}</p>
    </div>

    <div v-else :class="$style.grid">
      <div :class="$style.leftCol">
        <section v-if="songsPreview.length || isLoadingSongs" :class="$style.section">
          <div :class="$style.sectionHead">
            <h2 :class="$style.sectionTitle">{{ $t('search__all_songs') }}</h2>
          </div>

          <div :class="$style.songList">
            <div
              v-for="song in songsPreview"
              :key="song.id"
              :class="[$style.songRow, { [$style.playing]: isPlayingSong(song) }]"
              @dblclick="handlePlaySong(song)"
            >
              <div :class="$style.songMain">
                <div :class="$style.coverWrap" @click.stop="handlePlaySong(song)" @dblclick.stop>
                  <common-music-pic :music-info="song" />
                  <div :class="$style.coverPlay" aria-hidden="true">
                    <Play :size="14" :stroke-width="2.3" fill="currentColor" />
                  </div>
                </div>
                <div :class="$style.songMeta">
                  <div :class="$style.songTitleLine">
                    <AudioLines v-if="isPlayingSong(song)" :size="14" :stroke-width="2.2" :class="$style.playingBars" aria-hidden="true" />
                    <span :class="$style.songTitle">{{ song.name }}</span>
                    <common-explicit-badge v-if="isExplicitSong(song)" />
                  </div>
                  <div :class="$style.songSub">
                    <common-singer-links :source="song.source" :singer="song.singer" />
                  </div>
                </div>
              </div>

              <div :class="$style.songAlbum">
                <span
                  v-if="canOpenAlbum(song)"
                  class="album-link"
                  @click.stop="toAlbum(song)"
                >{{ song.meta.albumName }}</span>
                <span v-else>{{ song.meta.albumName }}</span>
              </div>

              <div :class="$style.songActions" @dblclick.stop>
                <button
                  type="button"
                  :class="[$style.iconBtn, { [$style.loved]: lovedIds.has(song.id) }]"
                  :aria-label="lovedIds.has(song.id) ? $t('player__uncollect') : $t('player__collect')"
                  @click.stop="toggleLoveSong(song)"
                >
                  <Heart :size="15" :stroke-width="1.9" :fill="lovedIds.has(song.id) ? 'currentColor' : 'none'" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  :class="$style.iconBtn"
                  :aria-label="$t('list__add_to')"
                  @click.stop="emit('add-to-list', song)"
                >
                  <ListPlus :size="15" :stroke-width="1.9" aria-hidden="true" />
                </button>
              </div>

              <div :class="$style.songTime">{{ song.interval ? song.interval : '--:--' }}</div>
            </div>
          </div>

          <button
            v-if="songsTotal > 0"
            type="button"
            :class="$style.viewAllLink"
            @click="emit('switch-type', 'music')"
          >
            {{ $t('search__view_all_songs', { num: songsTotal }) }}
          </button>
        </section>

        <section v-if="albumsPreview.length" :class="$style.section">
          <div :class="$style.sectionHead">
            <h2 :class="$style.sectionTitle">{{ $t('search__all_albums') }}</h2>
          </div>

          <div :class="$style.albumGrid">
            <div
              v-for="album in albumsPreview"
              :key="album.id"
              :class="$style.albumCard"
              @click="openAlbum(album)"
            >
              <div :class="$style.albumCoverBox">
                <img v-if="album.img" :src="toThumbPicUrl(album.img, 300)" :class="$style.coverImg" loading="lazy" decoding="async">
                <div v-else :class="$style.coverFallback">
                  <Disc3 :size="24" :stroke-width="1.6" aria-hidden="true" />
                </div>
                <div :class="$style.cardPlayBadge" aria-hidden="true">
                  <Play :size="13" :stroke-width="2.2" fill="currentColor" />
                </div>
              </div>
              <div :class="$style.albumName">{{ album.name }}</div>
              <div :class="$style.albumSub">
                <span>{{ album.time ? album.time : album.author }}</span>
              </div>
            </div>
          </div>

          <button
            v-if="albumsTotal > 0"
            type="button"
            :class="$style.viewAllLink"
            @click="emit('switch-type', 'album')"
          >
            {{ $t('search__view_all_albums', { num: albumsTotal }) }}
          </button>
        </section>
      </div>

      <div :class="$style.rightCol">
        <section v-if="artistsPreview.length" :class="$style.section">
          <div :class="$style.sectionHead">
            <h2 :class="$style.sectionTitle">{{ $t('search__all_artists') }}</h2>
            <button
              v-if="artistsTotal > 0"
              type="button"
              :class="$style.allLink"
              @click="emit('switch-type', 'singer')"
            >
              <span>{{ $t('search__view_all_short', { num: artistsTotal }) }}</span>
              <ChevronRight :size="14" :stroke-width="2" aria-hidden="true" />
            </button>
          </div>

          <div :class="$style.artistList">
            <div
              v-for="artist in artistsPreview"
              :key="artist.id"
              :class="$style.artistCard"
              @click="openArtist(artist)"
            >
              <div :class="$style.artistAvatarWrap">
                <img v-if="artist.img" :src="toThumbPicUrl(artist.img, 240)" :class="$style.coverImg" loading="lazy" decoding="async">
                <div v-else :class="$style.coverFallback">
                  <User :size="20" :stroke-width="1.7" aria-hidden="true" />
                </div>
              </div>
              <div :class="$style.artistName">{{ artist.name }}</div>
              <button
                type="button"
                :class="$style.artistBtn"
                @click.stop="openArtist(artist)"
              >
                {{ $t('search__artist_view') }}
              </button>
            </div>
          </div>
        </section>

        <section v-if="playlistsPreview.length" :class="$style.section">
          <div :class="$style.sectionHead">
            <h2 :class="$style.sectionTitle">{{ $t('search__all_playlists') }}</h2>
            <button
              v-if="playlistsTotal > 0"
              type="button"
              :class="$style.allLink"
              @click="emit('switch-type', 'songlist')"
            >
              <span>{{ $t('search__view_all_short', { num: playlistsTotal }) }}</span>
              <ChevronRight :size="14" :stroke-width="2" aria-hidden="true" />
            </button>
          </div>

          <div :class="$style.playlistRows">
            <div
              v-for="pl in playlistsPreview"
              :key="pl.id"
              :class="$style.playlistRow"
              @click="openPlaylist(pl)"
            >
              <div :class="$style.playlistThumb">
                <img v-if="pl.img" :src="toThumbPicUrl(pl.img, 240)" :class="$style.coverImg" loading="lazy" decoding="async">
                <div v-else :class="$style.coverFallback">
                  <ListMusic :size="18" :stroke-width="1.8" aria-hidden="true" />
                </div>
              </div>
              <div :class="$style.playlistMeta">
                <div :class="$style.playlistName">{{ pl.name }}</div>
                <div :class="$style.playlistAuthor">{{ pl.author }}</div>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { LIST_IDS } from '@common/constants'
import { AudioLines, ChevronRight, Disc3, Heart, ListMusic, ListPlus, Play, User } from '@lucide/vue'
import { searchText } from '@renderer/store/search/state'
import { addHistoryWord } from '@renderer/store/search/action'
import { search as searchMusic, listInfos as musicListInfos } from '@renderer/store/search/music'
import { search as searchAlbum, listInfos as albumListInfos } from '@renderer/store/search/album'
import { search as searchSinger, listInfos as singerListInfos } from '@renderer/store/search/singer'
import { search as searchSonglist, listInfos as songlistListInfos } from '@renderer/store/search/songlist'
import type { ListInfoItem } from '@renderer/store/songList/state'
import { loveList } from '@renderer/store/list/state'
import { addListMusics, getListMusics, removeListMusics, setTempList } from '@renderer/store/list/action'
import { playMusicInfo } from '@renderer/store/player/state'
import { playList } from '@renderer/core/player/action'
import { assertApiSupport } from '@renderer/store/utils'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'
import useAlbumLink from '@renderer/utils/useAlbumLink'
import { useI18n } from '@root/lang'

type SearchSource = LX.OnlineSource | 'all'

const props = defineProps<{
  sourceId: SearchSource
}>()

const emit = defineEmits<{
  (e: 'switch-type', type: 'music' | 'album' | 'singer' | 'songlist'): void
  (e: 'add-to-list', music: LX.Music.MusicInfo): void
}>()

const t = useI18n()
const router = useRouter()
const route = useRoute()
const { canOpenAlbum, toAlbum } = useAlbumLink()

const scrollRef = ref<HTMLElement | null>(null)
const isLoadingSongs = ref(false)
const isLoadingOthers = ref(false)
const lovedIds = ref<Set<string>>(new Set())

const syncLovedSet = async() => {
  try {
    const list = await getListMusics(loveList.id)
    lovedIds.value = new Set(list.map(m => m.id))
  } catch {}
}

const onListUpdated = (listIds: string[]) => {
  if (Array.isArray(listIds) && listIds.includes(loveList.id)) {
    void syncLovedSet()
  }
}

onMounted(() => {
  void syncLovedSet()
  window.app_event.on('myListUpdate', onListUpdated)
})

onBeforeUnmount(() => {
  window.app_event.off('myListUpdate', onListUpdated)
})

let requestSeq = 0

const runAllSearch = async(text: string, sourceId: SearchSource) => {
  const q = text.trim()
  if (!q) return
  const seq = ++requestSeq
  isLoadingSongs.value = true
  isLoadingOthers.value = true
  scrollRef.value?.scrollTo({ top: 0 })
  void addHistoryWord(q)

  const tasks: Array<Promise<unknown>> = []

  if (musicListInfos[sourceId]) {
    tasks.push(searchMusic(q, 1, sourceId).catch(() => []).finally(() => {
      if (seq === requestSeq) isLoadingSongs.value = false
    }))
  } else {
    isLoadingSongs.value = false
  }

  const albumTarget: SearchSource = albumListInfos[sourceId] ? sourceId : 'all'
  const singerTarget: SearchSource = singerListInfos[sourceId] ? sourceId : 'all'
  const songlistTarget: SearchSource = songlistListInfos[sourceId] ? sourceId : 'all'

  tasks.push(searchAlbum(q, 1, albumTarget).catch(() => []))
  tasks.push(searchSinger(q, 1, singerTarget).catch(() => []))
  tasks.push(searchSonglist(q, 1, songlistTarget).catch(() => []))

  await Promise.all(tasks)
  if (seq === requestSeq) {
    isLoadingSongs.value = false
    isLoadingOthers.value = false
  }
}

const getActiveSource = (): SearchSource => (props.sourceId as SearchSource) ?? 'all'

watch(() => [searchText.value, props.sourceId as SearchSource] as const, ([text, src]) => {
  setTimeout(() => {
    void runAllSearch(text, src ?? 'all')
  })
}, { immediate: true })

const musicBucket = computed(() => {
  const src = getActiveSource()
  return musicListInfos[src] ?? musicListInfos.all
})
const albumBucket = computed(() => {
  const src = getActiveSource()
  return albumListInfos[src] ?? albumListInfos.all
})
const singerBucket = computed(() => {
  const src = getActiveSource()
  return singerListInfos[src] ?? singerListInfos.all
})
const songlistBucket = computed(() => {
  const src = getActiveSource()
  return songlistListInfos[src] ?? songlistListInfos.all
})

const songsPreview = computed(() => musicBucket.value.list.slice(0, 5))
const songsTotal = computed(() => musicBucket.value.total || musicBucket.value.list.length)

const albumsPreview = computed(() => albumBucket.value.list.slice(0, 4))
const albumsTotal = computed(() => albumBucket.value.total || albumBucket.value.list.length)

const artistsPreview = computed(() => singerBucket.value.list.slice(0, 1))
const artistsTotal = computed(() => singerBucket.value.total || singerBucket.value.list.length)

const playlistsPreview = computed(() => songlistBucket.value.list.slice(0, 4))
const playlistsTotal = computed(() => songlistBucket.value.total || songlistBucket.value.list.length)

const isLoading = computed(() => isLoadingSongs.value || isLoadingOthers.value)

const isAllEmpty = computed(() => {
  return !songsPreview.value.length &&
    !albumsPreview.value.length &&
    !artistsPreview.value.length &&
    !playlistsPreview.value.length
})

const emptyMessage = computed(() => musicBucket.value.noItemLabel || t('no_item'))

const isPlayingSong = (song: LX.Music.MusicInfo): boolean => {
  const current = playMusicInfo.musicInfo
  if (!current) return false
  const currentId = 'progress' in current ? current.metadata.musicInfo.id : current.id
  return currentId === song.id
}

const isExplicitSong = (song: LX.Music.MusicInfo): boolean => {
  return Boolean((song as unknown as { explicit?: boolean }).explicit)
}

const handlePlaySong = async(song: LX.Music.MusicInfo) => {
  if (!assertApiSupport(song.source)) return
  const tracks = songsPreview.value.some(item => item.id === song.id)
    ? [...songsPreview.value]
    : [song]
  await setTempList('online__search_all', tracks as LX.Music.MusicInfoOnline[])
  const targetIndex = tracks.findIndex(item => item.id === song.id)
  playList(LIST_IDS.TEMP, targetIndex > -1 ? targetIndex : 0)
}

const toggleLoveSong = async(song: LX.Music.MusicInfo) => {
  const next = new Set(lovedIds.value)
  if (next.has(song.id)) {
    next.delete(song.id)
    lovedIds.value = next
    await removeListMusics({ listId: loveList.id, ids: [song.id] })
  } else {
    next.add(song.id)
    lovedIds.value = next
    await addListMusics(loveList.id, [song])
  }
}

const openDetail = (path: string, item: ListInfoItem) => {
  void router.push({
    path,
    query: {
      source: item.source,
      id: item.id,
      name: item.name,
      picUrl: item.img,
      fromName: route.name as string,
    },
  })
}

const openAlbum = (item: ListInfoItem) => { openDetail('/album/detail', item) }
const openArtist = (item: ListInfoItem) => { openDetail('/singer/detail', item) }
const openPlaylist = (item: ListInfoItem) => { openDetail('/songList/detail', item) }
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.overview {
  position: absolute;
  inset: 0;
  padding: 14px 28px 28px;
  box-sizing: border-box;
}

.emptyState {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;

  p {
    margin: 0;
    font-size: 16px;
    font-weight: 500;
    color: var(--ym-muted);
  }
}

.grid {
  display: grid;
  grid-template-columns: minmax(0, 1.65fr) minmax(248px, 1fr);
  gap: 28px;
  align-items: start;
}

@media (max-width: 960px) {
  .grid {
    grid-template-columns: minmax(0, 1fr);
    gap: 24px;
  }
}

.leftCol,
.rightCol {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 26px;
}

.section {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.sectionHead {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}

.sectionTitle {
  margin: 0;
  font-size: 17px;
  font-weight: 700;
  letter-spacing: -0.015em;
  color: var(--ym-ink);
}

.allLink,
.viewAllLink {
  border: none;
  background: transparent;
  padding: 2px 0;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;
  align-self: flex-start;
  transition: color @transition-fast;

  &:hover {
    color: var(--ym-ink);
  }
}

.songList {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.songRow {
  height: 54px;
  padding: 0 10px;
  border-radius: 10px;
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(0, 0.9fr) auto auto;
  align-items: center;
  gap: 12px;
  box-sizing: border-box;
  transition: background-color 140ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);

    .coverPlay {
      opacity: 1;
    }

    .songActions {
      opacity: 1;
    }
  }

  &.playing {
    background-color: var(--ym-glass-surface);

    .songTitle,
    .playingBars {
      color: var(--color-primary);
    }
  }
}

.songMain {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 2px;
}

.coverWrap {
  position: relative;
  flex: none;
  cursor: pointer;
}

.coverPlay {
  position: absolute;
  left: 0;
  top: 0;
  width: 38px;
  height: 38px;
  border-radius: 8px;
  background-color: rgba(0, 0, 0, 0.48);
  color: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity @transition-fast;
}

.songMeta {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.songTitleLine {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.playingBars {
  flex: none;
}

.songTitle {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.songSub {
  font-size: 12px;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.songAlbum {
  min-width: 0;
  font-size: 12.5px;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.songActions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  opacity: 0;
  transition: opacity @transition-fast;

  &:has(.loved) {
    opacity: 1;
  }
}

.iconBtn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  transition: color @transition-fast, background-color @transition-fast;

  &:hover {
    color: var(--ym-ink);
    background-color: var(--ym-glass-raised);
  }

  &.loved {
    color: var(--color-primary);
  }
}

.songTime {
  font-size: 12.5px;
  color: var(--ym-faint);
  font-variant-numeric: tabular-nums;
  min-width: 38px;
  text-align: right;
}

.albumGrid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 16px;
}

.albumCard {
  min-width: 0;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 7px;

  &:hover {
    .cardPlayBadge {
      opacity: 1;
    }
  }
}

.albumCoverBox {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 14px;
  overflow: hidden;
  background-color: var(--ym-surface);
  box-shadow: 0 8px 20px rgba(0, 0, 0, 0.16);
}

.cardPlayBadge {
  position: absolute;
  right: 8px;
  bottom: 8px;
  width: 30px;
  height: 30px;
  border-radius: 50%;
  background-color: var(--ym-surface);
  color: var(--ym-ink);
  border: 1px solid var(--ym-line-strong);
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity @transition-fast;
  box-shadow: 0 6px 14px rgba(0, 0, 0, 0.25);
}

.albumName {
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.albumSub {
  font-size: 11.5px;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.artistList {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.artistCard {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 8px 10px;
  margin: 0 -10px;
  border-radius: 14px;
  cursor: pointer;
  transition: background-color 140ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);
  }
}

.artistAvatarWrap {
  width: 56px;
  height: 56px;
  border-radius: 50%;
  overflow: hidden;
  flex: none;
  background-color: var(--ym-surface);
  box-shadow: 0 6px 16px rgba(0, 0, 0, 0.16);
}

.artistName {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 14.5px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.artistBtn {
  flex: none;
  height: 30px;
  padding: 0 14px;
  border-radius: @radius-pill;
  border: 1px solid var(--ym-line-strong);
  background-color: var(--ym-glass-surface);
  color: var(--ym-ink);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color @transition-fast, border-color @transition-fast;

  &:hover {
    background-color: var(--ym-glass-raised);
  }
}

.playlistRows {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.playlistRow {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 6px 8px;
  margin: 0 -8px;
  border-radius: 10px;
  cursor: pointer;
  transition: background-color 140ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);
  }
}

.playlistThumb {
  width: 44px;
  height: 44px;
  border-radius: 8px;
  overflow: hidden;
  flex: none;
  background-color: var(--ym-surface);
}

.playlistMeta {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.playlistName {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.playlistAuthor {
  font-size: 12px;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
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
  color: var(--ym-faint);
}
</style>
