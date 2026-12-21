<template>
  <div :class="$style.container">
    <div
      v-if="viewMode === 'overview'"
      :class="[$style.stickyHeader, { [$style.stickyVisible]: isStickyHeader }]"
      :aria-hidden="!isStickyHeader"
    >
      <div :class="$style.stickyLeft">
        <div :class="$style.stickyAvatar">
          <img v-if="avatarUrl" :src="avatarUrl" decoding="async" alt="">
          <Disc3 v-else :size="18" :stroke-width="1.8" aria-hidden="true" />
        </div>
        <span :class="$style.stickyName">{{ singerDetailInfo.info.name || name }}</span>
      </div>
      <div :class="$style.stickyActions">
        <button
          type="button"
          :class="$style.stickyPlayBtn"
          :disabled="!singerDetailInfo.songList.length"
          @click="handlePlayList(0)"
        >
          <Play :size="14" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
          <span>{{ $t('list__play') }}</span>
        </button>
      </div>
    </div>
    <div v-if="viewMode === 'overview'" :class="$style.overviewScroll" class="scroll" @scroll.passive="handleOverviewScroll">
      <div :class="$style.heroHeader">
        <div :class="$style.avatarWrap">
          <img v-if="avatarUrl" :src="avatarUrl" decoding="async" alt="">
          <div v-else :class="$style.emptyAvatar">
            <Disc3 :size="36" :stroke-width="1.6" aria-hidden="true" />
          </div>
        </div>

        <div :class="$style.heroMain">
          <span :class="$style.overline">{{ labels.artistOverline }}</span>
          <h1 :class="$style.artistName" :title="singerDetailInfo.info.name || name">
            {{ singerDetailInfo.info.name || name }}
          </h1>
          <div v-if="singerMeta.length" :class="$style.metaRow">
            <span v-for="(item, idx) in singerMeta" :key="idx">{{ item }}</span>
          </div>
          <p v-if="singerDetailInfo.info.desc" :class="$style.bio" :title="singerDetailInfo.info.desc">
            {{ singerDetailInfo.info.desc }}
          </p>
        </div>

        <div :class="$style.heroActions">
          <button
            type="button"
            :class="$style.playPill"
            :disabled="!singerDetailInfo.songList.length"
            @click="handlePlayList(0)"
          >
            <Play :size="15" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
            <span>{{ $t('list__play') }}</span>
          </button>

          <button
            type="button"
            :class="[$style.circleBtn, { [$style.collected]: isCollected }]"
            :disabled="!(singerDetailInfo.info.name || name)"
            :aria-label="isCollected ? labels.uncollectArtist : labels.collectArtist"
            :title="isCollected ? labels.uncollectArtist : labels.collectArtist"
            @click="handleCollect"
          >
          <common-like-heart ref="heartRef" :loved="isCollected" :size="17" />
        </button>
        </div>
      </div>

      <div :class="$style.spotlightGrid">
        <div :class="$style.spotlightCol">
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
              </div>
              <div :class="$style.latestMeta">
                <span :class="$style.latestType">{{ labels.albumLabel }}</span>
                <span v-if="latestAlbum.time">{{ latestAlbum.time }}</span>
                <span v-if="latestAlbum.total">{{ $t('album__song_count', { num: latestAlbum.total }) }}</span>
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
                <Play :size="17" :stroke-width="2" fill="currentColor" aria-hidden="true" />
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
              @click="viewMode = 'songs'"
            >
              {{ labels.viewAll }}
            </button>
          </div>

          <div v-if="topTracks.length" :class="$style.topTrackList">
            <div
              v-for="(track, idx) in topTracks"
              :key="track.id"
              :class="[$style.topTrackRow, { [$style.playing]: isPlayingTrack(track.id) }]"
              @click="handlePlayList(Number(idx))"
            >
              <span :class="$style.trackNum">
                <common-playing-bars v-if="isPlayingTrack(track.id)" :size="15" />
                <template v-else>{{ Number(idx) + 1 }}</template>
              </span>

              <div :class="$style.trackCover">
                <img v-if="track.meta.picUrl" :src="track.meta.picUrl" decoding="async" alt="">
                <Disc3 v-else :size="16" :stroke-width="1.8" aria-hidden="true" />
              </div>

              <div :class="$style.trackInfo">
                <span :class="$style.trackName" :title="track.name">{{ track.name }}</span>
                <span :class="$style.trackSub" :title="track.meta.albumName || track.singer">
                  {{ track.meta.albumName || track.singer }}
                </span>
              </div>

              <span :class="$style.trackDur">{{ track.interval || '--:--' }}</span>
            </div>
          </div>

          <div v-else :class="$style.emptySpotlight">
            {{ singerDetailInfo.songNoItemLabel || $t('no_item') }}
          </div>
        </div>
      </div>

      <div :class="$style.albumsSection">
        <div :class="$style.sectionHead">
          <h3>
            {{ $t('singer__albums') }}
            <span v-if="singerDetailInfo.albumInfo.total" :class="$style.countSup">{{ singerDetailInfo.albumInfo.total }}</span>
          </h3>
          <button
            v-if="singerDetailInfo.albumInfo.total > singerDetailInfo.albumInfo.list.length || singerDetailInfo.albumInfo.list.length > 6"
            type="button"
            :class="$style.allLink"
            @click="viewMode = 'albums'"
          >
            {{ labels.viewAll }}
          </button>
        </div>

        <div v-if="previewAlbums.length" :class="$style.albumsGrid">
          <div
            v-for="album in previewAlbums"
            :key="album.id"
            :class="$style.albumTile"
            @click="openAlbum(album)"
          >
            <div :class="$style.albumTileCover">
              <img v-if="album.img" :src="album.img" loading="lazy" decoding="async" alt="">
              <div :class="$style.tilePlayBtn" @click.stop="playAlbumDetail(album.id, album.source)">
                <Play :size="14" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
              </div>
            </div>
            <div :class="$style.albumTileName" :title="album.name">{{ album.name }}</div>
            <div v-if="album.time" :class="$style.albumTileYear">{{ album.time }}</div>
          </div>
        </div>
        <div v-else :class="$style.emptyAlbums">
          {{ singerDetailInfo.albumInfo.noItemLabel || $t('no_item') }}
        </div>
      </div>
    </div>

    <div v-else :class="$style.fullViewWrap">
      <div :class="$style.fullViewBar">
        <button type="button" :class="$style.backOverviewBtn" @click="viewMode = 'overview'">
          <ChevronLeft :size="16" :stroke-width="2" aria-hidden="true" />
          <span>{{ singerDetailInfo.info.name || name }}</span>
        </button>

        <div :class="$style.viewSwitch">
          <button
            type="button"
            :class="[$style.switchPill, { [$style.active]: viewMode === 'songs' }]"
            @click="viewMode = 'songs'"
          >
            {{ $t('singer__hot_songs') }}
          </button>
          <button
            type="button"
            :class="[$style.switchPill, { [$style.active]: viewMode === 'albums' }]"
            @click="viewMode = 'albums'"
          >
            {{ $t('singer__albums') }}
          </button>
        </div>
      </div>

      <div :class="$style.list">
        <material-online-list
          v-if="viewMode === 'songs'"
          ref="listRef"
          :page="1"
          :limit="singerDetailInfo.songList.length || 50"
          :total="singerDetailInfo.songList.length"
          :list="singerDetailInfo.songList"
          :explicit-ids="singerDetailInfo.songExplicitIds"
          :no-item="singerDetailInfo.songNoItemLabel"
          @play-list="handlePlayList"
        />
        <song-list
          v-else
          ref="albumListRef"
          :list-info="singerDetailInfo.albumInfo"
          detail-path="/album/detail"
          @toggle-page="getAlbumPage"
        />
      </div>
    </div>
  </div>
