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
          <Disc3 :size="48" :stroke-width="1.5" aria-hidden="true" />
        </div>
      </div>

      <div :class="$style.metaLine">
        <span>{{ labels.albumOverline }}</span>
        <span v-if="albumDetailInfo.info.publishTime">{{ albumDetailInfo.info.publishTime }}</span>
      </div>

      <h2 :class="$style.albumTitle" :title="albumDetailInfo.info.name">
        <span :class="$style.titleText">{{ albumDetailInfo.info.name || labels.albumOverline }}</span>
        <common-explicit-badge v-if="albumDetailInfo.info.explicit" />
      </h2>

      <div v-if="albumDetailInfo.info.author" :class="$style.artistRow">
        <span :class="$style.artistDot" aria-hidden="true">
          <Disc3 :size="13" :stroke-width="2" />
        </span>
        <common-singer-links :source="albumDetailInfo.source" :singer="albumDetailInfo.info.author" />
      </div>

      <div :class="$style.ctaRow">
        <button
          type="button"
          :class="$style.playPill"
          :disabled="!!albumDetailInfo.noItemLabel"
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

      <div v-if="extraMeta.length" :class="$style.extraMeta">
        <span v-for="(item, idx) in extraMeta" :key="idx">{{ item }}</span>
      </div>

      <p v-if="albumDetailInfo.info.desc" :class="$style.desc" :title="albumDetailInfo.info.desc">
        {{ albumDetailInfo.info.desc }}
      </p>
    </aside>

    <section :class="$style.rightCol">
      <div :class="$style.tracksHeader">
        <h3 :class="$style.tracksHeading">{{ labels.tracksHeading }}</h3>
        <div :class="$style.tracksStats">
          <span v-if="resolvedSongCount != null">
            {{ $t('album__song_count', { num: resolvedSongCount }) }}
          </span>
        </div>
      </div>

      <div :class="$style.list">
        <material-online-list
          ref="listRef"
          :page="albumDetailInfo.page"
          :limit="albumDetailInfo.limit"
          :total="albumDetailInfo.total"
          :list="albumDetailInfo.list"
          :explicit-ids="albumDetailInfo.explicitIds"
          :fallback-pic="coverUrl"
          :no-item="albumDetailInfo.noItemLabel"
          @play-list="handlePlayList"
          @toggle-page="togglePage"
        />
      </div>
    </section>
  </div>
</template>

<script lang="ts">
import { computed, ref, watch } from '@common/utils/vueTools'
import { Disc3, Play, Shuffle } from '@lucide/vue'
import { albumDetailInfo } from '@renderer/store/album/state'
import { setVisibleAlbumDetail } from '@renderer/store/album/action'
import { isAlbumSaved, normalizeSongCount } from '@renderer/store/library'
import { showToast } from '@renderer/utils/toast'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@root/lang'
import { useCoverTone } from '@renderer/utils/coverTone'
import { playAlbumDetail, toggleAlbumCollect } from './action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'

const source = ref<LX.OnlineSource>('kw')
const id = ref<string>('')
const page = ref<number>(1)
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)

const pickText = (...values: Array<string | null | undefined>): string | null => {
  for (const value of values) {
    if (value?.trim()) return value
  }
  return null
}

