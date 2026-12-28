<template>
  <div :class="$style.container">
    <aside :class="$style.leftCol">
      <div :class="$style.coverWrap">
        <img
          v-if="coverUrl"
          :src="coverUrl"
          loading="eager"
          decoding="async"
          alt=""
        >
        <div v-else :class="$style.emptyCover">
          <Disc3 :size="52" :stroke-width="1.5" aria-hidden="true" />
        </div>
      </div>

      <div :class="$style.metaLine">
        <span>{{ labels.albumOverline }}</span>
        <span v-if="albumDetailInfo.info.publishTime">{{ albumDetailInfo.info.publishTime }}</span>
      </div>

      <h1
        :class="[$style.albumTitle, { [$style.titleShort]: isShortTitle }]"
        :title="albumDetailInfo.info.name"
      >
        <span :class="$style.titleText">{{ albumDetailInfo.info.name || labels.albumOverline }}</span>
        <common-explicit-badge v-if="albumDetailInfo.info.explicit" />
      </h1>

      <div v-if="albumDetailInfo.info.author" :class="$style.artistRow">
        <span :class="$style.artistDot" aria-hidden="true">
          <User :size="14" :stroke-width="2" />
        </span>
        <common-singer-links :source="albumDetailInfo.source" :singer="albumDetailInfo.info.author" />
      </div>

      <div :class="$style.ctaRow">
        <button
          type="button"
          :class="$style.playPill"
          :disabled="!!albumDetailInfo.noItemLabel"
          ignore-tip
          @click="playAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.list)"
        >
          <Play :size="15" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
          <span>{{ $t('list__play') }}</span>
        </button>

        <button
          type="button"
          :class="$style.circleBtn"
          :disabled="!!albumDetailInfo.noItemLabel || !albumDetailInfo.list.length"
          :aria-label="labels.shufflePlay"
          @click="handleShufflePlay"
        >
          <Shuffle :size="16" :stroke-width="2" aria-hidden="true" />
        </button>

        <button
          type="button"
          :class="[$style.circleBtn, { [$style.collected]: isCollected }]"
          :disabled="!!albumDetailInfo.noItemLabel"
          :aria-label="isCollected ? labels.uncollectAlbum : labels.collectAlbum"
          :title="isCollected ? labels.uncollectAlbum : labels.collectAlbum"
          @click="handleCollect"
        >
          <common-like-heart ref="heartRef" :loved="isCollected" :size="17" />
        </button>
      </div>
    </aside>

    <section :class="$style.rightCol">
      <div :class="$style.tracksHeader">
        <h2 :class="$style.tracksHeading">{{ labels.tracksHeading }}</h2>
        <div :class="$style.tracksStats">
          <span v-if="resolvedSongCount != null">
            {{ $t('album__song_count', { num: resolvedSongCount }) }}
          </span>
          <span v-if="totalDurationText" :class="$style.statsDot">· {{ totalDurationText }}</span>
        </div>
      </div>

      <div :class="$style.headerDivider" />

      <div ref="listRef" v-scroll-edge-fade class="scroll" :class="$style.trackScroll">
        <div v-if="albumDetailInfo.noItemLabel" :class="$style.emptyState">
          <p v-text="albumDetailInfo.noItemLabel" />
        </div>

        <template v-else>
          <div :class="$style.trackList">
            <div
              v-for="(item, index) in albumDetailInfo.list"
              :key="item.id"
              :class="[
                $style.trackRow,
                {
                  [$style.trackPlaying]: isPlayingItem(item),
                  [$style.trackSelected]: rightClickIndex === index,
                },
              ]"
              @dblclick="handlePlayList(index)"
              @contextmenu.prevent="handleRowRightClick($event, item, index)"
            >
              <button
                type="button"
                :class="$style.indexCell"
                ignore-tip
                :aria-label="$t('list__play')"
                @click.stop="handlePlayList(index)"
              >
                <common-playing-bars v-if="isPlayingItem(item)" :size="14" :class="$style.playingBars" />
                <template v-else>
                  <span :class="$style.indexNum">{{ trackNumber(index) }}</span>
                  <Play :size="13" fill="currentColor" :stroke-width="2" :class="$style.indexPlay" aria-hidden="true" />
                </template>
              </button>

              <div :class="$style.titleCell">
                <span :class="$style.trackName" :title="item.name">{{ item.name }}</span>
                <common-explicit-badge v-if="albumDetailInfo.explicitIds && albumDetailInfo.explicitIds.has(item.id)" />
                <span v-if="getGuestArtists(item)" :class="$style.guestArtists">
                  <common-singer-links :source="item.source" :singer="getGuestArtists(item)" />
                </span>
              </div>

              <div :class="$style.rowRight">
                <span v-if="getQualityTag(item)" :class="$style.qualityTag">{{ getQualityTag(item) }}</span>

                <button
                  type="button"
                  :class="[$style.likeBtn, { [$style.likeVisible]: isTrackLiked(item.id) }]"
                  :aria-label="isTrackLiked(item.id) ? '取消喜欢' : '喜欢'"
                  ignore-tip
                  @click.stop="handleToggleLike(item)"
                >
                  <Heart
                    :size="15"
                    :stroke-width="2"
                    :fill="isTrackLiked(item.id) ? 'currentColor' : 'none'"
                    aria-hidden="true"
                  />
                </button>

                <span :class="$style.durationCell">{{ item.interval || '--:--' }}</span>
              </div>
            </div>
          </div>

          <div v-if="albumDetailInfo.total > albumDetailInfo.limit" :class="$style.paginationWrap">
            <material-pagination
              :count="albumDetailInfo.total"
              :limit="albumDetailInfo.limit"
              :page="albumDetailInfo.page"
              @btn-click="togglePage"
            />
          </div>

          <footer v-if="footerMetaText || albumDetailInfo.info.desc" :class="$style.albumFooter">
            <p v-if="footerMetaText" :class="$style.footerMeta">{{ footerMetaText }}</p>
            <p v-if="albumDetailInfo.info.desc" :class="$style.footerDesc">{{ albumDetailInfo.info.desc }}</p>
          </footer>
        </template>
      </div>
    </section>

    <common-list-add-modal v-model:show="isShowListAdd" :music-info="selectedAddMusicInfo" teleport="#root" />
    <common-download-modal v-model:show="isShowDownload" :music-info="selectedDownloadMusicInfo" teleport="#root" />
    <MusicToggleModal
      v-model:show="isShowMusicToggleModal"
      :music-info="selectedToggleMusicInfo || undefined"
      @toggle="handleConfirmToggleSource"
    />
    <TrackContextMenu
      :show="isShowItemMenu"
      :x="menuLocation.x"
      :y="menuLocation.y"
      :track="menuTargetTrack"
      :liked="menuTargetTrack ? isTrackLiked(menuTargetTrack.id) : false"
      :show-like-action="true"
      :show-add-to-playlist="true"
      :show-download="menuCanDownload"
      :show-toggle-source="menuCanToggleSource"
      :show-copy-name="true"
      :can-open-album="false"
      @update:show="handleMenuVisibleChange"
      @play="handleMenuPlay"
      @add-to-queue="handleMenuAddToQueue"
      @toggle-like="handleMenuToggleLike"
      @add-to-playlist="handleMenuAddToPlaylist"
      @download="handleMenuDownload"
      @toggle-source="handleMenuToggleSource"
      @copy-name="handleMenuCopyName"
      @open-artist="handleMenuOpenArtist"
    />
  </div>
