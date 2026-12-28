<template>
  <div :class="$style.container">
    <!-- YesPlayMusic Sticky Header (height 76px, slides in when scrolled past hero avatar) -->
    <div
      :class="[$style.stickyHeader, { [$style.stickyVisible]: isStickyHeader }]"
      :aria-hidden="!isStickyHeader"
    >
      <div :class="$style.stickyLeft">
        <div :class="$style.stickyAvatar">
          <img v-if="avatarUrl" :src="avatarUrl" decoding="async" alt="">
          <Disc3 v-else :size="18" :stroke-width="1.8" aria-hidden="true" />
        </div>
        <span :class="$style.stickyName">{{ displayArtistName }}</span>
      </div>

      <div :class="$style.stickyActions">
        <button
          type="button"
          :class="$style.stickyPlayBtn"
          :disabled="!singerDetailInfo.songList.length"
          @click="handlePlayList(0)"
        >
          <Play :size="15" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
          <span>{{ $t('list__play') }}</span>
        </button>
        <button
          type="button"
          :class="[$style.stickyCircleBtn, { [$style.collected]: isCollected }]"
          :disabled="!displayArtistName"
          :aria-label="isCollected ? labels.uncollectArtist : labels.collectArtist"
          @click="handleCollect"
        >
          <common-like-heart :loved="isCollected" :size="16" />
        </button>
      </div>
    </div>

    <!-- Main Scrollable Artist Canvas (pure ground, ScrollEdgeFade start disabled when sticky is active) -->
    <div
      ref="overviewScrollRef"
      v-scroll-edge-fade="{ start: !isStickyHeader, end: true, size: 24 }"
      :class="$style.overviewScroll"
      class="scroll"
      @scroll.passive="handleOverviewScroll"
    >
      <!-- Hero Header: 148px avatar + 60px black artist title + 48px play/collect actions -->
      <header :class="$style.heroHeader">
        <div :class="$style.avatarWrap">
          <img v-if="avatarUrl" :src="avatarUrl" decoding="async" alt="">
          <div v-else :class="$style.emptyAvatar">
            <Disc3 :size="48" :stroke-width="1.5" aria-hidden="true" />
          </div>
        </div>

        <div :class="$style.heroMain">
          <span :class="$style.overline">{{ labels.artistOverline }}</span>
          <h1 :class="$style.artistName" :title="displayArtistName">
            {{ displayArtistName }}
          </h1>
        </div>

        <div :class="$style.heroActions">
          <button
            type="button"
            :class="$style.playPill"
            :disabled="!singerDetailInfo.songList.length"
            @click="handlePlayList(0)"
          >
            <Play :size="16" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
            <span>{{ $t('list__play') }}</span>
          </button>

          <button
            type="button"
            :class="[$style.circleBtn, { [$style.collected]: isCollected }]"
            :disabled="!displayArtistName"
            :aria-label="isCollected ? labels.uncollectArtist : labels.collectArtist"
            @click="handleCollect"
          >
            <common-like-heart ref="heartRef" :loved="isCollected" :size="19" />
          </button>
        </div>
      </header>

      <!-- Spotlight Row: Latest Release (400×276) + Hot Tracks (inline 5 -> all expand/collapse) -->
      <section v-if="latestAlbum || singerDetailInfo.songList.length || singerDetailInfo.songNoItemLabel" :class="$style.spotlightGrid">
        <div v-if="latestAlbum || singerDetailInfo.albumInfo.noItemLabel" :class="$style.spotlightCol">
          <div :class="$style.sectionHead">
            <h3>{{ labels.latestRelease }}</h3>
          </div>

          <div
            v-if="latestAlbum"
            :class="$style.latestCard"
            :style="latestCardStyle"
            @click="openAlbum(latestAlbum)"
          >
            <div :class="$style.latestTop">
              <div :class="$style.latestCover">
                <img v-if="latestAlbum.img" :src="latestAlbum.img" decoding="async" alt="">
                <div v-else :class="$style.latestCoverEmpty">
                  <Disc3 :size="36" :stroke-width="1.6" aria-hidden="true" />
                </div>
              </div>
              <div :class="$style.latestMeta">
                <span :class="$style.latestType">{{ labels.albumLabel }}</span>
                <span v-if="latestAlbum.time" :class="$style.latestMetaLine">{{ latestAlbum.time }}</span>
                <span v-if="latestAlbum.total" :class="$style.latestMetaLine">{{ $t('album__song_count', { num: latestAlbum.total }) }}</span>
              </div>
            </div>

            <div :class="$style.latestBottom">
              <div :class="$style.latestTitle" :title="latestAlbum.name">{{ latestAlbum.name }}</div>
              <button
                type="button"
                :class="$style.latestPlayBtn"
                :aria-label="$t('list__play')"
                @click.stop="playAlbumDetail(latestAlbum.id, latestAlbum.source)"
              >
                <Play :size="22" :stroke-width="2" fill="currentColor" aria-hidden="true" />
              </button>
            </div>
          </div>

          <div v-else :class="$style.emptySpotlight">
            {{ singerDetailInfo.albumInfo.noItemLabel || $t('no_item') }}
          </div>
        </div>

        <div :class="$style.topTracksCol">
          <div :class="$style.sectionHead">
            <h3>{{ labels.topTracks }}</h3>
            <button
              v-if="singerDetailInfo.songList.length > 5"
              type="button"
              :class="$style.allLink"
              @click="isHotExpanded = !isHotExpanded"
            >
              {{ isHotExpanded ? labels.collapse : labels.viewAll }}
            </button>
          </div>

          <div v-if="displayedHotTracks.length" :class="$style.topTrackList">
            <div
              v-for="(track, idx) in displayedHotTracks"
              :key="track.id"
              :class="[
                $style.topTrackRow,
                {
                  [$style.playing]: isPlayingTrack(track.id),
                  [$style.menuSelected]: isShowItemMenu && rightClickIndex === Number(idx),
                },
              ]"
              @dblclick="handlePlayOrToggle(track, Number(idx))"
              @contextmenu.prevent="handleRowRightClick($event, track, Number(idx))"
            >
              <span :class="[$style.trackNum, { [$style.trackNumDouble]: Number(idx) >= 9 }]">
                <common-playing-bars v-if="isPlayingTrack(track.id)" :size="16" />
                <template v-else>{{ Number(idx) + 1 }}</template>
              </span>

              <div :class="$style.trackCover">
                <img v-if="track.meta.picUrl" :src="track.meta.picUrl" loading="lazy" decoding="async" alt="">
                <Disc3 v-else :size="18" :stroke-width="1.8" aria-hidden="true" />
              </div>

              <div :class="$style.trackInfo">
                <div :class="$style.trackTitleRow">
                  <span :class="$style.trackName" :title="track.name">{{ track.name }}</span>
                  <common-explicit-badge v-if="singerDetailInfo.songExplicitIds.has(track.id)" />
                </div>
                <button
                  v-if="canOpenAlbum(track) && track.meta.albumName"
                  type="button"
                  :class="$style.trackSubLink"
                  :title="track.meta.albumName"
                  @click.stop="openTrackAlbum(track)"
                >
                  {{ track.meta.albumName }}
                </button>
                <span v-else :class="$style.trackSub" :title="track.meta.albumName || track.singer">
                  {{ track.meta.albumName || track.singer }}
                </span>
              </div>

              <div :class="$style.rowTrailing">
                <button
                  type="button"
                  :class="[$style.rowActionBtn, $style.rowHeartBtn, { [$style.liked]: isTrackLiked(track.id) }]"
                  :aria-label="isTrackLiked(track.id) ? labels.unlikeTrack : labels.likeTrack"
                  @click.stop="handleToggleTrackLike(track)"
                  @dblclick.stop
                >
                  <Heart
                    :size="16"
                    :stroke-width="2"
                    :fill="isTrackLiked(track.id) ? 'currentColor' : 'none'"
                    aria-hidden="true"
                  />
                </button>

                <button
                  type="button"
                  :class="[$style.rowActionBtn, $style.rowPlayBtn]"
                  :aria-label="isPlayingTrack(track.id) && isPlay ? $t('player__pause') : $t('list__play')"
                  @click.stop="handlePlayOrToggle(track, Number(idx))"
                  @dblclick.stop
                >
                  <Pause
                    v-if="isPlayingTrack(track.id) && isPlay"
                    :size="15"
                    :stroke-width="2.2"
                    fill="currentColor"
                    aria-hidden="true"
                  />
                  <Play
                    v-else
                    :size="15"
                    :stroke-width="2.2"
                    fill="currentColor"
                    aria-hidden="true"
                  />
                </button>

                <span :class="$style.trackDur">{{ track.interval || '--:--' }}</span>
              </div>
            </div>
          </div>

          <div v-else :class="$style.emptySpotlight">
            {{ singerDetailInfo.songNoItemLabel || $t('no_item') }}
          </div>
        </div>
      </section>

      <!-- Albums Section: YesPlayMusic 6-card horizontal shelf with < > viewport paging -->
      <section :class="$style.albumsSection">
        <div :class="$style.sectionHead">
          <div :class="$style.sectionTitleGroup">
            <h3>{{ $t('singer__albums') }}</h3>
            <span v-if="albumTotalCount" :class="$style.countSup">{{ albumTotalCount }}</span>
          </div>

          <div v-if="showAlbumPager" :class="$style.pagerGroup">
            <button
              type="button"
              :class="$style.pagerBtn"
              :disabled="albumAtStart"
              :aria-label="labels.prevPage"
              @click="pageAlbums(-1)"
            >
              <ChevronLeft :size="16" :stroke-width="2.2" aria-hidden="true" />
            </button>
            <button
              type="button"
              :class="$style.pagerBtn"
              :disabled="albumAtEnd && !hasMoreAlbums"
              :aria-label="labels.nextPage"
              @click="pageAlbums(1)"
            >
              <ChevronRight :size="16" :stroke-width="2.2" aria-hidden="true" />
            </button>
          </div>
        </div>

        <div
          v-if="singerDetailInfo.albumInfo.list.length"
          ref="albumTrackRef"
          v-scroll-edge-fade="{ axis: 'horizontal', size: 24 }"
          :class="$style.albumsTrack"
          @scroll.passive="handleAlbumTrackScroll"
        >
          <div
            v-for="album in singerDetailInfo.albumInfo.list"
            :key="album.id"
            :class="$style.albumTile"
            @click="openAlbum(album)"
          >
            <div :class="$style.albumTileCover">
              <img v-if="album.img" :src="album.img" :class="$style.albumTileImg" loading="lazy" decoding="async" alt="">
              <div v-else :class="$style.albumTileEmpty">
                <Disc3 :size="36" :stroke-width="1.5" aria-hidden="true" />
              </div>
              <button
                type="button"
                :class="$style.tilePlayBtn"
                :aria-label="$t('list__play')"
                @click.stop="playAlbumDetail(album.id, album.source)"
              >
                <Play :size="18" :stroke-width="2.1" fill="currentColor" aria-hidden="true" />
              </button>
            </div>
            <div :class="$style.albumTileName" :title="album.name">{{ album.name }}</div>
            <div v-if="formatAlbumYear(album.time)" :class="$style.albumTileYear">{{ formatAlbumYear(album.time) }}</div>
          </div>
        </div>
        <div v-else :class="$style.emptyAlbums">
          {{ singerDetailInfo.albumInfo.noItemLabel || $t('no_item') }}
        </div>
      </section>
    </div>

    <!-- Track Context Menu & Modals -->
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
      :can-open-album="menuCanOpenAlbum"
      @update:show="handleMenuVisibleChange"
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
      v-model:show="isShowListAdd"
      :music-info="selectedAddMusicInfo || undefined"
    />
    <common-download-modal
      v-model:show="isShowDownload"
      :music-info="selectedDownloadMusicInfo || undefined"
    />
    <MusicToggleModal
      v-model:show="isShowMusicToggleModal"
      :music-info="selectedToggleMusicInfo || undefined"
      @toggle="handleConfirmToggleSource"
    />
  </div>