interface Query {
  source?: string
  id?: string
  page?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _id = to.query.id
  let _page: string | undefined = to.query.page
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  if (_source == null || _id == null) {
    if (albumDetailInfo.key) {
      _source = albumDetailInfo.source
      _id = albumDetailInfo.id
      _page = albumDetailInfo.page.toString()
      _picUrl = albumDetailInfo.info.img
    } else {
      setVisibleAlbumDetail(false)
      next({ path: '/search', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, id: _id, page: _page, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleAlbumDetail(true)
  source.value = _source as LX.OnlineSource
  id.value = _id
  page.value = _page ? parseInt(_page) : 1
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}

export default {
  components: {
    Disc3,
    Play,
    Shuffle,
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

    const heartRef = ref<{ playBurst: (liking: boolean) => void } | null>(null)
    const isCollected = computed(() => Boolean(albumDetailInfo.id) && isAlbumSaved(albumDetailInfo.source, albumDetailInfo.id))
    const resolvedSongCount = computed(() => (
      normalizeSongCount(albumDetailInfo.info.songCount) ??
      normalizeSongCount(albumDetailInfo.total) ??
      normalizeSongCount(albumDetailInfo.list.length)
    ))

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

    const extraMeta = computed(() => [
      albumDetailInfo.info.company,
      albumDetailInfo.info.genre,
      albumDetailInfo.info.lan,
    ].filter((v): v is string => Boolean(v)))

    const handleShufflePlay = () => {
      if (!albumDetailInfo.list.length) return
      const idx = Math.floor(Math.random() * albumDetailInfo.list.length)
      void playAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.list, idx)
    }

    const togglePage = (nextPage: number) => {
      void getListData(source.value, id.value, nextPage, refresh.value)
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

    watch([source, id, page, refresh], async([_source, _id, _page, _refresh]) => {
      if (!_source || !_id) return router.replace({ path: '/search' })
      void getListData(_source, _id, _page, _refresh)
    }, {
      immediate: true,
    })

    return {
      coverUrl,
      labels,
      extraMeta,
      albumDetailInfo,
      listRef,
      togglePage,
      heartRef,
      isCollected,
      resolvedSongCount,
      handleCollect,
      playAlbumDetail,
      handleShufflePlay,
      handlePlayList,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  display: flex;
  flex-flow: row nowrap;
  gap: 28px;
  padding: 6px 24px 0;
  box-sizing: border-box;
  overflow: hidden;
}

.leftCol {
  flex: none;
  width: clamp(238px, 23vw, 290px);
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 4px;
  overflow-y: auto;

  &::-webkit-scrollbar {
    width: 0;
  }
}

.coverWrap {
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 20px;
  overflow: hidden;
  background-color: var(--ym-surface);
  box-shadow: 0 20px 44px rgba(0, 0, 0, 0.42);
  flex: none;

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
  font-size: 12.5px;
  font-weight: 500;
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
  gap: 6px;
  min-width: 0;
  font-size: clamp(24px, 2.5vw, 34px);
  font-weight: 800;
  line-height: 1.08;
  letter-spacing: -0.03em;
  color: var(--ym-ink);
}

.titleText {
  .mixin-ellipsis-2();
  min-width: 0;
}

.artistRow {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--ym-ink);
  min-width: 0;
}

.artistDot {
  flex: none;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.ctaRow {
  margin-top: 6px;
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
  justify-content: center;
  gap: 7px;
  cursor: pointer;
  outline: none;
  transition: opacity @transition-fast;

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
  padding: 0;
  cursor: pointer;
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

.extraMeta {
  margin-top: 6px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px 10px;
  font-size: 11.5px;
  color: var(--ym-faint);
}

.desc {
  margin: 2px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--ym-muted);
  .mixin-ellipsis(4);
}

.rightCol {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.tracksHeader {
  flex: none;
  padding: 4px 18px 8px;
  display: flex;
  align-items: baseline;
  justify-content: space-between;
}

.tracksHeading {
  margin: 0;
  font-size: 19px;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--ym-ink);
}

.tracksStats {
  font-size: 12.5px;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.list {
  position: relative;
  width: 100%;
  min-height: 0;
  flex: auto;
  height: 100%;
}

@media (max-width: 820px) {
  .container {
    flex-direction: column;
    gap: 12px;
    padding: 4px 16px 0;
  }

  .leftCol {
    width: 100%;
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
  }

  .coverWrap {
    width: 104px;
    height: 104px;
  }

  .extraMeta,
  .desc {
    display: none;
  }
}
</style>
