<template>
  <footer :class="$style.playerDock">
    <div :class="$style.bottomFade" aria-hidden="true" />

    <base-tooltip-group placement="top" :offset="10" :delay="600" selector="button[aria-label], [data-tooltip-target]">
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
        <div :class="$style.scrubberWrap">
          <span
            v-if="isAutoMixing"
            :class="[$style.autoMixBadge, { [$style.autoMixBadgeHidden]: showHoverPreview || dragging }]"
            :title="autoMixTooltip"
            ignore-tip
          >
            <span :class="$style.autoMixDot" aria-hidden="true" />
            <span>{{ autoMixBadgeLabel }}</span>
          </span>
          <div
            :class="[$style.hoverBubble, { [$style.hoverBubbleVisible]: showHoverPreview }]"
            :style="{ transform: `translate3d(${hoverBubbleX}px, 0, 0) translateX(-50%)` }"
            aria-hidden="true"
          >
            {{ hoverTimeStr }}
          </div>
          <div
            ref="scrubberRef"
            :class="[
              $style.seg,
              $style.scrubberSeg,
              { [$style.scrubDragging]: dragging, [$style.scrubberAutoMixing]: isAutoMixing },
            ]"
            role="slider"
            :aria-valuemin="0"
            :aria-valuemax="100"
            :aria-valuenow="Math.round(displayProgress * 100)"
            ignore-tip
            @pointermove="handleScrubPointerMove"
            @pointerleave="handleScrubPointerLeave"
          >
            <div
              v-if="!isShowPlayerDetail"
              :class="[$style.scrubberFill, { [$style.barTransition]: isActiveTransition && !dragging }]"
              :style="{ transform: `scaleX(${displayProgress})` }"
              @transitionend="handleTransitionEnd"
            />
            <div
              v-if="!isShowPlayerDetail"
              :class="[$style.autoMixShimmer, { [$style.autoMixShimmerActive]: isAutoMixing && !dragging }]"
              aria-hidden="true"
            >
              <div :class="$style.autoMixShimmerBeam" />
            </div>
            <div
              v-if="showHoverGhost"
              :class="$style.hoverGhost"
              :style="{ left: displayProgress * 100 + '%', width: Math.max(0, hoverRatio - displayProgress) * 100 + '%' }"
              aria-hidden="true"
            />
            <div
              v-if="dragging"
              :class="$style.scrubHairlineActive"
              :style="{ transform: `translate3d(${dragX - 1}px, 0, 0)` }"
              aria-hidden="true"
            />
            <div
              v-else-if="showHoverPreview"
              :class="$style.scrubHairline"
              :style="{ transform: `translate3d(${hoverX - 1}px, 0, 0)` }"
              aria-hidden="true"
            />
            <div
              :class="[$style.miniLyricStage, { [$style.miniLyricStageVisible]: showMiniLyric }]"
              aria-hidden="true"
            >
              <transition
                mode="out-in"
                :css="!dragging"
                :enter-active-class="$style.lyricLineEnterActive"
                :enter-from-class="$style.lyricLineHidden"
                :leave-active-class="$style.lyricLineLeaveActive"
                :leave-to-class="$style.lyricLineHidden"
              >
                <span v-if="activeLineInfo.text" :key="activeLineInfo.key" :class="$style.miniLyricLine">{{ activeLineInfo.text }}</span>
              </transition>
            </div>
            <div :class="[$style.scrubberTimes, { [$style.timesWithLyric]: showMiniLyric }]">
              <span :class="[$style.timeText, $style.elapsedText]">
                <common-odometer-number :value="displayedElapsedStr" :instant="dragging" />
              </span>
              <span :class="$style.timeText">
                <common-odometer-number :value="maxPlayTimeStr" />
              </span>
            </div>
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
                <span :class="[$style.playIconSlot, { [$style.playIconVisible]: isPlay }]">
                  <Pause :size="22" :stroke-width="2.2" fill="currentColor" :class="$style.playIconSvg" />
                </span>
                <span :class="[$style.playIconSlot, $style.playIconOptical, { [$style.playIconVisible]: !isPlay }]">
                  <Play :size="22" :stroke-width="2.2" fill="currentColor" :class="$style.playIconSvg" />
                </span>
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
  autoMixState,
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
import { isPendingUnlike } from '@renderer/store/library/pendingUnlike'
import { collectMusic, playNext, playPrev, togglePlay, uncollectMusic } from '@renderer/core/player'
import { LIST_IDS } from '@common/constants'
import { formatPlayTime2 } from '@common/utils/common'
import { lyric } from '@renderer/store/player/lyric'
import { formatMusicName } from '@renderer/utils'
import { showToast } from '@renderer/utils/toast'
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
    const isAutoMixing = computed(() => autoMixState.phase === 'mixing')
    const autoMixBadgeLabel = computed(() => {
      const labels = {
        beatmatchBassSwap: '对拍混音',
        beatmatchFilterSweep: '滤波对拍',
        smartReverbFade: '混响过渡',
        smartEchoFade: '回声过渡',
        smoothEnergyFade: '柔和过渡',
      }
      return labels[autoMixState.strategy] ?? '混音中'
    })
    const autoMixTooltip = computed(() => {
      const labels = {
        gapless: '无缝衔接',
        beatmatchBassSwap: '对拍混音',
        beatmatchFilterSweep: '对拍滤波混音',
        smartEchoFade: '回声智能过渡',
        smartReverbFade: '混响智能过渡',
        smoothEnergyFade: '柔和智能过渡',
      }
      const label = autoMixState.strategy ? labels[autoMixState.strategy] : 'AutoMix 智能混音'
      const { fromBpm, toBpm } = autoMixState
      return fromBpm && toBpm
        ? `${label} · ${Math.round(fromBpm)} → ${Math.round(toBpm)} BPM`
        : label
    })
    const isShowAddMusicTo = ref(false)
    const inLoveList = ref(false)
    const currentTrackId = computed(() => {
      const info = playMusicInfo.musicInfo
      if (!info) return ''
      return 'progress' in info ? info.metadata.musicInfo.id : info.id
    })
    const isLoved = computed(() => inLoveList.value && !isPendingUnlike(currentTrackId.value))
    let loveSyncSeq = 0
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
    const hoverX = ref(0)
    const hoverRatio = ref(null)
    const scrubberWidth = ref(0)
    let disposeScrubDrag = null
    let dragRect = null
    let hoverRaf = 0
    let hoverClientX = 0

    const {
      nowPlayTimeStr,
      maxPlayTimeStr,
      progress,
      isActiveTransition,
      handleTransitionEnd,
    } = usePlayProgress()

    const displayProgress = computed(() => {
      const val = dragging.value ? dragProgress.value : (progress.value || 0)
      return Math.min(1, Math.max(0, val))
    })

    const showHoverPreview = computed(() => hoverRatio.value !== null && !dragging.value && playProgress.maxPlayTime > 0)
    const showHoverGhost = computed(() => showHoverPreview.value && hoverRatio.value > displayProgress.value)
    const hoverBubbleX = computed(() => Math.min(Math.max(hoverX.value, 26), Math.max(26, scrubberWidth.value - 26)))
    const hoverTimeStr = computed(() => formatPlayTime2((hoverRatio.value ?? 0) * playProgress.maxPlayTime))
    const dragX = computed(() => displayProgress.value * scrubberWidth.value)
    const displayedElapsedStr = computed(() => (
      dragging.value && playProgress.maxPlayTime > 0
        ? formatPlayTime2(dragProgress.value * playProgress.maxPlayTime)
        : nowPlayTimeStr.value
    ))
    const cleanLyricText = (raw) => String(raw ?? '')
      .replace(/<\d+,\d+>|\[[0-9:.]+\]/g, '')
      .replace(/\s+/g, ' ')
      .trim()

    const activeLineInfo = computed(() => {
      if (!musicInfo.id) return { key: '', text: '' }
      const lines = lyric.lines
      if (lines.length > 0) {
        const timeSec = dragging.value && playProgress.maxPlayTime > 0
          ? dragProgress.value * playProgress.maxPlayTime
          : playProgress.nowPlayTime
        const effectiveMs = Math.max(0, timeSec * 1000) + (lyric.offset || 0) + (lyric.tempOffset || 0)
        let lo = 0
        let hi = lines.length - 1
        let idx = -1
        while (lo <= hi) {
          const mid = (lo + hi) >> 1
          if (lines[mid].time <= effectiveMs) {
            idx = mid
            lo = mid + 1
          } else {
            hi = mid - 1
          }
        }
        if (idx < 0) return { key: '', text: '' }
        let text = ''
        let matchedIdx = idx
        for (let step = 0; step < 3 && idx - step >= 0; step++) {
          text = cleanLyricText(lines[idx - step].text)
          if (text) {
            matchedIdx = idx - step
            break
          }
        }
        if (!text) return { key: '', text: '' }
        return { key: `${musicInfo.id}:${matchedIdx}`, text }
      }
      const raw = typeof lyric.text === 'string'
        ? lyric.text
        : (lyric.text?.text ?? '')
      const text = cleanLyricText(raw)
      if (!text) return { key: '', text: '' }
      return { key: `${musicInfo.id}:${lyric.line}`, text }
    })
    const alwaysShowMiniLyric = computed(() => Boolean(appSetting['common.miniLyricAlwaysShow']))
    const showMiniLyric = computed(() => (
      Boolean(activeLineInfo.value.text) && (alwaysShowMiniLyric.value || hoverRatio.value !== null || dragging.value)
    ))

    const handleScrubPointerMove = (e) => {
      if (e.pointerType === 'touch' || !scrubberRef.value) return
      hoverClientX = e.clientX
      if (hoverRaf) return
      hoverRaf = requestAnimationFrame(() => {
        hoverRaf = 0
        const el = scrubberRef.value
        if (!el) return
        const rect = dragRect ?? el.getBoundingClientRect()
        scrubberWidth.value = rect.width
        const x = Math.min(rect.width, Math.max(0, hoverClientX - rect.left))
        hoverX.value = x
        hoverRatio.value = rect.width > 0 ? x / rect.width : null
      })
    }

    const handleScrubPointerLeave = () => {
      if (hoverRaf) cancelAnimationFrame(hoverRaf)
      hoverRaf = 0
      hoverRatio.value = null
    }

    const computeRatio = (clientX) => {
      if (!dragRect || dragRect.width <= 0) return 0
      return Math.min(1, Math.max(0, (clientX - dragRect.left) / dragRect.width))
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
          dragRect = scrubberRef.value.getBoundingClientRect()
          scrubberWidth.value = dragRect.width
          dragging.value = true
          dragProgress.value = computeRatio(event.clientX)
        },
        move(event) {
          dragProgress.value = computeRatio(event.clientX)
        },
        end(_, info) {
          if (!dragging.value) return
          dragging.value = false
          dragRect = null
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
      const seq = ++loveSyncSeq
      const id = currentTrackId.value
      if (!id) {
        inLoveList.value = false
        return
      }
      const exists = await checkListExistMusic(loveList.id, id)
      if (seq !== loveSyncSeq) return
      inLoveList.value = exists
    }

    const handleListUpdate = (listIds) => {
      if (Array.isArray(listIds) && listIds.includes(loveList.id)) {
        void syncLoveStatus()
      }
    }

    watch(currentTrackId, () => {
      void syncLoveStatus()
    }, { immediate: true })

    window.app_event.on('myListUpdate', handleListUpdate)

    onBeforeUnmount(() => {
      handleScrubPointerLeave()
      dragRect = null
      disposeScrubDrag?.()
      disposeScrubDrag = null
      window.app_event.off('myListUpdate', handleListUpdate)
    })

    const toggleLove = () => {
      if (!playMusicInfo.musicInfo) return
      if (isLoved.value) {
        heartRef.value?.playBurst(false)
        uncollectMusic()
        showToast('已取消喜欢')
      } else {
        const wasPending = isPendingUnlike(currentTrackId.value)
        heartRef.value?.playBurst(true)
        collectMusic()
        inLoveList.value = true
        showToast(wasPending ? '已重新喜欢' : '已添加到我喜欢的音乐')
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
      isAutoMixing,
      autoMixBadgeLabel,
      autoMixTooltip,
      musicInfo,
      playMusicInfo,
      nowPlayTimeStr,
      maxPlayTimeStr,
      displayedElapsedStr,
      displayProgress,
      showHoverPreview,
      showHoverGhost,
      hoverBubbleX,
      hoverTimeStr,
      hoverX,
      hoverRatio,
      dragX,
      activeLineInfo,
      showMiniLyric,
      handleScrubPointerMove,
      handleScrubPointerLeave,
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
  height: 110px;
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
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition:
    opacity var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    background-color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();

  &:active:not([disabled]):not([data-disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.86, 0.86, 1);
    transition-timing-function: ease, ease, ease, var(--motion-ease-press-down);
  }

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

.scrubberWrap {
  position: relative;
  flex: none;
  width: clamp(210px, 25vw, 300px);
  height: @height-player;
}

.autoMixBadge {
  position: absolute;
  right: 12px;
  top: -24px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 6px;
  border: 1px solid var(--ym-line-strong);
  border-radius: 999px;
  background-color: var(--ym-floating);
  color: var(--ym-muted);
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  pointer-events: none;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
}

.autoMixBadgeHidden {
  opacity: 0;
}

.autoMixDot {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background-color: var(--color-primary);
  animation: autoMixPulse calc(var(--motion-dur-slow) * 4) var(--motion-ease-in-out) infinite;
}

.autoMixShimmer {
  position: absolute;
  inset: 0;
  z-index: 1;
  pointer-events: none;
  overflow: hidden;
  opacity: 0;
  transition: opacity var(--motion-dur-normal) var(--motion-ease-out);
}

.autoMixShimmerBeam {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 0;
  width: 65%;
  background: linear-gradient(90deg, transparent 0%, var(--color-primary) 50%, transparent 100%);
  opacity: 0.22;
  transform: translate3d(-110%, 0, 0);
  will-change: transform;
  animation: autoMixSweep calc(var(--motion-dur-slow) * 6.5) linear infinite;
  animation-play-state: paused;
}

.autoMixShimmerActive {
  opacity: 1;

  .autoMixShimmerBeam {
    animation-play-state: running;
  }
}

@keyframes autoMixSweep {
  from {
    transform: translate3d(-110%, 0, 0);
  }
  to {
    transform: translate3d(210%, 0, 0);
  }
}

@keyframes autoMixPulse {
  0%, 100% {
    opacity: 1;
  }
  50% {
    opacity: 0.35;
  }
}

:global(:root.disableAnimation) .autoMixDot,
:global(:root.disableAnimation) .autoMixShimmerBeam {
  animation: none;
}

:global(:root.disableAnimation) .autoMixShimmer {
  display: none;
}

@media (prefers-reduced-motion: reduce) {
  .autoMixDot,
  .autoMixShimmerBeam {
    animation: none;
  }

  .autoMixShimmer {
    display: none;
  }
}

.hoverBubble {
  position: absolute;
  bottom: calc(100% + 10px);
  left: 0;
  pointer-events: none;
  z-index: 20;
  padding: 5px 10px;
  border-radius: 999px;
  background-color: #2e2e33;
  color: #f7f7f8;
  font-size: 12px;
  font-weight: 700;
  line-height: 1;
  white-space: nowrap;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.24);
  opacity: 0;
  transition: opacity 150ms cubic-bezier(0.33, 1, 0.68, 1);
  .mixin-tabular-nums();
  .mixin-motion-crisp();
}

.hoverBubbleVisible {
  opacity: 1;
}

:global(html.theme-dark) .hoverBubble {
  background-color: #2b2b30;
}

.scrubberSeg {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: hidden;
  cursor: pointer;
  display: flex;
  align-items: center;
  user-select: none;
  touch-action: pan-y;
  transition: background-color var(--motion-dur-normal) var(--motion-ease-out);

  &::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    border: 1px solid var(--color-primary-alpha-800);
    pointer-events: none;
    z-index: 4;
    opacity: 0;
    transition: opacity var(--motion-dur-normal) var(--motion-ease-out);
  }

  &.scrubberAutoMixing::after {
    opacity: 1;
  }

  &:hover .scrubberFill,
  &.scrubDragging .scrubberFill {
    background-color: var(--ym-glass-hover);
  }

  &.scrubDragging {
    cursor: grabbing;
  }
}