</template>

<script lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { ChevronLeft, ChevronRight, Disc3, Heart, Pause, Play } from '@lucide/vue'
import { LIST_IDS } from '@common/constants'
import { clipboardWriteText } from '@common/utils/electron'
import { singerDetailInfo } from '@renderer/store/singer/state'
import { setVisibleSingerDetail } from '@renderer/store/singer/action'
import { addListMusics, getListMusics, removeListMusics } from '@renderer/store/list/action'
import { allMusicList } from '@renderer/store/list/state'
import { addTempPlayList } from '@renderer/store/player/action'
import { isPlay, playMusicInfo } from '@renderer/store/player/state'
import { playNext, togglePlay } from '@renderer/core/player'
import { appSetting } from '@renderer/store/setting'
import { assertApiSupport } from '@renderer/store/utils'
import { isArtistSaved } from '@renderer/store/library'
import { cancelPendingUnlike, markPendingUnlike, pendingUnlikeIds } from '@renderer/store/library/pendingUnlike'
import { formatMusicName } from '@renderer/utils'
import { showToast } from '@renderer/utils/toast'
import { canOpenAlbum } from '@renderer/utils/useAlbumLink'
import { isMotionEnabled } from '@renderer/utils/springMotion'
import type { ListInfoItem } from '@renderer/store/songList/state'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'
import { useCoverTone } from '@renderer/utils/coverTone'
import TrackContextMenu from '@renderer/components/common/TrackContextMenu.vue'
import MusicToggleModal from '@renderer/views/List/MusicList/components/MusicToggleModal.vue'
import { toggleSingerCollect } from './action'
import { playAlbumDetail } from '@renderer/views/album/Detail/action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'

