<template>
  <footer :class="$style.playerDock">
    <div :class="$style.bottomFade" aria-hidden="true" />

    <base-tooltip-group placement="top" :offset="10" selector="button[aria-label], [data-tooltip-target]">
      <div :class="$style.segRow">
        <!-- Seg 1: Now Playing Track Card -->
        <div
          :class="[$style.seg, $style.nowSeg]"
          @contextmenu.prevent="handleToMusicLocation"
        >
          <div
            :class="$style.nowMain"
            data-tooltip-target
            :aria-label="$t('player__pic_tip')"
            @click="showPlayerDetail"
          >
            <div :class="$style.picContent">
              <transition
                :enter-active-class="$style.picFadeEnterActive"
                :enter-from-class="$style.picFadeHidden"
                :leave-active-class="$style.picFadeLeaveActive"
                :leave-to-class="$style.picFadeHidden"
              >
                <img v-if="musicInfo.pic" :key="musicInfo.pic" :src="musicInfo.pic" :class="$style.picImg" decoding="async" @error="imgError">
                <div v-else key="empty-pic" :class="$style.emptyPic">
                  <Disc3 :size="20" :stroke-width="1.8" aria-hidden="true" />
                </div>
              </transition>
              <div v-if="playMusicInfo.musicInfo" :class="$style.picOverlay" aria-hidden="true">
                <ChevronUp :size="20" :stroke-width="2.2" :class="$style.picOverlayChevron" />
              </div>
            </div>

            <div :class="$style.infoContent">
              <div :class="$style.title">
                {{ musicInfo.name || $t('no_item') }}
              </div>
              <div :class="$style.artist">{{ subtitleText || '\u00A0' }}</div>
            </div>
          </div>

          <div v-if="musicInfo.id" :class="$style.nowActions">
            <button
              type="button"
              :class="$style.addListBtn"
              :aria-label="$t('player__add_music_to')"
              @click.stop="addMusicTo"
            >
              <ListPlus :size="15" :stroke-width="2" aria-hidden="true" />
            </button>
            <button
              type="button"
              :class="[$style.heartBtn, { [$style.loved]: isLoved }]"
              :aria-label="$t('list__collect')"
              @click.stop="toggleLove"
            >
              <common-like-heart ref="heartRef" :loved="isLoved" :size="17" />
            </button>
          </div>
        </div>

        <!-- Seg 2: Block Scrubber Pill -->
        <div
          v-if="progressStyle !== 'mini'"
          ref="scrubberRef"
          :class="[$style.seg, $style.scrubberSeg, { [$style.scrubDragging]: dragging }]"
          role="slider"
          :aria-valuemin="0"
          :aria-valuemax="100"
          :aria-valuenow="Math.round(displayProgress * 100)"
        >
          <div
            v-if="!isShowPlayerDetail"
            :class="[$style.scrubberFill, { [$style.barTransition]: isActiveTransition && !dragging }]"
            :style="{ transform: `scaleX(${displayProgress})` }"
            @transitionend="handleTransitionEnd"
          />
          <div :class="$style.scrubberTimes">
            <span :class="$style.timeText">
              <common-odometer-number :value="nowPlayTimeStr" :instant="dragging" />
            </span>
            <span :class="$style.timeText">
              <common-odometer-number :value="maxPlayTimeStr" />
            </span>
          </div>
        </div>

        <!-- Seg 3: Play Mode (Shuffle) -->
        <common-toggle-play-mode-btn kind="shuffle" :pill="true" />

        <!-- Seg 4: Transport Capsule -->
        <div :class="[$style.seg, $style.transportSeg]">
          <button
            type="button"
            :class="$style.transportBtn"
            :aria-label="$t('player__prev')"
            @click="playPrev()"
            @pointerdown="onPressDown('prev')"
            @pointerup="onPressEnd"
            @pointercancel="onPressEnd"
            @pointerleave="onPressEnd"
          >
            <span
              :class="[$style.transportIcon, $style.pressWrap, { [$style.pressed]: pressedBtn === 'prev' }]"
              aria-hidden="true"
            >
              <SkipBack :size="20" :stroke-width="2" fill="currentColor" />
            </span>
          </button>
          <button
            type="button"
            :class="$style.primaryPlayBtn"
            :aria-label="isPlay ? $t('player__pause') : $t('player__play')"
            @click="togglePlay"
            @pointerdown="onPressDown('play')"
            @pointerup="onPressEnd"
            @pointercancel="onPressEnd"
            @pointerleave="onPressEnd"
          >
            <span
              :class="[$style.pressWrap, { [$style.pressed]: pressedBtn === 'play' }]"
              aria-hidden="true"
            >
              <span :class="$style.playIconStage">
                <transition
                  :enter-active-class="$style.playIconEnterActive"
                  :enter-from-class="$style.playIconHidden"
                  :leave-active-class="$style.playIconLeaveActive"
                  :leave-to-class="$style.playIconHidden"
                >
                  <span v-if="isPlay" key="pause" :class="$style.playIconSlot">
                    <Pause :size="22" :stroke-width="2.2" fill="currentColor" :class="$style.playIconSvg" />
                  </span>
                  <span v-else key="play" :class="[$style.playIconSlot, $style.playIconOptical]">
                    <Play :size="22" :stroke-width="2.2" fill="currentColor" :class="$style.playIconSvg" />
                  </span>
                </transition>
              </span>
            </span>
          </button>
          <button
            type="button"
            :class="$style.transportBtn"
            :aria-label="$t('player__next')"
            @click="playNext()"
            @pointerdown="onPressDown('next')"
            @pointerup="onPressEnd"
            @pointercancel="onPressEnd"
            @pointerleave="onPressEnd"
          >
            <span
              :class="[$style.transportIcon, $style.pressWrap, { [$style.pressed]: pressedBtn === 'next' }]"
              aria-hidden="true"
            >
              <SkipForward :size="20" :stroke-width="2" fill="currentColor" />
            </span>
          </button>
        </div>

        <!-- Seg 4b: Play Mode (Repeat) -->
        <common-toggle-play-mode-btn kind="repeat" :pill="true" />

        <!-- Seg 5 & 6: Desktop Lyric + Volume -->
        <control-btns />

        <!-- Seg 7: Queue -->
        <button
          type="button"
          :class="[$style.seg, $style.queueBtn, { [$style.active]: isShowPlayList }]"
          class="playlist-btn-toggle"
          :aria-label="$t('player__play_list')"
          @click.stop="togglePlayList($event)"
          @keydown.enter.prevent.stop
          @pointerdown="onPressDown('queue')"
          @pointerup="onPressEnd"
          @pointercancel="onPressEnd"
          @pointerleave="onPressEnd"
        >
          <span
            :class="[$style.pressWrap, { [$style.pressed]: pressedBtn === 'queue' }]"
            aria-hidden="true"
          >
            <ListMusic :size="20" :stroke-width="1.95" />
          </span>
          <span :class="[$style.dot, { [$style.dotVisible]: isShowPlayList }]" aria-hidden="true" />
        </button>
      </div>
    </base-tooltip-group>

    <common-list-add-modal v-model:show="isShowAddMusicTo" :music-info="playMusicInfo.musicInfo" />
  </footer>