.scrubberFill {
  position: absolute;
  inset: 0;
  transform-origin: left center;
  background-color: rgba(11, 11, 13, 0.08);
  pointer-events: none;
  will-change: transform;

  &.barTransition {
    transition: transform .3s ease;
  }
}

:global(html.theme-dark) .scrubberFill {
  background-color: rgba(255, 255, 255, 0.18);
}

.hoverGhost {
  position: absolute;
  top: 0;
  bottom: 0;
  z-index: 1;
  pointer-events: none;
  background-color: rgba(11, 11, 13, 0.04);
}

:global(html.theme-dark) .hoverGhost {
  background-color: rgba(255, 255, 255, 0.08);
}

.scrubHairline,
.scrubHairlineActive {
  position: absolute;
  left: 0;
  width: 2px;
  z-index: 3;
  pointer-events: none;
  will-change: transform;
}

.scrubHairline {
  top: 0;
  bottom: 0;
  background-color: var(--ym-ink);
}

.scrubHairlineActive {
  top: 12px;
  bottom: 12px;
  border-radius: 1px;
  background-color: var(--ym-accent, var(--color-primary));
}

.miniLyricStage {
  position: absolute;
  left: 16px;
  right: 16px;
  top: 10px;
  height: 20px;
  overflow: hidden;
  z-index: 2;
  pointer-events: none;
  opacity: 0;
  transition: opacity 140ms cubic-bezier(0.33, 1, 0.68, 1) 0ms;
}