const source = ref<LX.Source>('wy')
const name = ref<string>('')
const id = ref<string>('')
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)

interface Query {
  source?: string
  name?: string
  id?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const formatAlbumYear = (raw?: string | null): string => {
  if (!raw) return ''
  const trimmed = raw.trim()
  const match = /^(\d{4})/.exec(trimmed)
  return match ? match[1] : trimmed
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _name = to.query.name
  let _id = to.query.id
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  if ((_name == null && _id == null) || (_source == null && _name == null)) {
    if (singerDetailInfo.key) {
      _source = singerDetailInfo.source
      _name = singerDetailInfo.name
      _id = singerDetailInfo.id
      _picUrl = singerDetailInfo.info.avatar
    } else {
      setVisibleSingerDetail(false)
      next({ path: '/search', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, name: _name, id: _id, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleSingerDetail(true)
  source.value = (_source?.trim() ? _source : 'wy') as LX.Source
  name.value = _name ?? ''
  id.value = _id ?? ''
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}

export default {
  components: {
    ChevronLeft,
    ChevronRight,
    Disc3,
    Heart,
    MusicToggleModal,
    Pause,
    Play,
    TrackContextMenu,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  beforeRouteLeave() {
    setVisibleSingerDetail(false)
  },
  setup() {
    const router = useRouter()
    const route = useRoute()
    const t = useI18n()

    const overviewScrollRef = ref<HTMLElement | null>(null)
    const albumTrackRef = ref<HTMLElement | null>(null)
    const isStickyHeader = ref(false)
    const isHotExpanded = ref(false)
    const albumAtStart = ref(true)
    const albumAtEnd = ref(true)
    let albumScrollRaf: number | null = null
    let albumTrackObserver: ResizeObserver | null = null

    const handleOverviewScroll = (event: Event) => {
      const target = event.currentTarget as HTMLElement | null
      isStickyHeader.value = (target?.scrollTop ?? 0) > 200
    }

    const {
      singerDetailInfo,
      getListData,
      loadMoreAlbums,
      handlePlayList,
    } = useList()

    const displayArtistName = computed(() => {
      const infoName = singerDetailInfo.info.name?.trim()
      if (infoName) return infoName
      return name.value
    })
    const avatarUrl = computed(() => singerDetailInfo.info.avatar ?? picUrl.value)

    // Latest Release card tone only (page background stays clean ground like YesPlayMusic)
    const latestAlbum = computed(() => singerDetailInfo.albumInfo.list[0] ?? null)
    const latestAlbumImg = computed(() => latestAlbum.value?.img || '')
    const { tone: latestTone } = useCoverTone(latestAlbumImg)

    const latestCardStyle = computed(() => {
      const deep = latestTone.value.sourceUrl ? latestTone.value.deep : '#27272a'
      return {
        '--lr-card-bg': deep,
      }
    })

    const displayedHotTracks = computed(() => (
      isHotExpanded.value ? singerDetailInfo.songList : singerDetailInfo.songList.slice(0, 5)
    ))

    const albumTotalCount = computed(() => {
      const reported = singerDetailInfo.albumInfo.total
      const loaded = singerDetailInfo.albumInfo.list.length
      if (reported && reported >= loaded) return reported
      return loaded
    })

    const hasMoreAlbums = computed(() => (
      singerDetailInfo.albumInfo.total > singerDetailInfo.albumInfo.list.length
    ))

    const showAlbumPager = computed(() => (
      singerDetailInfo.albumInfo.list.length > 6 || hasMoreAlbums.value
    ))

    const labels = computed(() => {
      const marker = t('song_list')
      if (marker === '歌单') {
        return {
          artistOverline: '艺人',
          latestRelease: '最新发布',
          topTracks: '热门歌曲',
          albumLabel: '专辑',
          viewAll: '全部',
          collapse: '收起',
          prevPage: '上一页',
          nextPage: '下一页',
          likeTrack: '喜欢',
          unlikeTrack: '取消喜欢',
          collectArtist: '收藏艺人',
          uncollectArtist: '取消收藏艺人',
        }
      }
      if (marker === '歌單') {
        return {
          artistOverline: '藝人',
          latestRelease: '最新發行',
          topTracks: '熱門歌曲',
          albumLabel: '專輯',
          viewAll: '全部',
          collapse: '收合',
          prevPage: '上一頁',
          nextPage: '下一頁',
          likeTrack: '喜歡',
          unlikeTrack: '取消喜歡',
          collectArtist: '收藏藝人',
          uncollectArtist: '取消收藏藝人',
        }
      }
      return {
        artistOverline: 'Artist',
        latestRelease: 'Latest Release',
        topTracks: 'Top Songs',
        albumLabel: 'Album',
        viewAll: 'All',
        collapse: 'Less',
        prevPage: 'Previous page',
        nextPage: 'Next page',
        likeTrack: 'Like',
        unlikeTrack: 'Unlike',
        collectArtist: 'Collect artist',
        uncollectArtist: 'Remove artist from library',
      }
    })

    // ---- Artist Collect ----
    const heartRef = ref<{ playBurst: (liking: boolean) => void } | null>(null)
    const isCollected = computed(() => isArtistSaved(
      singerDetailInfo.source,
      singerDetailInfo.id || null,
      displayArtistName.value,
    ))

    const handleCollect = () => {
      const avatar = singerDetailInfo.info.avatar ?? ''
      const artistName = displayArtistName.value.trim()
      void toggleSingerCollect({
        id: singerDetailInfo.id,
        source: singerDetailInfo.source,
        name: displayArtistName.value,
        avatarUrl: avatar || null,
      }).then((added) => {
        heartRef.value?.playBurst(added)
        showToast(added ? (artistName ? `已收藏「${artistName}」` : '已收藏艺人') : '已取消收藏')
      })
    }

    // ---- Track Liked State (with pendingUnlike undo consistency) ----
    const loveIdSet = ref<Set<string>>(new Set())

    const syncLoveIds = async() => {
      const cached = allMusicList.get(LIST_IDS.LOVE)
      const list = cached ?? await getListMusics(LIST_IDS.LOVE)
      loveIdSet.value = new Set(list.map(item => item.id))
    }

    const isTrackLiked = (trackId: string): boolean => (
      loveIdSet.value.has(trackId) && !pendingUnlikeIds.has(trackId)
    )

    const handleToggleTrackLike = async(track: LX.Music.MusicInfoOnline) => {
      if (isTrackLiked(track.id)) {
        markPendingUnlike(track.id)
        showToast('已取消喜欢')
      } else if (pendingUnlikeIds.has(track.id)) {
        cancelPendingUnlike(track.id)
        showToast('已重新喜欢')
      } else {
        await addListMusics(LIST_IDS.LOVE, [track])
        const next = new Set(loveIdSet.value)
        next.add(track.id)
        loveIdSet.value = next
        showToast('已添加到我喜欢的音乐')
      }
    }

    const onMyListUpdate = (ids: string[]) => {
      if (ids.includes(LIST_IDS.LOVE)) void syncLoveIds()
    }

    // ---- Playback ----
    const isPlayingTrack = (trackId: string) => {
      const playing = playMusicInfo.musicInfo
      if (!playing) return false
      const playingId = 'progress' in playing ? playing.metadata.musicInfo.id : playing.id
      return playingId === trackId
    }

    const handlePlayOrToggle = (track: LX.Music.MusicInfoOnline, idx: number) => {
      if (isPlayingTrack(track.id)) {
        togglePlay()
        return
      }
      handlePlayList(idx)
    }

    // ---- Navigation ----
    const openAlbum = (album: ListInfoItem) => {
      void router.push({
        path: '/album/detail',
        query: {
          source: album.source,
          id: album.id,
          name: album.name,
          ...(album.author || displayArtistName.value ? { singer: album.author || displayArtistName.value } : {}),
          picUrl: album.img,
          fromName: route.name as string,
        },
      })
    }

    const openTrackAlbum = (track: LX.Music.MusicInfoOnline) => {
      if (!canOpenAlbum(track)) return
      const rawId = track.meta.albumId != null ? String(track.meta.albumId).trim() : ''
      const albumId = rawId && rawId !== '0' ? rawId : ''
      void router.push({
        path: '/album/detail',
        query: {
          source: track.source,
          ...(albumId ? { id: albumId } : {}),
          ...(track.meta.albumName ? { name: track.meta.albumName } : {}),
          ...(track.singer ? { singer: track.singer } : {}),
          picUrl: track.meta.picUrl,
          fromName: route.name as string,
        },
      })
    }

    // ---- Horizontal Album Shelf Pager (YesPlayMusic _DiscPager: 420ms easeOutCubic) ----
    const cancelAlbumScrollAnim = () => {
      if (albumScrollRaf != null) {
        window.cancelAnimationFrame(albumScrollRaf)
        albumScrollRaf = null
      }
    }

    const updateAlbumPagerState = () => {
      const el = albumTrackRef.value
      if (!el) {
        albumAtStart.value = true
        albumAtEnd.value = true
        return
      }
      const maxScroll = Math.max(0, el.scrollWidth - el.clientWidth)
      albumAtStart.value = el.scrollLeft <= 1
      albumAtEnd.value = maxScroll <= 1 || el.scrollLeft >= maxScroll - 2
    }

    const animateAlbumScrollTo = (el: HTMLElement, targetLeft: number) => {
      cancelAlbumScrollAnim()
      const maxScroll = Math.max(0, el.scrollWidth - el.clientWidth)
      const clamped = Math.max(0, Math.min(maxScroll, targetLeft))
      if (!isMotionEnabled() || Math.abs(clamped - el.scrollLeft) < 1) {
        el.scrollLeft = clamped
        updateAlbumPagerState()
        return
      }
      const startLeft = el.scrollLeft
      const delta = clamped - startLeft
      const duration = 420
      const startTime = performance.now()
      const step = (now: number) => {
        const tNorm = Math.min(1, (now - startTime) / duration)
        // easeOutCubic
        const eased = 1 - Math.pow(1 - tNorm, 3)
        el.scrollLeft = startLeft + delta * eased
        if (tNorm < 1) {
          albumScrollRaf = window.requestAnimationFrame(step)
        } else {
          albumScrollRaf = null
          updateAlbumPagerState()
        }
      }
      albumScrollRaf = window.requestAnimationFrame(step)
    }

    const handleAlbumTrackScroll = () => {
      updateAlbumPagerState()
      const el = albumTrackRef.value
      if (!el || !hasMoreAlbums.value) return
      const remaining = el.scrollWidth - el.clientWidth - el.scrollLeft
      if (remaining < 280) {
        void loadMoreAlbums().then((loaded) => {
          if (loaded) void nextTick(updateAlbumPagerState)
        })
      }
    }

    const pageAlbums = async(dir: -1 | 1) => {
      const el = albumTrackRef.value
      if (!el) return
      const stepDistance = el.clientWidth + 20
      const target = el.scrollLeft + dir * stepDistance
      if (dir > 0 && hasMoreAlbums.value && target + el.clientWidth >= el.scrollWidth - 200) {
        const loaded = await loadMoreAlbums()
        if (loaded) await nextTick()
      }
      animateAlbumScrollTo(el, target)
    }

    watch(albumTrackRef, (el) => {
      albumTrackObserver?.disconnect()
      albumTrackObserver = null
      if (!el) return
      updateAlbumPagerState()
      if (typeof ResizeObserver !== 'undefined') {
        albumTrackObserver = new ResizeObserver(updateAlbumPagerState)
        albumTrackObserver.observe(el)
      }
    })

    watch(() => singerDetailInfo.albumInfo.list.length, () => {
      void nextTick(updateAlbumPagerState)
    })

    // ---- Track Context Menu & Modals ----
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
    const menuCanOpenAlbum = computed(() => {
      const track = menuTargetTrack.value
      return !!track && canOpenAlbum(track)
    })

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
      if (menuTargetTrack.value) void handleToggleTrackLike(menuTargetTrack.value)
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

    const handleMenuOpenAlbum = () => {
      if (menuTargetTrack.value) openTrackAlbum(menuTargetTrack.value)
    }

    const handleMenuOpenArtist = (artistName: string) => {
      const track = menuTargetTrack.value
      const targetName = artistName.trim()
      if (!track || !targetName) return
      if (targetName === displayArtistName.value && track.source === singerDetailInfo.source) return
      void router.push({
        path: '/singer/detail',
        query: {
          source: track.source,
          name: targetName,
          fromName: route.name as string,
        },
      })
    }

    // ---- Back Navigation ----
    const handleBack = () => {
      setVisibleSingerDetail(false)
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

    // ---- Lifecycle & Artist Change ----
    watch([source, name, id, refresh], async([_source, _name, _id, _refresh]) => {
      if (!_source || (!_name && !_id)) return router.replace({ path: '/search' })
      isHotExpanded.value = false
      isStickyHeader.value = false
      isShowItemMenu.value = false
      cancelAlbumScrollAnim()
      if (overviewScrollRef.value) overviewScrollRef.value.scrollTop = 0
      if (albumTrackRef.value) albumTrackRef.value.scrollLeft = 0
      void getListData(_source, _name, _id, _refresh)
    }, {
      immediate: true,
    })

    onMounted(() => {
      void syncLoveIds()
      window.app_event.on('myListUpdate', onMyListUpdate)
    })

    onBeforeUnmount(() => {
      cancelAlbumScrollAnim()
      albumTrackObserver?.disconnect()
      albumTrackObserver = null
      window.app_event.off('myListUpdate', onMyListUpdate)
      // Commit any pending unlikes for this artist's tracks upon leaving the page
      const toCommit: string[] = []
      for (const track of singerDetailInfo.songList) {
        if (pendingUnlikeIds.has(track.id)) {
          cancelPendingUnlike(track.id)
          toCommit.push(track.id)
        }
      }
      if (toCommit.length) {
        void removeListMusics({ listId: LIST_IDS.LOVE, ids: toCommit })
      }
    })

    return {
      overviewScrollRef,
      albumTrackRef,
      displayArtistName,
      avatarUrl,
      isStickyHeader,
      isHotExpanded,
      handleOverviewScroll,
      singerDetailInfo,
      labels,
      latestAlbum,
      latestCardStyle,
      displayedHotTracks,
      albumTotalCount,
      hasMoreAlbums,
      showAlbumPager,
      albumAtStart,
      albumAtEnd,
      handleAlbumTrackScroll,
      pageAlbums,
      formatAlbumYear,
      canOpenAlbum,
      isPlay,
      isPlayingTrack,
      isTrackLiked,
      handlePlayOrToggle,
      handleToggleTrackLike,
      openAlbum,
      openTrackAlbum,
      playAlbumDetail,
      heartRef,
      isCollected,
      handleCollect,
      handlePlayList,
      isShowItemMenu,
      rightClickIndex,
      menuLocation,
      menuTargetTrack,
      menuCanDownload,
      menuCanToggleSource,
      menuCanOpenAlbum,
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
      handleMenuOpenAlbum,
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
  position: relative;
  display: flex;
  flex-flow: column nowrap;
  overflow: hidden;
  background-color: transparent;
}

// ---- YesPlayMusic Sticky Header (full-width bar with bottom divider) ----
.stickyHeader {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 76px;
  padding: 0 40px;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  background-color: var(--ym-ground);
  border-bottom: 1px solid var(--ym-line);
  z-index: 12;
  opacity: 0;
  transform: translate3d(0, -12px, 0);
  pointer-events: none;
  .mixin-motion-crisp();
  transition:
    opacity 180ms var(--motion-ease-out-cubic),
    transform 180ms var(--motion-ease-out-cubic);

  &.stickyVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0);
    pointer-events: auto;
  }
}

.stickyLeft {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.stickyAvatar {
  width: 40px;
  height: 40px;
  border-radius: 50%;
  overflow: hidden;
  flex: none;
  background-color: var(--ym-surface);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.stickyName {
  font-size: 20px;
  font-weight: 800;
  letter-spacing: -0.025em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.stickyActions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
}

.stickyPlayBtn {
  height: 40px;
  padding: 0 20px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 13.5px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  cursor: pointer;
  outline: none;
  transition: opacity var(--motion-dur-fast-xs) ease;

  &:hover:not(:disabled) {
    opacity: 0.9;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.stickyCircleBtn {
  width: 40px;
  height: 40px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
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

  &.collected {
    color: var(--ym-heart, #ff5c7a);
  }
}

// ---- Main Scrollable Canvas ----
.overviewScroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
  padding: 16px 40px 140px;
  box-sizing: border-box;
}

// ---- Hero Header (148px avatar + 60px wide title + 48px actions) ----
.heroHeader {
  display: flex;
  align-items: center;
  gap: 32px;
}

.avatarWrap {
  flex: none;
  width: 148px;
  height: 148px;
  border-radius: 50%;
  overflow: hidden;
  background-color: var(--ym-surface);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.emptyAvatar {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);
}

.heroMain {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.overline {
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-muted);
}

.artistName {
  margin: 0 0 0 -2px;
  font-size: clamp(38px, 4.4vw, 60px);
  font-weight: 900;
  line-height: 1.05;
  letter-spacing: -0.035em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.heroActions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
}

.playPill {
  height: 48px;
  padding: 0 26px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 14.5px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  outline: none;
  transition: opacity var(--motion-dur-fast-xs) ease;

  &:hover:not(:disabled) {
    opacity: 0.9;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.circleBtn {
  width: 48px;
  height: 48px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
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

// ---- Spotlight Row (Latest Release 400×276 + Hot Tracks) ----
.spotlightGrid {
  margin-top: 44px;
  display: grid;
  grid-template-columns: 400px minmax(0, 1fr);
  gap: 56px;
  align-items: start;
}

.spotlightCol,
.topTracksCol {
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.sectionHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 28px;
  margin-bottom: 16px;

  h3 {
    margin: 0;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--ym-ink);
  }
}

.sectionTitleGroup {
  display: flex;
  align-items: baseline;
  gap: 7px;
}

.countSup {
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.allLink {
  border: none;
  background: transparent;
  padding: 4px 6px;
  border-radius: @radius-xs;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;
  transition: color var(--motion-dur-fast-xs) ease;

  &:hover {
    color: var(--ym-ink);
  }
}

// ---- Latest Release Card (YesPlayMusic 400×276, pal.deep + white text/play) ----
.latestCard {
  width: 400px;
  height: 276px;
  padding: 22px;
  box-sizing: border-box;
  border-radius: 28px;
  background-color: var(--lr-card-bg);
  color: #ffffff;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  cursor: pointer;
  box-shadow: 0 12px 32px -12px rgba(0, 0, 0, 0.36);
  .mixin-motion-crisp();
  transition:
    background-color 360ms ease,
    box-shadow 200ms cubic-bezier(0.33, 1, 0.68, 1);

  &:hover {
    box-shadow: 0 22px 44px -10px rgba(0, 0, 0, 0.52);

    .latestCover img {
      transform: translate3d(0, 0, 0) scale3d(1.04, 1.04, 1);
    }
  }
}

.latestTop {
  display: flex;
  align-items: flex-start;
  gap: 22px;
}

.latestCover {
  flex: none;
  width: 140px;
  height: 140px;
  border-radius: 14px;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  background-color: rgba(0, 0, 0, 0.24);
  box-shadow: 0 10px 24px rgba(0, 0, 0, 0.28);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    backface-visibility: hidden;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
    transition: transform 400ms cubic-bezier(0.22, 1, 0.36, 1);
  }
}

.latestCoverEmpty {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: rgba(255, 255, 255, 0.5);
}

.latestMeta {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding-top: 4px;
  min-width: 0;
}

.latestType {
  font-size: 12px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.65);
  margin-bottom: 3px;
}

.latestMetaLine {
  font-size: 13px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.85);
  .mixin-tabular-nums();
}

.latestBottom {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
}

.latestTitle {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 26px;
  font-weight: 900;
  line-height: 1.08;
  letter-spacing: -0.025em;
  color: #ffffff;
  .mixin-ellipsis-2();
  word-break: normal;
  overflow-wrap: break-word;
}

.latestPlayBtn {
  flex: none;
  width: 56px;
  height: 56px;
  border: none;
  border-radius: 50%;
  background-color: #ffffff;
  color: #0b0b0d;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    opacity 160ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  svg {
    margin-left: 2px;
  }

  &:hover {
    transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, var(--motion-ease-press-down);
  }
}

// ---- Hot Songs List (YesPlayMusic _HotRow: 52px high, 26px bold rank, hover heart+play) ----
.topTrackList {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.topTrackRow {
  height: 52px;
  margin: 0 -12px;
  padding: 0 16px 0 22px;
  border-radius: 14px;
  display: flex;
  align-items: center;
  gap: 14px;
  cursor: default;
  user-select: none;
  transition: background-color 140ms ease;

  &:hover,
  &.menuSelected {
    background-color: var(--ym-surface);

    .trackNum {
      color: var(--ym-ink);
    }

    .rowHeartBtn,
    .rowPlayBtn {
      opacity: 1;
      pointer-events: auto;
    }
  }

  &.playing {
    background-color: var(--ym-surface);

    .trackNum,
    .trackName {
      color: var(--color-primary);
    }

    .rowPlayBtn {
      opacity: 1;
      pointer-events: auto;
    }
  }
}

.trackNum {
  width: 30px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 26px;
  font-weight: 900;
  line-height: 1;
  letter-spacing: -0.03em;
  color: var(--ym-faint);
  .mixin-tabular-nums();
  transition: color 140ms ease;

  &.trackNumDouble {
    font-size: 20px;
  }
}

.trackCover {
  width: 40px;
  height: 40px;
  border-radius: 6px;
  overflow: hidden;
  flex: none;
  background-color: var(--ym-surface);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.trackInfo {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 3px;
}

.trackTitleRow {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.trackName {
  font-size: 15px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.trackSub,
.trackSubLink {
  font-size: 12px;
  font-weight: 500;
  line-height: 1.25;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.trackSubLink {
  align-self: flex-start;
  max-width: 100%;
  padding: 0;
  border: none;
  background: transparent;
  text-align: left;
  cursor: pointer;
  transition: color 120ms ease;

  &:hover {
    color: var(--ym-ink);
    text-decoration: underline;
  }
}

.rowTrailing {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
}

.rowActionBtn {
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
  pointer-events: none;
  transition:
    opacity 140ms ease,
    color 140ms ease;

  &:hover {
    color: var(--ym-ink);
  }
}

.rowHeartBtn.liked {
  opacity: 1;
  pointer-events: auto;
  color: var(--ym-heart, #ff5c7a);

  &:hover {
    color: var(--ym-heart, #ff5c7a);
  }
}

.rowPlayBtn {
  color: var(--ym-ink);
}

.trackDur {
  min-width: 38px;
  text-align: right;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.emptySpotlight,
.emptyAlbums {
  padding: 32px 16px;
  border-radius: 18px;
  background-color: var(--ym-glass-surface);
  color: var(--ym-muted);
  font-size: 13px;
  text-align: center;
}

// ---- Albums Section (YesPlayMusic 6-card horizontal shelf + < > pager) ----
.albumsSection {
  margin-top: 40px;
}

.pagerGroup {
  display: flex;
  align-items: center;
  gap: 6px;
}

.pagerBtn {
  width: 32px;
  height: 32px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-surface);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color 140ms ease,
    opacity 140ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover:not(:disabled) {
    background-color: var(--ym-glass-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, ease, var(--motion-ease-press-down);
  }

  &:disabled {
    opacity: 0.3;
    cursor: default;
  }
}

.albumsTrack {
  display: flex;
  flex-flow: row nowrap;
  gap: 20px;
  overflow-x: auto;
  overflow-y: hidden;
  padding-bottom: 4px;

  &::-webkit-scrollbar {
    display: none;
  }
}

.albumTile {
  flex: 0 0 calc((100% - 100px) / 6);
  min-width: 0;
  cursor: pointer;

  &:hover {
    .albumTileImg {
      transform: translate3d(0, 0, 0) scale3d(1.05, 1.05, 1);
    }

    .tilePlayBtn {
      opacity: 1;
      transform: translate3d(0, 0, 0) scale3d(1, 1, 1);

      &:hover {
        transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1);
      }

      &:active:not([disabled]) {
        transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
        transition-timing-function: ease, var(--motion-ease-press-down);
      }
    }
  }
}

.albumTileCover {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 14px;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  background-color: var(--ym-surface);
}

.albumTileImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  .mixin-motion-crisp();
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition: transform 400ms cubic-bezier(0.22, 1, 0.36, 1);
}

.albumTileEmpty {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);
}

.tilePlayBtn {
  position: absolute;
  right: 12px;
  bottom: 12px;
  width: 44px;
  height: 44px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background-color: #ffffff;
  color: #0b0b0d;
  box-shadow: 0 8px 20px rgba(0, 0, 0, 0.32);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  will-change: transform;
  opacity: 0;
  transform: translate3d(0, 8px, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    opacity 160ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  svg {
    margin-left: 2px;
  }
}

.albumTileName {
  margin-top: 10px;
  font-size: 14px;
  font-weight: 700;
  line-height: 1.3;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.albumTileYear {
  margin-top: 4px;
  font-size: 12px;
  font-weight: 600;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

// ---- Reduced Motion ----
:global(:root.disableAnimation) .stickyHeader,
:global(:root.disableAnimation) .latestCard,
:global(:root.disableAnimation) .latestCover img,
:global(:root.disableAnimation) .latestPlayBtn,
:global(:root.disableAnimation) .circleBtn,
:global(:root.disableAnimation) .stickyCircleBtn,
:global(:root.disableAnimation) .pagerBtn,
:global(:root.disableAnimation) .albumTileImg,
:global(:root.disableAnimation) .tilePlayBtn {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .stickyHeader,
  .latestCard,
  .latestCover img,
  .latestPlayBtn,
  .circleBtn,
  .stickyCircleBtn,
  .pagerBtn,
  .albumTileImg,
  .tilePlayBtn {
    transition: none;
  }
}

// ---- Responsive ----
@media (max-width: 1120px) {
  .spotlightGrid {
    grid-template-columns: 340px minmax(0, 1fr);
    gap: 36px;
  }

  .latestCard {
    width: 340px;
  }

  .albumTile {
    flex: 0 0 calc((100% - 60px) / 4);
  }
}

@media (max-width: 860px) {
  .overviewScroll {
    padding: 16px 24px 140px;
  }

  .stickyHeader {
    padding: 0 24px;
  }

  .heroHeader {
    gap: 20px;
  }

  .avatarWrap {
    width: 104px;
    height: 104px;
  }

  .spotlightGrid {
    grid-template-columns: 1fr;
    gap: 32px;
  }

  .latestCard {
    width: 100%;
    max-width: 420px;
  }

  .albumTile {
    flex: 0 0 calc((100% - 40px) / 3);
  }
}
</style>