</template>

<script>
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { useRouter } from '@common/utils/vueRouter'
import {
  ChevronUp,
  Disc3,
  ListMusic,
  ListPlus,
  Pause,
  Play,
  SkipBack,
  SkipForward,
} from '@lucide/vue'
import ControlBtns from './ControlBtns.vue'
import usePlayProgress from '@renderer/utils/compositions/usePlayProgress'
import { bindDrag } from '@renderer/utils/springMotion'
import {
  statusText,
  musicInfo,
  isShowPlayerDetail,
  isShowPlayList,
  isPlay,
  playInfo,
  playMusicInfo,
} from '@renderer/store/player/state'
import {
  setMusicInfo,
  setShowPlayerDetail,
  setShowPlayList,
} from '@renderer/store/player/action'
import { playProgress } from '@renderer/store/player/playProgress'
import { appSetting } from '@renderer/store/setting'
import { loveList, tempListMeta } from '@renderer/store/list/state'
import { checkListExistMusic } from '@renderer/store/list/action'
import { collectMusic, playNext, playPrev, togglePlay, uncollectMusic } from '@renderer/core/player'
import { LIST_IDS } from '@common/constants'
import { formatMusicName } from '@renderer/utils'
import { canOpenAlbum } from '@renderer/utils/useAlbumLink'