</template>

<script lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { Disc3, Heart, Play, Shuffle, User } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { clipboardWriteText } from '@common/utils/electron'
import { albumDetailInfo } from '@renderer/store/album/state'
import { setVisibleAlbumDetail } from '@renderer/store/album/action'
import { allMusicList } from '@renderer/store/list/state'
import { addListMusics, getListMusics, removeListMusics } from '@renderer/store/list/action'
import { addTempPlayList } from '@renderer/store/player/action'
import { playMusicInfo } from '@renderer/store/player/state'
import { playNext } from '@renderer/core/player'
import { appSetting } from '@renderer/store/setting'
import { assertApiSupport } from '@renderer/store/utils'
import { isAlbumSaved, normalizeSongCount } from '@renderer/store/library'
import { cancelPendingUnlike, markPendingUnlike, pendingUnlikeIds } from '@renderer/store/library/pendingUnlike'
import { formatMusicName } from '@renderer/utils'
import { showToast } from '@renderer/utils/toast'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'
import { useCoverTone } from '@renderer/utils/coverTone'
import { formatTotalDuration } from '@renderer/views/List/utils/librarySort'
import TrackContextMenu from '@renderer/components/common/TrackContextMenu.vue'
import MusicToggleModal from '@renderer/views/List/MusicList/components/MusicToggleModal.vue'
import { playAlbumDetail, toggleAlbumCollect } from './action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'