.miniLyricStageVisible {
  opacity: 1;
  transition: opacity 210ms cubic-bezier(0.33, 1, 0.68, 1) 30ms;
}

.miniLyricLine {
  display: block;
  width: 100%;
  font-size: 13.5px;
  font-weight: 600;
  line-height: 20px;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.lyricLineEnterActive {
  transition: opacity 150ms cubic-bezier(0.22, 1, 0.36, 1);
}

.lyricLineLeaveActive {
  transition: opacity 90ms cubic-bezier(0.4, 0, 1, 1);
}

.lyricLineHidden {
  opacity: 0;
}

.scrubberTimes {
  position: relative;
  z-index: 2;
  width: 100%;
  padding: 0 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  pointer-events: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
  transform: translate3d(0, 0, 0);
  transition: transform 240ms cubic-bezier(0.33, 1, 0.68, 1);
}

.timesWithLyric {
  transform: translate3d(0, 12px, 0);

  .elapsedText {
    opacity: 0.66;
  }
}

:global(html.theme-dark) .timesWithLyric .elapsedText {
  opacity: 0.62;
}

.timeText {
  .mixin-tabular-nums();
}

.elapsedText {
  color: var(--ym-ink);
  font-weight: 600;
  opacity: 1;
  transition: opacity 240ms cubic-bezier(0.33, 1, 0.68, 1);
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
  transition: transform var(--motion-dur-press) var(--motion-spring-30);

  &.pressed {
    transform: translate3d(0, 0, 0) scale3d(0.86, 0.86, 1);
    transition: transform var(--motion-dur-press) var(--motion-ease-press-down);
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
  opacity: 0;
  transform: translate3d(0, 0, 0) scale3d(0.01, 0.01, 1);
  will-change: transform, opacity;
  .mixin-motion-crisp();
  transition:
    opacity 180ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 0.2, 1);

  &.playIconVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  }
}

.playIconOptical svg {
  transform: translateX(1px);
}

.playIconSvg {
  display: block;
}

:global(:root.disableAnimation) .pressWrap,
:global(:root.disableAnimation) .playIconSlot,
:global(:root.disableAnimation) .lyricLineEnterActive,
:global(:root.disableAnimation) .lyricLineLeaveActive,
:global(:root.disableAnimation) .miniLyricStage,
:global(:root.disableAnimation) .miniLyricStageVisible,
:global(:root.disableAnimation) .scrubberTimes,
:global(:root.disableAnimation) .scrubberSeg,
:global(:root.disableAnimation) .scrubberSeg::after,
:global(:root.disableAnimation) .autoMixShimmer,
:global(:root.disableAnimation) .autoMixBadge,
:global(:root.disableAnimation) .hoverBubble,
:global(:root.disableAnimation) .elapsedText {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .pressWrap,
  .playIconSlot,
  .lyricLineEnterActive,
  .lyricLineLeaveActive,
  .miniLyricStage,
  .miniLyricStageVisible,
  .scrubberTimes,
  .scrubberSeg,
  .scrubberSeg::after,
  .autoMixShimmer,
  .autoMixBadge,
  .hoverBubble,
  .elapsedText {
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