const ONLINE_SOURCES = new Set(['kw', 'kg', 'tx', 'wy', 'mg', 'qs'])

export default {
  name: 'CorePlayBar',
  components: {
    ChevronUp,
    ControlBtns,
    Disc3,
    ListMusic,
    ListPlus,
    Pause,
    Play,
    SkipBack,
    SkipForward,
  },
  setup() {
    const router = useRouter()
    const isShowAddMusicTo = ref(false)
    const isLoved = ref(false)
    const heartRef = ref(null)
    const pressedBtn = ref(null)

    const onPressDown = (key) => {
      pressedBtn.value = key
    }
    const onPressEnd = () => {
      pressedBtn.value = null
    }

    const scrubberRef = ref(null)
    const dragging = ref(false)
    const dragProgress = ref(0)
    let disposeScrubDrag = null

    const {
      nowPlayTimeStr,
      maxPlayTimeStr,
      progress,
      isActiveTransition,
      handleTransitionEnd,
    } = usePlayProgress()

    const progressStyle = computed(() => appSetting['common.playBarProgressStyle'])
    const displayProgress = computed(() => {
      const val = dragging.value ? dragProgress.value : (progress.value || 0)
      return Math.min(1, Math.max(0, val))
    })

    const computeRatio = (clientX) => {
      const el = scrubberRef.value
      if (!el) return 0
      const rect = el.getBoundingClientRect()
      if (rect.width <= 0) return 0
      return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
    }

    const setupScrubberDrag = () => {
      disposeScrubDrag?.()
      disposeScrubDrag = null
      if (!scrubberRef.value) return
      disposeScrubDrag = bindDrag(scrubberRef.value, {
        axis: 'x',
        focusOnStart: false,
        enabled: () => playProgress.maxPlayTime > 0,
        start(event) {
          dragging.value = true
          dragProgress.value = computeRatio(event.clientX)
        },
        move(event) {
          dragProgress.value = computeRatio(event.clientX)
        },
        end(_, info) {
          if (!dragging.value) return
          dragging.value = false
          if (info.released && playProgress.maxPlayTime > 0) {
            window.app_event.setProgress(dragProgress.value * playProgress.maxPlayTime)
          }
        },
      })
    }

    onMounted(() => {
      setupScrubberDrag()
    })

    watch(scrubberRef, () => {
      setupScrubberDrag()
    })

    const syncLoveStatus = async() => {
      const info = playMusicInfo.musicInfo
      if (!info) {
        isLoved.value = false
        return
      }
      const id = 'progress' in info ? info.metadata.musicInfo.id : info.id
      isLoved.value = await checkListExistMusic(loveList.id, id)
    }

    const handleListUpdate = (listIds) => {
      if (Array.isArray(listIds) && listIds.includes(loveList.id)) {
        void syncLoveStatus()
      }
    }

    watch(() => playMusicInfo.musicInfo, () => {
      void syncLoveStatus()
    }, { immediate: true })

    window.app_event.on('myListUpdate', handleListUpdate)

    onBeforeUnmount(() => {
      disposeScrubDrag?.()
      disposeScrubDrag = null
      window.app_event.off('myListUpdate', handleListUpdate)
    })

    const toggleLove = () => {
      if (!playMusicInfo.musicInfo) return
      if (isLoved.value) {
        isLoved.value = false
        heartRef.value?.playBurst(false)
        uncollectMusic()
      } else {
        isLoved.value = true
        heartRef.value?.playBurst(true)
        collectMusic()
      }
    }

    const showPlayerDetail = () => {
      if (!playMusicInfo.musicInfo) return
      setShowPlayerDetail(true)
    }
    const imgError = () => {
      setMusicInfo({ pic: null })
    }
    const addMusicTo = () => {
      if (!musicInfo.id) return
      isShowAddMusicTo.value = true
    }

    const handleToMusicLocation = () => {
      if (!playMusicInfo.musicInfo) return
      const track = 'progress' in playMusicInfo.musicInfo
        ? playMusicInfo.musicInfo.metadata.musicInfo
        : playMusicInfo.musicInfo
      const trackId = track?.id ?? ''
      const locateToken = String(Date.now())
      const listId = playMusicInfo.listId
      const scrollIndex = playInfo.playIndex >= 0 ? String(playInfo.playIndex) : undefined

      const jumpToAlbumIfPossible = () => {
        if (track && canOpenAlbum(track)) {
          const meta = track.meta
          void router.push({
            path: '/album/detail',
            query: {
              source: track.source,
              id: String(meta.albumId),
              locateTrackId: trackId,
              locateToken,
            },
          })
          return true
        }
        return false
      }

      if (listId === LIST_IDS.LOVE) {
        void router.push({
          path: '/list',
          query: {
            id: LIST_IDS.LOVE,
            tab: 'songs',
            locateTrackId: trackId,
            scrollIndex,
            locateToken,
          },
        })
        return
      }

      if (listId === LIST_IDS.DOWNLOAD) {
        void router.push({
          path: '/download',
          query: {
            locateTrackId: trackId,
            locateToken,
          },
        })
        return
      }

      if (listId === LIST_IDS.TEMP) {
        const tempId = tempListMeta.id || ''
        if (tempId === 'library__songs_shuffle') {
          void router.push(`/list?id=${LIST_IDS.LOVE}&tab=songs&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        const playlistShuffleMatch = /^playlist_shuffle__(.+)$/.exec(tempId)
        if (playlistShuffleMatch) {
          void router.push(`/playlist/detail?id=${playlistShuffleMatch[1]}&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        const albumMatch = /^([a-z0-9]+)__album__(.+)$/.exec(tempId)
        if (albumMatch) {
          void router.push(`/album/detail?source=${albumMatch[1]}&id=${albumMatch[2]}&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        const singerMatch = /^([a-z0-9]+)__singer__(.+)$/.exec(tempId)
        if (singerMatch) {
          void router.push(`/singer/detail?source=${singerMatch[1]}&id=${singerMatch[2]}&name=${track?.singer ?? ''}&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        const boardMatch = /^board__([a-z0-9]+)__(.+)$/.exec(tempId)
        if (boardMatch) {
          void router.push(`/leaderboard?source=${boardMatch[1]}&boardId=${boardMatch[1]}__${boardMatch[2]}&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        const songListMatch = /^([a-z0-9]+)__(.+)$/.exec(tempId)
        if (songListMatch && ONLINE_SOURCES.has(songListMatch[1])) {
          void router.push(`/songList/detail?source=${songListMatch[1]}&id=${songListMatch[2]}&locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        if (tempId.startsWith('online__search')) {
          void router.push(`/search?locateTrackId=${trackId}&locateToken=${locateToken}`)
          return
        }
        if (!jumpToAlbumIfPossible()) setShowPlayList(true)
        return
      }

      if (!listId || listId === LIST_IDS.DEFAULT) {
        if (!jumpToAlbumIfPossible()) setShowPlayList(true)
        return
      }

      void router.push({
        path: '/playlist/detail',
        query: {
          id: listId,
          locateTrackId: trackId,
          scrollIndex,
          locateToken,
        },
      })
    }

    const title = computed(() => {
      return musicInfo.name
        ? formatMusicName(appSetting['download.fileName'], musicInfo.name, musicInfo.singer)
        : ''
    })

    const subtitleText = computed(() => {
      if (musicInfo.singer) return musicInfo.singer
      return statusText.value || ''
    })

    const togglePlayList = (e) => {
      e?.currentTarget?.blur?.()
      setShowPlayList(!isShowPlayList.value)
    }

    return {
      progressStyle,
      musicInfo,
      playMusicInfo,
      nowPlayTimeStr,
      maxPlayTimeStr,
      displayProgress,
      isActiveTransition,
      handleTransitionEnd,
      scrubberRef,
      dragging,
      imgError,
      subtitleText,
      title,
      showPlayerDetail,
      isLoved,
      heartRef,
      toggleLove,
      isPlay,
      togglePlay,
      playNext,
      playPrev,
      handleToMusicLocation,
      isShowPlayerDetail,
      isShowPlayList,
      togglePlayList,
      isShowAddMusicTo,
      addMusicTo,
      pressedBtn,
      onPressDown,
      onPressEnd,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.playerDock {
  position: relative;
  width: 100%;
  display: flex;
  justify-content: center;
  align-items: flex-end;
  padding: 0 16px 16px;
  box-sizing: border-box;
  pointer-events: none;
  z-index: 14;

  * {
    box-sizing: border-box;
  }
}

.bottomFade {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 106px;
  background: var(--ym-bottom-fade);
  pointer-events: none;
  z-index: 0;
}

.segRow {
  --ym-dock-height: @height-player;
  --ym-dock-pill-width: 52px;
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  pointer-events: auto;
}

.seg {
  height: @height-player;
  border-radius: @radius-dock;
  background-color: var(--ym-floating);
  box-shadow: var(--ui-shadow-playbar);
  border: none;
  transition: background-color 160ms ease;
}

.nowSeg {
  width: clamp(210px, 22vw, 268px);
  padding: 8px 10px 8px 8px;
  display: flex;
  align-items: center;
  gap: 8px;

  &:hover {
    background-color: var(--ym-surface);

    .addListBtn {
      opacity: 0.72;
    }
  }
}

:global(html.theme-dark) .nowSeg:hover {
  background-color: var(--ym-raised);
}

.nowMain {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 11px;
  cursor: pointer;
}

.picContent {
  position: relative;
  width: 48px;
  height: 48px;
  flex: none;
  display: flex;
  justify-content: center;
  align-items: center;
  border-radius: 14px;
  overflow: hidden;
  background-color: var(--ym-raised);

  &:hover .picOverlay {
    opacity: 1;

    .picOverlayChevron {
      transform: translate3d(0, 0, 0);
    }
  }
}

.picImg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.picFadeEnterActive,
.picFadeLeaveActive {
  position: absolute;
  inset: 0;
  transition: opacity var(--motion-dur-normal) var(--motion-ease-out-cubic);
  .mixin-motion-crisp();
}

.picFadeHidden {
  opacity: 0;
}

.picOverlay {
  position: absolute;
  inset: 0;
  z-index: 2;
  background-color: rgba(0, 0, 0, 0.58);
  color: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transition: opacity var(--motion-dur-fast-xs) ease;
}

.picOverlayChevron {
  transform: translate3d(0, 7px, 0);
  transition: transform 200ms var(--motion-ease-out-cubic);
  .mixin-motion-crisp();
}

.emptyPic {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-muted);
}

.infoContent {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 3px;
}

.title {
  max-width: 100%;
  font-size: 14px;
  font-weight: 700;
  line-height: 1.22;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.artist {
  max-width: 100%;
  font-size: 12px;
  font-weight: 500;
  line-height: 1.22;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.nowActions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 2px;
}

.addListBtn,
.heartBtn {
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 50%;
  background: transparent;
  padding: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  color: var(--ym-muted);
  transition:
    opacity var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    background-color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.86);

  &:hover {
    color: var(--ym-ink);
    background-color: var(--ym-glass-surface);
  }
}

.addListBtn {
  opacity: 0;

  &:hover,
  &:focus-visible {
    opacity: 1 !important;
  }
}

.heartBtn.loved {
  color: var(--ym-heart);

  &:hover {
    color: var(--ym-heart);
  }
}

.scrubberSeg {
  position: relative;
  width: clamp(180px, 23vw, 272px);
  overflow: hidden;
  cursor: pointer;
  display: flex;
  align-items: center;
  user-select: none;
  touch-action: pan-y;
  transition: background-color 160ms ease, transform var(--motion-dur-instant) var(--motion-ease-press);

  &:hover .scrubberFill,
  &.scrubDragging .scrubberFill {
    background-color: var(--ym-glass-hover);
  }

  &.scrubDragging {
    cursor: grabbing;
    transform: scaleY(0.975);
  }
}

.scrubberFill {
  position: absolute;
  inset: 0;
  transform-origin: left center;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  will-change: transform;

  &.barTransition {
    transition: transform .3s ease;
  }
}

.scrubberTimes {
  position: relative;
  z-index: 2;
  width: 100%;
  padding: 0 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  pointer-events: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
}

.timeText {
  .mixin-tabular-nums();
}

.transportSeg {
  width: 156px;
  padding: 0;
  overflow: hidden;
  display: flex;
  align-items: stretch;
  justify-content: space-between;
}

.transportBtn,
.primaryPlayBtn {
  flex: 1 1 0;
  width: 52px;
  height: 100%;
  border: none;
  border-radius: @radius-dock;
  background: transparent;
  color: var(--ym-ink);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  margin: 0;
  line-height: 0;
  outline: none;
  transition: background-color 120ms ease;

  &:hover {
    background-color: var(--ym-glass-surface);
  }
}

:global(html.theme-dark) .transportBtn:hover,
:global(html.theme-dark) .primaryPlayBtn:hover {
  background-color: rgba(255, 255, 255, 0.11);
}

.transportIcon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  .mixin-motion-crisp();
}

.pressWrap {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transform-origin: center center;
  will-change: transform;
  backface-visibility: hidden;
  transition: transform 210ms var(--motion-spring-12);

  &.pressed {
    transform: translate3d(0, 0, 0) scale3d(0.88, 0.88, 1);
    transition: transform 75ms cubic-bezier(0.2, 0, 0, 1);
  }
}

.playIconStage {
  position: relative;
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.playIconSlot {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  will-change: transform, opacity;
  backface-visibility: hidden;
}

.playIconOptical svg {
  transform: translateX(1px);
}

.playIconSvg {
  display: block;
}

.playIconEnterActive,
.playIconLeaveActive {
  transition:
    opacity 160ms cubic-bezier(0.22, 1, 0.36, 1),
    transform 160ms cubic-bezier(0.22, 1, 0.36, 1);
  .mixin-motion-crisp();
}

.playIconHidden {
  opacity: 0;
  transform: scale3d(0.72, 0.72, 1);
}

:global(:root.disableAnimation) .pressWrap,
:global(:root.disableAnimation) .playIconEnterActive,
:global(:root.disableAnimation) .playIconLeaveActive {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .pressWrap,
  .playIconEnterActive,
  .playIconLeaveActive {
    transition: none;
  }
}

.queueBtn {
  position: relative;
  width: 52px;
  flex: none;
  color: var(--ym-ink);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  outline: none;
  transition:
    background-color 120ms ease,
    color var(--motion-dur-fast-xs) ease;
  .mixin-motion-crisp();

  &:hover {
    background-color: var(--ym-surface);
  }

  &.active {
    color: var(--color-primary);
  }
}

:global(html.theme-dark) .queueBtn:hover {
  background-color: var(--ym-raised);
}

.dot {
  position: absolute;
  bottom: 11px;
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background-color: var(--color-primary);
  transform: scale(0);
  transition: transform 260ms var(--motion-spring-30);
  .mixin-motion-crisp();

  &.dotVisible {
    transform: scale(1);
  }
}
</style>