const source = ref<LX.Source>('wy')
const id = ref<string>('')
const albumName = ref<string>('')
const singer = ref<string>('')
const page = ref<number>(1)
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)

const pickText = (...values: Array<string | null | undefined>): string | null => {
  for (const value of values) {
    if (value?.trim()) return value
  }
  return null
}

const splitArtists = (raw: string | null | undefined): string[] => {
  if (!raw) return []
  return raw
    .split(/[、/&]|,\s+/)
    .map(s => s.trim())
    .filter(Boolean)
}

interface Query {
  source?: string
  id?: string
  name?: string
  singer?: string
  page?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _id = to.query.id
  let _name: string | undefined = to.query.name
  let _singer: string | undefined = to.query.singer
  let _page: string | undefined = to.query.page
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  if ((_id == null && _name == null) || (_source == null && _name == null)) {
    if (albumDetailInfo.key) {
      _source = albumDetailInfo.source
      _id = albumDetailInfo.id
      _name = albumDetailInfo.info.name
      _singer = albumDetailInfo.info.author
      _page = albumDetailInfo.page.toString()
      _picUrl = albumDetailInfo.info.img
    } else {
      setVisibleAlbumDetail(false)
      next({ path: '/search', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, id: _id, name: _name, singer: _singer, page: _page, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleAlbumDetail(true)
  source.value = (_source?.trim() ? _source : 'wy') as LX.Source
  id.value = _id ?? ''
  albumName.value = _name ?? ''
  singer.value = _singer ?? ''
  page.value = _page ? parseInt(_page) : 1
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}

export default {
  components: {
    Disc3,
    Heart,
    MusicToggleModal,
    Play,
    Shuffle,
    TrackContextMenu,
    User,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  beforeRouteLeave() {
    setVisibleAlbumDetail(false)
  },
  setup() {
    const router = useRouter()
    const route = useRoute()
    const t = useI18n()

    const {
      listRef,
      albumDetailInfo,
      getListData,
      handlePlayList,
    } = useList()

    const coverUrl = computed(() => picUrl.value || (albumDetailInfo.info.img ?? ''))
    useCoverTone(coverUrl, { syncAmbient: true })

    // Track liked state from LOVE list + shared pendingUnlike
    const loveVersion = ref(0)
    const refreshLoveList = () => {
      void getListMusics(LIST_IDS.LOVE).then(() => {
        loveVersion.value++
      })
    }
    const handleMyListUpdate = (ids: string[]) => {
      if (ids.includes(LIST_IDS.LOVE)) refreshLoveList()
    }
    onMounted(() => {
      refreshLoveList()
      window.app_event.on('myListUpdate', handleMyListUpdate)
    })
    onBeforeUnmount(() => {
      window.app_event.off('myListUpdate', handleMyListUpdate)
    })

    const lovedIdSet = computed(() => {
      void loveVersion.value
      const loveTracks = allMusicList.get(LIST_IDS.LOVE) ?? []
      return new Set<string>(loveTracks.map((m: LX.Music.MusicInfo): string => m.id))
    })

    const isTrackLiked = (trackId: string): boolean => {
      return lovedIdSet.value.has(trackId) && !pendingUnlikeIds.has(trackId)
    }

    const handleToggleLike = async(track: LX.Music.MusicInfoOnline) => {
      if (isTrackLiked(track.id)) {
        const isCurrentPlaying = playMusicInfo.musicInfo?.id === track.id
        if (isCurrentPlaying) {
          markPendingUnlike(track.id)
        } else {
          await removeListMusics({ listId: LIST_IDS.LOVE, ids: [track.id] })
        }
        showToast('已取消喜欢')
      } else {
        if (pendingUnlikeIds.has(track.id)) {
          cancelPendingUnlike(track.id)
        } else {
          await addListMusics(LIST_IDS.LOVE, [track])
        }
        showToast('已添加到我喜欢的音乐')
      }
    }

    const labels = computed(() => {
      const marker = t('song_list')
      if (marker === '歌单') {
        return {
          albumOverline: '专辑',
          tracksHeading: '曲目',
          shufflePlay: '随机播放',
          collectAlbum: '收藏专辑',
          uncollectAlbum: '取消收藏专辑',
        }
      }
      if (marker === '歌單') {
        return {
          albumOverline: '專輯',
          tracksHeading: '曲目',
          shufflePlay: '隨機播放',
          collectAlbum: '收藏專輯',
          uncollectAlbum: '取消收藏專輯',
        }
      }
      return {
        albumOverline: 'Album',
        tracksHeading: 'Tracks',
        shufflePlay: 'Shuffle',
        collectAlbum: 'Collect album',
        uncollectAlbum: 'Remove album from library',
      }
    })

    const isShortTitle = computed(() => {
      const name = albumDetailInfo.info.name?.trim() ?? ''
      return name.length > 0 && name.length <= 10
    })

    const heartRef = ref<{ playBurst: (liking: boolean) => void } | null>(null)
    const isCollected = computed(() => Boolean(albumDetailInfo.id) && isAlbumSaved(albumDetailInfo.source, albumDetailInfo.id))
    const resolvedSongCount = computed(() => (
      normalizeSongCount(albumDetailInfo.info.songCount) ??
      normalizeSongCount(albumDetailInfo.total) ??
      normalizeSongCount(albumDetailInfo.list.length)
    ))

    const totalDurationText = computed(() => formatTotalDuration(albumDetailInfo.list))

    const handleCollect = () => {
      if (!albumDetailInfo.id) return
      const albumName = albumDetailInfo.info.name?.trim() ?? ''
      void toggleAlbumCollect({
        id: albumDetailInfo.id,
        source: albumDetailInfo.source,
        name: albumDetailInfo.info.name,
        artist: pickText(albumDetailInfo.info.author, albumDetailInfo.list[0]?.singer) ?? '',
        picUrl: pickText(albumDetailInfo.info.img, albumDetailInfo.list[0]?.meta?.picUrl),
        publishTime: pickText(albumDetailInfo.info.publishTime),
        songCount: resolvedSongCount.value,
      }).then((added) => {
        heartRef.value?.playBurst(added)
        showToast(added ? (albumName ? `已收藏「${albumName}」` : '已收藏专辑') : '已取消收藏')
      })
    }

    const albumArtistSet = computed(() => {
      return new Set(splitArtists(albumDetailInfo.info.author).map(s => s.toLowerCase()))
    })

    const getGuestArtists = (track: LX.Music.MusicInfoOnline): string => {
      const artists = splitArtists(track.singer)
      if (!artists.length) return ''
      const mainSet = albumArtistSet.value
      if (!mainSet.size) return artists.join('、')
      const extras = artists.filter(a => !mainSet.has(a.toLowerCase()))
      return extras.length ? extras.join('、') : ''
    }

    const getQualityTag = (track: LX.Music.MusicInfoOnline): string => {
      const q = track.meta?._qualitys
      if (!q) return ''
      if (q.flac24bit) return t('tag__lossless_24bit')
      if (Boolean(q.ape) || Boolean(q.flac) || Boolean(q.wav)) return t('tag__lossless')
      if (q['320k']) return t('tag__high_quality')
      return ''
    }

    const trackNumber = (index: number): number => {
      return (Math.max(1, albumDetailInfo.page) - 1) * albumDetailInfo.limit + index + 1
    }

    const isPlayingItem = (track: LX.Music.MusicInfoOnline): boolean => {
      const cur = playMusicInfo.musicInfo
      if (!cur) return false
      const curId = 'progress' in cur ? cur.metadata.musicInfo.id : cur.id
      return curId === track.id
    }

    const footerMetaText = computed(() => {
      const parts = [
        albumDetailInfo.info.publishTime ? `发行于 ${albumDetailInfo.info.publishTime}` : null,
        albumDetailInfo.info.company,
        albumDetailInfo.info.genre,
        albumDetailInfo.info.lan,
      ].filter((v): v is string => Boolean(v?.trim()))
      return parts.join(' · ')
    })

    const handleShufflePlay = () => {
      if (!albumDetailInfo.list.length) return
      const idx = Math.floor(Math.random() * albumDetailInfo.list.length)
      void playAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.list, idx)
    }

    const togglePage = (nextPage: number) => {
      void getListData(source.value, id.value, nextPage, refresh.value)
    }

    // Context menu & modals
    const isShowItemMenu = ref(false)
    const rightClickIndex = ref(-1)
    const menuLocation = ref({ x: 0, y: 0 })
    const menuTargetTrack = ref<LX.Music.MusicInfoOnline | null>(null)
    const isShowListAdd = ref(false)
    const selectedAddMusicInfo = ref<LX.Music.MusicInfoOnline | null>(null)
    const isShowDownload = ref(false)
    const selectedDownloadMusicInfo = ref<LX.Music.MusicInfoOnline | null>(null)
    const isShowMusicToggleModal = ref(false)
    const selectedToggleMusicInfo = ref<LX.Music.MusicInfoOnline | null>(null)

    const menuCanDownload = computed(() => {
      const track = menuTargetTrack.value
      return !!track && !!appSetting['download.enable'] && assertApiSupport(track.source)
    })
    const menuCanToggleSource = computed(() => Boolean(menuTargetTrack.value))

    const handleRowRightClick = (event: MouseEvent, track: LX.Music.MusicInfoOnline, index: number) => {
      rightClickIndex.value = index
      menuTargetTrack.value = track
      menuLocation.value = { x: event.clientX, y: event.clientY }
      isShowItemMenu.value = true
    }

    const handleMenuVisibleChange = (val: boolean) => {
      isShowItemMenu.value = val
      if (!val) rightClickIndex.value = -1
    }

    const handleMenuPlay = () => {
      if (rightClickIndex.value >= 0) handlePlayList(rightClickIndex.value)
    }

    const handleMenuAddToQueue = () => {
      const track = menuTargetTrack.value
      if (!track) return
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo: track, isTop: false }])
      showToast('已加入播放队列')
    }

    const handleMenuToggleLike = () => {
      if (menuTargetTrack.value) void handleToggleLike(menuTargetTrack.value)
    }

    const handleMenuAddToPlaylist = () => {
      if (!menuTargetTrack.value) return
      selectedAddMusicInfo.value = menuTargetTrack.value
      isShowListAdd.value = true
    }

    const handleMenuDownload = () => {
      if (!menuTargetTrack.value) return
      selectedDownloadMusicInfo.value = menuTargetTrack.value
      isShowDownload.value = true
    }

    const handleMenuToggleSource = () => {
      if (!menuTargetTrack.value) return
      selectedToggleMusicInfo.value = menuTargetTrack.value
      isShowMusicToggleModal.value = true
    }

    const handleConfirmToggleSource = (nextInfo: LX.Music.MusicInfoOnline) => {
      isShowMusicToggleModal.value = false
      if (!nextInfo) return
      const isPlaying = Boolean(playMusicInfo.musicInfo)
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo: nextInfo, isTop: true }])
      if (isPlaying) void playNext()
      showToast('已切换音源并播放')
    }

    const handleMenuCopyName = () => {
      const track = menuTargetTrack.value
      if (!track) return
      clipboardWriteText(formatMusicName(appSetting['download.fileName'], track.name, track.singer))
      showToast('已复制歌曲名')
    }

    const handleMenuOpenArtist = (artistName: string) => {
      const track = menuTargetTrack.value
      if (!track || !artistName) return
      void router.push({
        path: '/singer/detail',
        query: { source: track.source, name: artistName },
      })
    }

    const handleBack = () => {
      setVisibleAlbumDetail(false)
      if (window.history.state?.back != null) {
        router.back()
        return
      }
      if (window.lx.songListInfo.fromName && window.lx.songListInfo.fromName != route.name) {
        void router.replace({ name: window.lx.songListInfo.fromName })
      } else {
        void router.replace('/search')
      }
    }

    useKeyBack(handleBack)

    watch([source, id, albumName, singer, page, refresh], async([_source, _id, _albumName, _singer, _page, _refresh]) => {
      if (!_id && !_albumName) return router.replace({ path: '/search' })
      void getListData(_source || 'wy', _id, _page, _refresh, {
        albumName: _albumName,
        singer: _singer,
      })
    }, {
      immediate: true,
    })

    return {
      coverUrl,
      labels,
      isShortTitle,
      albumDetailInfo,
      listRef,
      togglePage,
      heartRef,
      isCollected,
      resolvedSongCount,
      totalDurationText,
      footerMetaText,
      handleCollect,
      playAlbumDetail,
      handleShufflePlay,
      handlePlayList,
      trackNumber,
      isPlayingItem,
      isTrackLiked,
      handleToggleLike,
      getGuestArtists,
      getQualityTag,
      isShowItemMenu,
      rightClickIndex,
      menuLocation,
      menuTargetTrack,
      menuCanDownload,
      menuCanToggleSource,
      handleRowRightClick,
      handleMenuVisibleChange,
      handleMenuPlay,
      handleMenuAddToQueue,
      handleMenuToggleLike,
      handleMenuAddToPlaylist,
      handleMenuDownload,
      handleMenuToggleSource,
      handleConfirmToggleSource,
      handleMenuCopyName,
      handleMenuOpenArtist,
      isShowListAdd,
      selectedAddMusicInfo,
      isShowDownload,
      selectedDownloadMusicInfo,
      isShowMusicToggleModal,
      selectedToggleMusicInfo,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  display: flex;
  flex-flow: row nowrap;
  gap: clamp(32px, 4.5vw, 60px);
  padding: 10px 40px 0;
  box-sizing: border-box;
  overflow: visible;
}