</template>

<script lang="ts">
import { computed, ref, watch } from '@common/utils/vueTools'
import { ChevronLeft, Disc3, Play } from '@lucide/vue'
import { singerDetailInfo } from '@renderer/store/singer/state'
import { setVisibleSingerDetail } from '@renderer/store/singer/action'
import { isArtistSaved } from '@renderer/store/library'
import { showToast } from '@renderer/utils/toast'
import { playMusicInfo } from '@renderer/store/player/state'
import type { ListInfoItem } from '@renderer/store/songList/state'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'
import { useCoverTone } from '@renderer/utils/coverTone'
import { toggleSingerCollect } from './action'
import { playAlbumDetail } from '@renderer/views/album/Detail/action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'
import SongList from '@renderer/views/songList/List/components/SongList.vue'

const source = ref<LX.OnlineSource>('kw')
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

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _name = to.query.name
  let _id = to.query.id
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  if (_source == null || (_name == null && _id == null)) {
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
  source.value = _source as LX.OnlineSource
  name.value = _name ?? ''
  id.value = _id ?? ''
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}

export default {
  components: {
    ChevronLeft,
    Disc3,
    Play,
    SongList,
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
    const viewMode = ref<'overview' | 'songs' | 'albums'>('overview')
    const isStickyHeader = ref(false)

    const handleOverviewScroll = (event: Event) => {
      const target = event.currentTarget as HTMLElement | null
      isStickyHeader.value = (target?.scrollTop ?? 0) > 180
    }

    watch(viewMode, () => {
      isStickyHeader.value = false
    })

    const {
      listRef,
      albumListRef,
      singerDetailInfo,
      getListData,
      getAlbumPage,
      handlePlayList,
    } = useList()

    const avatarUrl = computed(() => singerDetailInfo.info.avatar ?? (picUrl.value || ''))
    useCoverTone(avatarUrl, { syncAmbient: true })

    const latestAlbum = computed(() => singerDetailInfo.albumInfo.list[0] ?? null)
    const latestAlbumImg = computed(() => latestAlbum.value?.img || '')
    const { tone: latestTone } = useCoverTone(latestAlbumImg)

    const latestCardStyle = computed(() => ({
      '--lr-card-bg': latestTone.value.card,
      '--lr-card-ink': latestTone.value.onCard,
      '--lr-card-muted': latestTone.value.cardMuted,
      '--lr-btn-bg': latestTone.value.isLightCard ? '#0b0b0d' : '#ffffff',
      '--lr-btn-ink': latestTone.value.isLightCard ? '#ffffff' : latestTone.value.deep,
    }))

    const topTracks = computed(() => singerDetailInfo.songList.slice(0, 5))
    const previewAlbums = computed(() => singerDetailInfo.albumInfo.list.slice(0, 8))

    const singerMeta = computed(() => {
      const items: string[] = []
      if (singerDetailInfo.info.country) items.push(singerDetailInfo.info.country)
      if (singerDetailInfo.info.songCount) items.push(t('singer__song_count', { num: singerDetailInfo.info.songCount }))
      if (singerDetailInfo.info.albumCount) items.push(t('singer__album_count', { num: singerDetailInfo.info.albumCount }))
      return items
    })

    const labels = computed(() => {
      const marker = t('song_list')
      if (marker === '歌单') {
        return {
          artistOverline: '歌手',
          latestRelease: '最新发布',
          topTracks: '热门曲目',
          albumLabel: '专辑',
          viewAll: '全部 >',
          collectArtist: '收藏艺人',
          uncollectArtist: '取消收藏艺人',
        }
      }
      if (marker === '歌單') {
        return {
          artistOverline: '歌手',
          latestRelease: '最新發行',
          topTracks: '熱門曲目',
          albumLabel: '專輯',
          viewAll: '全部 >',
          collectArtist: '收藏藝人',
          uncollectArtist: '取消收藏藝人',
        }
      }
      return {
        artistOverline: 'Artist',
        latestRelease: 'Latest Release',
        topTracks: 'Top Tracks',
        albumLabel: 'Album',
        viewAll: 'All >',
        collectArtist: 'Collect artist',
        uncollectArtist: 'Remove artist from library',
      }
    })

    const collectName = computed(() => {
      const infoName = singerDetailInfo.info.name?.trim() ?? ''
      return infoName || name.value
    })

    const heartRef = ref<{ playBurst: (liking: boolean) => void } | null>(null)
    const isCollected = computed(() => isArtistSaved(
      singerDetailInfo.source,
      singerDetailInfo.id || null,
      collectName.value,
    ))

    const handleCollect = () => {
      const avatar = singerDetailInfo.info.avatar ?? ''
      const artistName = collectName.value?.trim() || ''
      void toggleSingerCollect({
        id: singerDetailInfo.id,
        source: singerDetailInfo.source,
        name: collectName.value,
        avatarUrl: avatar || null,
      }).then((added) => {
        heartRef.value?.playBurst(added)
        showToast(added ? (artistName ? `已收藏「${artistName}」` : '已收藏艺人') : '已取消收藏')
      })
    }

    const isPlayingTrack = (trackId: string) => {
      const playing = playMusicInfo.musicInfo
      if (!playing) return false
      const playingId = 'progress' in playing ? playing.metadata.musicInfo.id : playing.id
      return playingId === trackId
    }

    const openAlbum = (album: ListInfoItem) => {
      void router.push({
        path: '/album/detail',
        query: {
          source: album.source,
          id: album.id,
          name: album.name,
          picUrl: album.img,
          fromName: route.name as string,
        },
      })
    }

    const handleBack = () => {
      if (viewMode.value !== 'overview') {
        viewMode.value = 'overview'
        return
      }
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

    watch([source, name, id, refresh], async([_source, _name, _id, _refresh]) => {
      if (!_source || (!_name && !_id)) return router.replace({ path: '/search' })
      viewMode.value = 'overview'
      isStickyHeader.value = false
      void getListData(_source, _name, _id, _refresh)
    }, {
      immediate: true,
    })

    return {
      source,
      name,
      id,
      avatarUrl,
      viewMode,
      isStickyHeader,
      handleOverviewScroll,
      singerDetailInfo,
      singerMeta,
      labels,
      latestAlbum,
      latestCardStyle,
      topTracks,
      previewAlbums,
      isPlayingTrack,
      openAlbum,
      playAlbumDetail,
      listRef,
      albumListRef,
      getAlbumPage,
      heartRef,
      isCollected,
      handleCollect,
      handlePlayList,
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
}

.stickyHeader {
  position: absolute;
  top: 8px;
  left: 28px;
  right: 34px;
  height: 52px;
  padding: 0 12px 0 10px;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  border-radius: @radius-md;
  background-color: var(--ym-floating);
  border: 1px solid var(--ym-line);
  box-shadow: var(--ui-shadow-playbar);
  z-index: 12;
  opacity: 0;
  transform: translate3d(0, -8px, 0);
  pointer-events: none;
  .mixin-motion-crisp();
  transition:
    opacity 180ms var(--motion-ease-out-cubic),
    transform 240ms var(--motion-ease-out-quart);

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
  width: 32px;
  height: 32px;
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
  font-size: 15px;
  font-weight: 800;
  letter-spacing: -0.02em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.stickyActions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
}

.stickyPlayBtn {
  height: 32px;
  padding: 0 14px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 12.5px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  outline: none;
  .mixin-motion-crisp();
  transition: opacity var(--motion-dur-fast-xs) ease, transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-press-active(0.95);

  &:hover:not(:disabled) {
    opacity: 0.92;
  }
}

.overviewScroll {
  flex: 1;
  min-height: 0;
  scrollbar-gutter: stable;
  padding: 6px 28px 24px;
  box-sizing: border-box;
}

.heroHeader {
  display: flex;
  align-items: center;
  gap: 20px;
}

.avatarWrap {
  flex: none;
  width: 88px;
  height: 88px;
  border-radius: 50%;
  overflow: hidden;
  background-color: var(--ym-surface);
  box-shadow: 0 12px 28px rgba(0, 0, 0, 0.32);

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
  font-size: 12px;
  font-weight: 600;
  color: var(--ym-muted);
}

.artistName {
  margin: 0;
  font-size: clamp(26px, 3vw, 40px);
  font-weight: 800;
  line-height: 1.06;
  letter-spacing: -0.03em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.metaRow {
  display: flex;
  flex-wrap: wrap;
  gap: 0;
  font-size: 12px;
  color: var(--ym-muted);

  > span + span::before {
    content: '·';
    padding: 0 6px;
  }
}

.bio {
  margin: 2px 0 0;
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.heroActions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
}

.playPill {
  height: 40px;
  padding: 0 22px;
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
  .mixin-motion-crisp();
  transition: opacity var(--motion-dur-fast-xs) ease, transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-press-active(0.95);

  &:hover:not(:disabled) {
    opacity: 0.92;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.circleBtn {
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
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.92);

  &:hover:not(:disabled) {
    background-color: var(--ym-glass-hover);
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  &.collected {
    color: var(--ym-heart, #ff5c7a);
  }
}

.spotlightGrid {
  margin-top: 24px;
  display: grid;
  grid-template-columns: clamp(312px, 37%, 392px) minmax(0, 1fr);
  gap: 28px;
  align-items: stretch;
}

.spotlightCol,
.topTracksCol {
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.sectionHead {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 12px;

  h3 {
    margin: 0;
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--ym-ink);
  }
}

.countSup {
  margin-left: 6px;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.allLink {
  border: none;
  background: transparent;
  padding: 4px 6px;
  border-radius: @radius-xs;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ym-muted);
  cursor: pointer;

  &:hover {
    color: var(--ym-ink);
  }
}

.latestCard {
  flex: 1 1 auto;
  min-height: 220px;
  border-radius: 18px;
  padding: 18px 20px;
  background-color: var(--lr-card-bg);
  color: var(--lr-card-ink);
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 18px;
  cursor: pointer;
  box-shadow: 0 14px 32px -6px rgba(0, 0, 0, 0.28);
  .mixin-motion-crisp();
  transition:
    background-color 400ms ease,
    transform 200ms var(--motion-ease-out-cubic);

  &:hover {
    transform: translate3d(0, -4px, 0);
  }
}

.latestTop {
  display: flex;
  align-items: flex-start;
  gap: 16px;
}

.latestCover {
  flex: none;
  width: 122px;
  height: 122px;
  border-radius: 10px;
  overflow: hidden;
  background-color: rgba(0, 0, 0, 0.2);
  box-shadow: 0 8px 20px rgba(0, 0, 0, 0.24);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.latestMeta {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding-top: 2px;
  font-size: 13px;
  line-height: 1.45;
  color: var(--lr-card-muted);
}

.latestType {
  font-weight: 500;
  color: var(--lr-card-muted);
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
  font-size: 21px;
  font-weight: 800;
  line-height: 1.16;
  letter-spacing: -0.02em;
  color: var(--lr-card-ink);
  .mixin-ellipsis-2();
}

.latestPlayBtn {
  flex: none;
  width: 44px;
  height: 44px;
  border: none;
  border-radius: 50%;
  background-color: var(--lr-btn-bg);
  color: var(--lr-btn-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: opacity 160ms ease;

  svg {
    margin-left: 2px;
  }

  &:hover {
    opacity: 0.92;
  }
}

.topTrackList {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.topTrackRow {
  height: 46px;
  padding: 0 10px;
  border-radius: 12px;
  display: flex;
  align-items: center;
  gap: 12px;
  cursor: pointer;
  transition: background-color 140ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);
  }

  &.playing {
    background-color: var(--ym-glass-surface);
    color: var(--color-primary);

    .trackNum,
    .trackName {
      color: var(--color-primary);
    }
  }
}

.trackNum {
  width: 22px;
  text-align: center;
  font-size: 13px;
  font-weight: 700;
  color: var(--ym-faint);
  .mixin-tabular-nums();
  flex: none;
  display: inline-flex;
  justify-content: center;
}

.trackCover {
  width: 34px;
  height: 34px;
  border-radius: 8px;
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
  gap: 1px;
}

.trackName {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.trackSub {
  font-size: 11.5px;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.trackDur {
  flex: none;
  font-size: 12px;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.emptySpotlight,
.emptyAlbums {
  padding: 28px 16px;
  border-radius: 18px;
  background-color: var(--ym-glass-surface);
  color: var(--ym-muted);
  font-size: 13px;
  text-align: center;
}

.albumsSection {
  margin-top: 26px;
}

.albumsGrid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(146px, 1fr));
  gap: 14px;
}

.albumTile {
  padding: 6px;
  border-radius: 16px;
  cursor: pointer;
  transition: background-color 160ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);

    .tilePlayBtn {
      opacity: 1;
    }
  }
}

.albumTileCover {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 14px;
  overflow: hidden;
  background-color: var(--ym-surface);
  box-shadow: 0 8px 18px rgba(0, 0, 0, 0.2);

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
}

.tilePlayBtn {
  position: absolute;
  right: 8px;
  bottom: 8px;
  width: 32px;
  height: 32px;
  border-radius: 50%;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity 160ms ease;

  svg {
    margin-left: 1px;
  }
}

.albumTileName {
  margin-top: 8px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.albumTileYear {
  margin-top: 2px;
  font-size: 11.5px;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.fullViewWrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.fullViewBar {
  flex: none;
  padding: 4px 24px 10px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.backOverviewBtn {
  border: none;
  background-color: var(--ym-glass-surface);
  color: var(--ym-ink);
  height: 32px;
  padding: 0 12px 0 8px;
  border-radius: @radius-pill;
  font-size: 13px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;

  &:hover {
    background-color: var(--ym-glass-raised);
  }
}

.viewSwitch {
  display: flex;
  gap: 8px;
}

.switchPill {
  border: none;
  background-color: transparent;
  color: var(--ym-muted);
  height: 32px;
  padding: 0 14px;
  border-radius: @radius-pill;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;

  &:hover {
    color: var(--ym-ink);
  }

  &.active {
    background-color: var(--ym-glass-raised);
    color: var(--ym-ink);
  }
}

.list {
  position: relative;
  width: 100%;
  min-height: 0;
  flex: auto;
  height: 100%;
}

@media (max-width: 820px) {
  .spotlightGrid {
    grid-template-columns: 1fr;
  }

  .latestCard {
    max-width: 440px;
  }
}
</style>