.leftCol {
  flex: none;
  width: clamp(280px, 30vw, 386px);
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-top: 6px;
  padding-bottom: 104px;
  box-sizing: border-box;
  overflow: visible;
}

.coverWrap {
  width: 100%;
  max-width: min(386px, calc(100vh - 360px));
  aspect-ratio: 1 / 1;
  border-radius: 20px;
  overflow: hidden;
  background-color: var(--ym-surface);
  box-shadow:
    0 18px 40px -12px rgba(0, 0, 0, 0.22),
    0 4px 12px -4px rgba(0, 0, 0, 0.08);
  flex: none;

  :global(html.theme-dark) & {
    box-shadow:
      0 24px 56px -10px rgba(0, 0, 0, 0.56),
      0 6px 18px -6px rgba(0, 0, 0, 0.32);
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.emptyCover {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);
}

.metaLine {
  margin-top: 6px;
  display: flex;
  align-items: center;
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-muted);

  > span + span::before {
    content: '·';
    padding: 0 6px;
  }
}

.albumTitle {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  font-size: clamp(28px, 3vw, 44px);
  font-weight: 900;
  line-height: 1.06;
  letter-spacing: -0.03em;
  color: var(--ym-ink);

  &.titleShort {
    font-size: clamp(34px, 3.8vw, 56px);
  }
}

.titleText {
  .mixin-ellipsis-2();
  word-break: normal;
  overflow-wrap: break-word;
  min-width: 0;
}

.artistRow {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 15px;
  font-weight: 700;
  color: var(--ym-ink);
  min-width: 0;
}

.artistDot {
  flex: none;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.ctaRow {
  margin-top: 10px;
  display: flex;
  align-items: center;
  gap: 10px;
}

.playPill {
  height: 42px;
  padding: 0 24px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 14px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  cursor: pointer;
  outline: none;
  transition: opacity @transition-fast;

  &:hover:not(:disabled) {
    opacity: 0.9;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.circleBtn {
  width: 42px;
  height: 42px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  outline: none;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover:not(:disabled) {
    background-color: var(--ym-glass-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, ease, var(--motion-ease-press-down);
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  &.collected {
    color: var(--ym-heart, #ff5c7a);
  }
}

.rightCol {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  padding-top: 8px;
}

.tracksHeader {
  flex: none;
  height: 30px;
  padding: 0 10px 10px;
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}

.tracksHeading {
  margin: 0;
  font-size: 20px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--ym-ink);
}

.tracksStats {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.statsDot {
  color: var(--ym-muted);
}

.headerDivider {
  flex: none;
  height: 1px;
  background-color: var(--ym-line);
  margin: 0 10px;
}

.trackScroll {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  padding: 10px 0 110px;
  box-sizing: border-box;
}

.trackList {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.trackRow {
  height: 46px;
  padding: 0 10px;
  border-radius: 12px;
  display: flex;
  align-items: center;
  gap: 10px;
  box-sizing: border-box;
  cursor: default;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background-color: var(--ym-glass-surface);

    .indexNum {
      opacity: 0;
    }

    .indexPlay {
      opacity: 1;
    }

    .likeBtn {
      opacity: 0.72;
    }
  }

  &.trackSelected {
    background-color: var(--ym-glass-raised);
  }

  &.trackPlaying {
    background-color: var(--ym-glass-surface);

    .trackName {
      color: var(--ym-accent, var(--color-primary));
    }
  }
}

.indexCell {
  position: relative;
  flex: none;
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  .mixin-tabular-nums();
}

.indexNum {
  font-size: 13px;
  font-weight: 600;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.indexPlay {
  position: absolute;
  color: var(--ym-ink);
  opacity: 0;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.playingBars {
  color: var(--ym-accent, var(--color-primary));
}

.titleCell {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.trackName {
  font-size: 14.5px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.guestArtists {
  flex: 0 1 auto;
  min-width: 0;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
  .mixin-ellipsis-1();

  // 逐个歌手渲染，只高亮光标所在的那个
  :global(.singer-link):hover {
    color: var(--ym-ink);
    text-decoration: underline;
  }
}

.rowRight {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
}

.qualityTag {
  padding: 1.5px 6px;
  border-radius: 5px;
  background-color: var(--ym-glass-surface);
  border: 1px solid var(--ym-line);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--ym-muted);
  line-height: 1.25;
}

.likeBtn {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  opacity: 0;
  transition:
    opacity var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out),
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    opacity: 1 !important;
    background-color: var(--ym-glass-raised);
    color: var(--ym-ink);
  }

  &.likeVisible {
    opacity: 1;
    color: var(--ym-heart, #ff5c7a);
  }
}

.durationCell {
  min-width: 40px;
  text-align: right;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.paginationWrap {
  display: flex;
  justify-content: center;
  padding: 18px 0 8px;
}

.albumFooter {
  margin-top: 20px;
  padding: 16px 12px 0;
  border-top: 1px solid var(--ym-line);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.footerMeta {
  margin: 0;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-faint);
  line-height: 1.5;
}

.footerDesc {
  margin: 0;
  font-size: 12.5px;
  color: var(--ym-muted);
  line-height: 1.6;
  white-space: pre-line;
}

.emptyState {
  height: 100%;
  min-height: 220px;
  display: flex;
  align-items: center;
  justify-content: center;

  p {
    margin: 0;
    font-size: 14px;
    color: var(--ym-faint);
  }
}

@media (max-width: 860px) {
  .container {
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 0;
  }

  .leftCol {
    width: 100%;
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    padding-bottom: 0;
  }

  .coverWrap {
    width: 120px;
    max-width: 120px;
  }

  .albumTitle,
  .albumTitle.titleShort {
    font-size: 24px;
  }
}
</style>
