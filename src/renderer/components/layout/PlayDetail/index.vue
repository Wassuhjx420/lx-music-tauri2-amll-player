<template>
  <div style="display: contents">
    <transition
      :enter-active-class="$style.detailEnterActive"
      :enter-from-class="$style.detailEnterFrom"
      :leave-active-class="$style.detailLeaveActive"
      :leave-to-class="$style.detailLeaveTo"
      @after-enter="handleAfterEnter"
      @before-leave="handleBeforeLeave"
      @after-leave="handleAfterLeave"
    >
      <div v-if="isShowPlayerDetail" :data-tauri-drag-region="isFullscreen ? null : 'deep'" data-tauri-drag-dblclick="false" :class="[$style.container, { fullscreen: isFullscreen }]" :style="detailThemeVars">
        <div v-if="showFallbackBg" :class="$style.bg" :style="fallbackBgStyle"></div>
        <AmllBackground
          v-if="bgVisibled && coverSource && !backgroundFailed"
          :album="coverSource"
          :is-playing="isPlay"
          :has-lyric="!!(musicInfo.ttml || musicInfo.lrc || musicInfo.lxlrc)"
          :bg-mode="appSetting['playDetail.bgMode']"
          @ready="handleBackgroundReady($event)"
          @error="handleBackgroundError"
        ></AmllBackground>
        <div :class="$style.backgroundScrim"></div>

        <div :class="$style.headerLayer" :data-tauri-drag-region="isFullscreen ? null : 'deep'">
          <ControlBtnsRightHeader :class="$style.windowBtnsLayer"></ControlBtnsRightHeader>

          <div :class="$style.modePillStage">
            <nav ref="modePillBarRef" data-tauri-drag-region="false" :class="$style.modePillBar" :aria-label="$t('play_detail__tab_lyrics')">
              <div
                v-show="modePillVisible"
                :class="[$style.modeSlidingPill, { [$style.modePillAnimate]: modePillAnimate }]"
                :style="modePillStyle"
                aria-hidden="true"
              ></div>
              <button
                v-for="tab in viewTabs"
                :key="tab.id"
                :data-indicator-key="tab.id"
                type="button"
                :class="[$style.modePill, { [$style.modePillActive]: activeView === tab.id }]"
                @click="switchView(tab.id, $event)"
              >
                <span :class="$style.modePillText">{{ $t(tab.labelKey) }}</span>
              </button>
            </nav>
          </div>
        </div>

        <div :class="[$style.main, { [$style.mainShowcase]: !isPrimaryView }]">
          <div v-show="isPrimaryView" :class="[$style.left, { [$style.panelReveal]: isPrimaryView }]">
            <div data-tauri-drag-region="false" :class="$style.info">
              <div :class="$style.artShowcase">
                <div :class="$style.artGlow" aria-hidden="true"></div>
                <div
                  v-if="activeView !== 'vinyl'"
                  ref="deckGhostRef"
                  :class="[$style.deckGhostCover, deckGhostActive ? (deckGhostOnTop ? $style.deckGhostTop : $style.deckGhostUnder) : $style.deckGhostIdle]"
                  :style="deckGhostStyle"
                  aria-hidden="true"
                >
                  <img v-if="deckGhostPic" :src="deckGhostPic" :class="$style.deckGhostImg" alt="" loading="eager" decoding="async">
                </div>
                <transition
                  :enter-active-class="$style.artSwitchEnterActive"
                  :enter-from-class="$style.artSwitchEnterFrom"
                  :leave-active-class="$style.artSwitchLeaveActive"
                  :leave-to-class="$style.artSwitchLeaveTo"
                >
                  <div
                    v-if="activeView !== 'vinyl'"
                    key="cover"
                    :class="$style.coverStage"
                  >
                    <div
                      ref="coverPlayScaleRef"
                      :class="[$style.coverPlayScale, { [$style.coverPlaying]: isCoverPlaying }]"
                    >
                      <div
                        ref="coverFrameRef"
                        :class="$style.coverFrame"
                        ignore-tip
                        :aria-label="$t('cover_picker__title')"
                        @click="openCoverSourceModal"
                      >
                        <AppleMusicCover
                          v-if="playMusicInfo.musicInfo"
                          :class="$style.coverMedia"
                          :music-info="playMusicInfo.musicInfo"
                          :fallback-src="musicInfo.pic"
                          :cover-override="coverOverride"
                          :is-playing="isPlay && isPrimaryView && visibled"
                        ></AppleMusicCover>
                        <div v-else :class="$style.emptyArtPlaceholder">
                          <Disc3 :size="48" :stroke-width="1.5" aria-hidden="true"></Disc3>
                        </div>
                      </div>
                    </div>
                    <button
                      v-if="playMusicInfo.musicInfo"
                      type="button"
                      :class="$style.artHoverPill"
                      @click.stop="openCoverSourceModal"
                    >
                      <ImageIcon :size="13" :stroke-width="2" aria-hidden="true"></ImageIcon>
                      <span>{{ $t('play_detail__tool_cover') }}</span>
                    </button>
                  </div>
                  <div
                    v-else
                    key="vinyl"
                    :class="$style.vinylStage"
                    ignore-tip
                    :aria-label="$t('cover_picker__title')"
                    @click="openCoverSourceModal"
                  >
                    <div :class="[$style.vinylDisc, { [$style.vinylSpinning]: isPlay }]">
                      <div :class="$style.vinylGrooves" aria-hidden="true"></div>
                      <div :class="$style.vinylLabel">
                        <AppleMusicCover
                          v-if="playMusicInfo.musicInfo"
                          :class="$style.vinylCoverMedia"
                          :music-info="playMusicInfo.musicInfo"
                          :fallback-src="musicInfo.pic"
                          :cover-override="coverOverride"
                          :is-playing="isPlay"
                        ></AppleMusicCover>
                        <div v-else :class="$style.emptyArtPlaceholder">
                          <Disc3 :size="36" :stroke-width="1.5" aria-hidden="true"></Disc3>
                        </div>
                      </div>
                      <div :class="$style.vinylSpindle" aria-hidden="true"></div>
                    </div>
                    <div :class="$style.vinylSheen" aria-hidden="true"></div>
                    <svg :class="[$style.tonearm, { [$style.tonearmEngaged]: isPlay }]" viewBox="0 0 120 220" aria-hidden="true">
                      <circle cx="86" cy="28" r="14" fill="rgba(255, 255, 255, 0.16)" stroke="rgba(255, 255, 255, 0.34)" stroke-width="2"></circle>
                      <circle cx="86" cy="28" r="5" fill="#e5e5ea"></circle>
                      <path d="M86 38 L82 142 L64 176" fill="none" stroke="rgba(240, 240, 245, 0.88)" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"></path>
                      <rect x="54" y="172" width="16" height="24" rx="4" transform="rotate(24 62 184)" fill="#f2f2f7"></rect>
                    </svg>
                  </div>
                </transition>
              </div>

              <div :class="[$style.trackMeta, { [$style.trackEnter]: isTrackEntering }]">
                <h1 :class="$style.trackTitle" :title="musicInfo.name">{{ musicInfo.name }}</h1>
                <div :class="$style.trackSubRow">
                  <p :class="$style.trackArtist">
                    <common-singer-links
                      v-if="playMusicInfo.musicInfo"
                      :source="playMusicInfo.musicInfo.source"
                      :singer="musicInfo.singer"
                      @navigate="hide"
                    ></common-singer-links>
                    <span v-else>{{ musicInfo.singer }}</span>
                  </p>
                </div>
                <div v-if="musicInfo.album" :class="$style.trackAlbumRow">
                  <span
                    v-if="canOpenCurrentAlbum"
                    :class="['select', $style.albumLink]"
                    :aria-label="musicInfo.album"
                    @click.stop="handleAlbumLink"
                  >{{ musicInfo.album }}</span>
                  <span v-else :class="$style.albumText" :aria-label="musicInfo.album">{{ musicInfo.album }}</span>
                </div>
              </div>
            </div>
          </div>

          <div v-show="isPrimaryView" data-tauri-drag-region="false" :class="[$style.lyricSlot, { [$style.panelReveal]: isPrimaryView }]">
            <transition enter-active-class="animated-quick fadeIn" leave-active-class="animated-quick fadeOut">
              <div v-if="visibled && lyricRenderMode != 'legacy'" :class="$style.right" :style="{ '--amll-lp-font-size': lyricFontSize + 'rem', '--playDetail-lrc-font-weight': String(lyricFontWeight), '--playDetail-lrc-font-family': lyricFontFamily }">
                <AmllLyricPlayer
                  v-if="showAmllLyricPlayer"
                  :music-id="musicInfo.id"
                  :source="musicInfo"
                  :now-play-time="playProgress.nowPlayTime"
                  :is-playing="isPlay"
                  :visible="isPrimaryView"
                  :playback-rate="playbackRate"
                  :lyric-offset="lyric.offset"
                  :temp-offset="lyric.tempOffset"
                  :align="appSetting['playDetail.style.align']"
                  :font-size="lyricFontSize"
                  :font-weight="lyricFontWeight"
                  :font-family="lyricFontFamily"
                  :show-translation="appSetting['player.isShowLyricTranslation']"
                  :show-romanization="appSetting['player.isShowLyricRoma']"
                  :swap-extended-lyrics="appSetting['player.isSwapLyricTranslationAndRoma']"
                  :use-word-lyrics="appSetting['player.isPlayLxlrc']"
                  @seek="handleAmllSeek"
                  @contextmenu="handleShowLyricMenu"
                  @error="handleAmllError"
                  @untimed="handleAmllUntimed"
                ></AmllLyricPlayer>
                <UntimedLyricPlayer
                  v-else-if="hasUntimedLyric && !isLyricLoading"
                  :key="musicInfo.id"
                  :lines="untimedLyricLines"
                  :music-id="musicInfo.id"
                  :align="appSetting['playDetail.style.align']"
                  :font-size="lyricFontSize"
                  @contextmenu="handleShowLyricMenu"
                ></UntimedLyricPlayer>
                <div
                  v-else-if="!isLyricLoading"
                  :class="$style.emptyPlaceholder"
                  @contextmenu.stop.prevent="handleShowLyricMenu"
                >
                  <div :class="$style.emptyText">{{ $t('player__no_lyric') || '无歌词' }}</div>
                </div>
                <div v-if="hasAmllTimedLyric" :class="$style.offsetControls">
                  <transition enter-active-class="animated fadeIn" leave-active-class="animated fadeOut">
                    <div v-if="offsetToastVisible" :class="$style.offsetToastPill">{{ offsetToastText }}</div>
                  </transition>
                  <div
                    :class="[$style.offsetBtns, { [$style.offsetBtnsVisible]: offsetToastVisible }]"
                  >
                    <button
                      type="button"
                      :class="$style.offsetBtn"
                      :aria-label="$t('lyric_menu__offset_add_100')"
                      @click.stop="handleAdjustOffset(100, $event)"
                    >
                      <span :class="$style.offsetBtnInner">
                        <svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor">
                          <path fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.477 2 12s4.477 10 10 10 10-4.477 10-10S17.523 2 12 2zm1 6a1 1 0 0 0-2 0v3H8a1 1 0 0 0 0 2h3v3a1 1 0 0 0 2 0v-3h3a1 1 0 0 0 0-2h-3V8z"></path>
                        </svg>
                      </span>
                    </button>
                    <button
                      type="button"
                      :class="$style.offsetBtn"
                      :aria-label="$t('lyric_menu__offset_dec_100')"
                      @click.stop="handleAdjustOffset(-100, $event)"
                    >
                      <span :class="$style.offsetBtnInner">
                        <svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor">
                          <path fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.477 2 12s4.477 10 10 10 10-4.477 10-10S17.523 2 12 2zM8 11a1 1 0 0 0 0 2h8a1 1 0 1 0 0-2H8z"></path>
                        </svg>
                      </span>
                    </button>
                    <button
                      type="button"
                      :class="[$style.offsetBtn, $style.transBtn, { [$style.transBtnActive]: isShowLyricTranslation }]"
                      :aria-label="isShowLyricTranslation ? $t('player__translation_hide') : $t('player__translation_show')"
                      @click.stop="handleToggleTranslation($event)"
                    >
                      <span :class="$style.offsetBtnInner">
                        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M8.25 3v2.5M3.25 5.5h10M10.75 5.5c-.6 3.8-3 6.7-7.25 8.5M5.75 8c1.5 2.3 3.8 4.3 6.75 5.8"></path>
                          <path d="M12.75 20.5 16.75 11.5l4 9M14.1 17.5h5.3"></path>
                        </svg>
                      </span>
                    </button>
                  </div>
                </div>
                <LyricMenu
                  v-if="lyricMenuVisible"
                  v-model="lyricMenuVisible"
                  :xy="lyricMenuXY"
                  :lyric-info="lyricInfo"
                  @update-lyric="handleUpdateLyric"
                ></LyricMenu>
              </div>
              <LyricPlayer v-else-if="visibled && lyricRenderMode == 'legacy'"></LyricPlayer>
            </transition>
          </div>

          <div v-show="!isPrimaryView" data-tauri-drag-region="false" :class="[$style.secondaryPanelCol, { [$style.panelReveal]: !isPrimaryView }]">
            <transition
              :enter-active-class="$style.subPanelEnterActive"
              :enter-from-class="$style.subPanelEnterFrom"
              :leave-active-class="$style.subPanelLeaveActive"
              :leave-to-class="$style.subPanelLeaveTo"
            >
              <music-comment
                v-if="visibled && commentMounted"
                v-show="activeView === 'comments'"
                :show="activeView === 'comments'"
                :music-info="playMusicInfo.musicInfo"
                :music-name="musicInfo.name"
                :singer="musicInfo.singer"
                :album="musicInfo.album"
                @close="returnToPrimaryView"
              ></music-comment>
            </transition>
            <transition
              :enter-active-class="$style.subPanelEnterActive"
              :enter-from-class="$style.subPanelEnterFrom"
              :leave-active-class="$style.subPanelLeaveActive"
              :leave-to-class="$style.subPanelLeaveTo"
            >
              <PlayDetailQueue
                v-if="visibled && queueMounted"
                v-show="activeView === 'queue'"
                :active="activeView === 'queue'"
              ></PlayDetailQueue>
            </transition>
          </div>

          <div v-show="!isPrimaryView" data-tauri-drag-region="false" :class="[$style.showcaseCol, { [$style.panelReveal]: !isPrimaryView }]">
            <div :class="$style.showcaseStage">
              <div
                :class="[$style.tiltedArtWrap, activeView === 'comments' ? $style.tiltRight : $style.tiltLeft]"
                :title="$t('play_detail__back_to_playing')"
                @click="returnToPrimaryView"
              >
                <div :class="$style.artGlow" aria-hidden="true"></div>
                <AppleMusicCover
                  v-if="!isPrimaryView && playMusicInfo.musicInfo"
                  :class="$style.tiltedArt"
                  :music-info="playMusicInfo.musicInfo"
                  :fallback-src="musicInfo.pic"
                  :cover-override="coverOverride"
                  :is-playing="isPlay && !isPrimaryView"
                ></AppleMusicCover>
                <div v-else-if="!isPrimaryView" :class="[$style.tiltedArt, $style.emptyArtPlaceholder]">
                  <Disc3 :size="48" :stroke-width="1.5" aria-hidden="true"></Disc3>
                </div>
              </div>
              <transition
                :enter-active-class="$style.captionEnterActive"
                :enter-from-class="$style.captionEnterFrom"
                :leave-active-class="$style.captionLeaveActive"
                :leave-to-class="$style.captionLeaveTo"
              >
                <div v-if="activeView === 'queue' && musicInfo.name" :class="$style.showcaseCaption">
                  <div :class="$style.showcaseTitle">{{ musicInfo.name }}</div>
                  <div :class="$style.showcaseArtist">{{ musicInfo.singer }}</div>
                </div>
              </transition>
            </div>
          </div>
        </div>

        <play-bar
          data-tauri-drag-region="false"
          :class="$style.footerLayer"
          :active-view="activeView"
          @toggle-queue="handleToggleQueue"
        ></play-bar>
        <transition enter-active-class="animated-fast fadeIn" leave-active-class="animated-fast fadeOut">
          <common-audio-visualizer v-if="appSetting['player.audioVisualization'] && visibled"></common-audio-visualizer>
        </transition>
        <material-modal :show="isShowSourceModal" :close-btn="false" :dark="true" bg-close="bg-close" teleport="#root" @close="closeSourceModal">
          <LyricSourcePanel v-if="isShowSourceModal && sourceModalPage == 'lyric'" @close="closeSourceModal" @open-cover="openCoverSourceModal"></LyricSourcePanel>
          <CoverSourcePanel v-else-if="isShowSourceModal" @back="openLyricSourceModal" @close="closeSourceModal"></CoverSourcePanel>
        </material-modal>
      </div>
    </transition>
  </div>
</template>


<script>
import { ref, watch, reactive, nextTick, computed, onMounted, onBeforeUnmount, defineAsyncComponent } from '@common/utils/vueTools'
import { Disc3, Image as ImageIcon } from '@lucide/vue'
import { isFullscreen } from '@renderer/store'
import {
  isShowPlayerDetail,
  isPlayerDetailCovered,
  isShowPlayComment,
  isShowPlayList,
  isPlay,
  lastTrackSwitchDir,
  isLyricLoading,
  musicInfo,
  playMusicInfo,
} from '@renderer/store/player/state'
import { animateElement, evaluateSpringCurve, isMotionEnabled } from '@renderer/utils/springMotion'
import {
  setShowPlayerDetail,
  setShowPlayComment,
  setShowPlayList,
  setMusicInfo,
} from '@renderer/store/player/action'
import PlayBar from './PlayBar.vue'
import AmllLyricPlayer from './AmllLyricPlayer.vue'
import AmllBackground from './AmllBackground.vue'
import AppleMusicCover from './AppleMusicCover.vue'
import LyricMenu from './components/LyricMenu.vue'
import {
  isShowSourceModal,
  sourceModalPage,
  openLyricSourceModal,
  openCoverSourceModal,
  closeSourceModal,
} from '@renderer/utils/sourceModal'
import ControlBtnsRightHeader from './ControlBtnsRightHeader.vue'
import { registerAutoHideMounse, unregisterAutoHideMounse } from './autoHideMounse'
import { requestIdleCacheTrim, cancelIdleCacheTrim } from '@renderer/core/windowLifecycle'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { play } from '@renderer/core/player/action'
import { closeWindow, maxWindow, minWindow, setFullScreen, saveLyricEdited } from '@renderer/utils/ipc'
import { getCoverOverride } from '@renderer/utils/coverSettings'
import { useCoverTone } from '@renderer/utils/coverTone'
import { useLyricFontPresentation } from '@renderer/utils/lyricFont'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import useAlbumLink from '@renderer/utils/useAlbumLink'
import { lyric } from '@renderer/store/player/lyric'
import { playProgress } from '@renderer/store/player/playProgress'
import { playbackRate } from '@renderer/store/player/playbackRate'
import { setLyricOffset } from '@renderer/core/lyric'
import { isPureMusicLine } from '@renderer/core/music/lyricMetadata'
import { ttmlWordTimingRx, ttmlLineTimingRx } from '@renderer/core/music/lyricProvider'

const LyricPlayer = defineAsyncComponent(async() => import('./LyricPlayer.vue'))
const UntimedLyricPlayer = defineAsyncComponent(async() => import('./UntimedLyricPlayer.vue'))
const MusicComment = defineAsyncComponent(async() => import('./components/MusicComment/index.vue'))
const PlayDetailQueue = defineAsyncComponent(async() => import('./components/PlayDetailQueue.vue'))
const LyricSourcePanel = defineAsyncComponent(async() => import('./components/LyricSourcePanel.vue'))
const CoverSourcePanel = defineAsyncComponent(async() => import('./components/CoverSourcePanel.vue'))

const PLAY_DETAIL_LYRIC_SCALE = 1.2
const PLAY_DETAIL_FULLSCREEN_LYRIC_SCALE = 1.1
const PRIMARY_VIEW_STORAGE_KEY = 'ym_playdetail_view_mode'

const viewTabs = [
  { id: 'cover', labelKey: 'play_detail__tab_lyrics' },
  { id: 'vinyl', labelKey: 'play_detail__tab_vinyl' },
  { id: 'comments', labelKey: 'play_detail__tab_comments' },
  { id: 'queue', labelKey: 'play_detail__tab_queue' },
]

const loadSavedPrimaryView = () => {
  try {
    return localStorage.getItem(PRIMARY_VIEW_STORAGE_KEY) === 'vinyl' ? 'vinyl' : 'cover'
  } catch {
    return 'cover'
  }
}

const offsetTagRxp = /(?:^|\n)\s*\[offset:\s*(\S+(?:\d+)*)\s*\]/
const offsetTagAllRxp = /(^|\n)\s*\[offset:\s*(\S+(?:\d+)*)\s*\]/g

const timestampValue = String.raw`\d{1,3}(?::\d{1,3}){1,2}(?:[.,]\d{1,3})?`
const timestampRx = new RegExp(`\\[(${timestampValue})\\]`, 'g')

const parseTimestamp = value => {
  const parts = value.split(':')
  const secondsPart = parts.pop() ?? '0'
  const [secondsValue, fractionValue = ''] = secondsPart.split(/[.,]/)
  const seconds = Number(secondsValue)
  const minutes = Number(parts.pop() ?? 0)
  const hours = Number(parts.pop() ?? 0)
  const fraction = Number((fractionValue + '000').slice(0, 3))

  if (![hours, minutes, seconds, fraction].every(Number.isFinite)) return null
  return hours * 60 * 60 * 1000 + minutes * 60 * 1000 + seconds * 1000 + fraction
}

const saveLyricOffset = (targetMusicInfo, source, nextOffset) => {
  if (!targetMusicInfo) return
  let { lrc, tlrc, rlrc, lxlrc } = source
  const { ttml, provider } = source

  if (ttml?.trim()) return

  if (lrc) {
    if (offsetTagRxp.test(lrc)) lrc = lrc.replace(offsetTagAllRxp, `$1[offset:${nextOffset}]`)
    else lrc = `[offset:${nextOffset}]\n` + lrc
  }
  if (tlrc) {
    if (offsetTagRxp.test(tlrc)) tlrc = tlrc.replace(offsetTagAllRxp, `$1[offset:${nextOffset}]`)
    else tlrc = `[offset:${nextOffset}]\n` + tlrc
  }
  if (rlrc) {
    if (offsetTagRxp.test(rlrc)) rlrc = rlrc.replace(offsetTagAllRxp, `$1[offset:${nextOffset}]`)
    else rlrc = `[offset:${nextOffset}]\n` + rlrc
  }
  if (lxlrc) {
    if (offsetTagRxp.test(lxlrc)) lxlrc = lxlrc.replace(offsetTagAllRxp, `$1[offset:${nextOffset}]`)
    else lxlrc = `[offset:${nextOffset}]\n` + lxlrc
  }

  void saveLyricEdited(targetMusicInfo, {
    lyric: lrc,
    tlyric: tlrc,
    rlyric: rlrc,
    lxlyric: lxlrc,
    provider,
  })
}

export default {
  name: 'CorePlayDetail',
  components: {
    ControlBtnsRightHeader,
    Disc3,
    ImageIcon,
    LyricPlayer,
    PlayBar,
    AmllLyricPlayer,
    UntimedLyricPlayer,
    AmllBackground,
    AppleMusicCover,
    LyricMenu,
    MusicComment,
    PlayDetailQueue,
    LyricSourcePanel,
    CoverSourcePanel,
  },
  setup() {
    const { canOpenAlbum, toAlbum } = useAlbumLink()
    const visibled = ref(false)
    const bgVisibled = ref(false)
    let bgRevealRaf = null
    const commentMounted = ref(false)
    const queueMounted = ref(false)
    const isCoverPlaying = ref(isPlay.value)
    let coverPauseTimer = null
    watch(isPlay, playing => {
      if (playing) {
        if (coverPauseTimer) {
          clearTimeout(coverPauseTimer)
          coverPauseTimer = null
        }
        isCoverPlaying.value = true
        return
      }
      if (coverPauseTimer) clearTimeout(coverPauseTimer)
      coverPauseTimer = setTimeout(() => {
        coverPauseTimer = null
        isCoverPlaying.value = false
      }, 180)
    })
    const modePillBarRef = ref(null)
    const primaryPlayView = ref(loadSavedPrimaryView())
    const activeView = ref(primaryPlayView.value)
    const isPrimaryView = computed(() => activeView.value === 'cover' || activeView.value === 'vinyl')
    const {
      pillVisible: modePillVisible,
      pillAnimate: modePillAnimate,
      pillStyle: modePillStyle,
    } = useSlidingIndicator(modePillBarRef, () => activeView.value, {
      mode: 'pill',
    })
    const lyricRenderMode = ref('amll')
    const amllUntimedLines = ref([])
    const amllTimedFailed = ref(false)
    const resetAmllFallbackState = () => {
      amllUntimedLines.value = []
      amllTimedFailed.value = false
    }
    const backgroundReady = ref(false)
    const backgroundFailed = ref(false)
    const coverSource = ref(musicInfo.pic)
    const { tone: coverTone } = useCoverTone(() => coverSource.value ?? musicInfo.pic ?? '')
    const showFallbackBg = computed(() => !bgVisibled.value || !coverSource.value || backgroundFailed.value || !backgroundReady.value)
    const coverOverride = computed(() => {
      if (!playMusicInfo.musicInfo) return null
      return getCoverOverride(playMusicInfo.musicInfo)
    })
    const activeCoverPic = computed(() => {
      const staticUrl = coverOverride.value?.staticUrl
      if (staticUrl) return staticUrl
      if (coverSource.value) return coverSource.value
      return musicInfo.pic ? musicInfo.pic : ''
    })

    const detailThemeVars = computed(() => {
      const tone = coverTone.value
      const dominant = tone.dominant || 'rgb(42, 42, 48)'
      const deep = tone.deep || 'rgb(18, 18, 22)'
      return {
        '--pd-bg': deep,
        '--pd-dominant': dominant,
        '--pd-glow': dominant,
        '--pd-bg-canvas': `radial-gradient(circle at 24% 30%, color-mix(in srgb, ${dominant} 48%, #0a0a0d) 0%, color-mix(in srgb, ${deep} 78%, #07070a) 52%, #070709 100%)`,
        '--pd-dock-pill': `color-mix(in srgb, ${deep} 54%, rgba(255, 255, 255, 0.14))`,
        '--pd-dock-pill-hover': `color-mix(in srgb, ${deep} 40%, rgba(255, 255, 255, 0.22))`,
        '--pd-dock-border': 'transparent',
        '--play-detail-bg': `color-mix(in srgb, ${deep} 84%, #08080a)`,
        '--play-detail-accent': `color-mix(in srgb, ${dominant} 28%, #ffffff)`,
        '--play-detail-accent-strong': '#ffffff',
        '--ym-floating': `color-mix(in srgb, ${deep} 54%, rgba(255, 255, 255, 0.14))`,
        '--ym-surface': `color-mix(in srgb, ${deep} 40%, rgba(255, 255, 255, 0.20))`,
        '--ym-raised': `color-mix(in srgb, ${deep} 40%, rgba(255, 255, 255, 0.20))`,
        '--ym-line': 'rgba(255, 255, 255, 0.14)',
        '--ym-ink': '#ffffff',
        '--ym-muted': 'rgba(255, 255, 255, 0.7)',
        '--ym-accent-ink': '#101014',
        '--color-primary': '#ffffff',
      }
    })

    const fallbackBgStyle = computed(() => ({
      background: 'var(--pd-bg-canvas)',
    }))

    const blurPointerActivatedTarget = event => {
      if (!event) return
      // Pointer clicks leave focus on toolbar buttons; keep focus only for keyboard activation (detail === 0 & empty pointerType).
      const isPointer = event.detail > 0 || Boolean(event.pointerType)
      if (!isPointer) return
      event.currentTarget?.blur?.()
    }

    const switchView = (nextId, event) => {
      blurPointerActivatedTarget(event)
      if (nextId === 'cover' || nextId === 'vinyl') {
        primaryPlayView.value = nextId
        try { localStorage.setItem(PRIMARY_VIEW_STORAGE_KEY, nextId) } catch {}
        activeView.value = nextId
        if (isShowPlayComment.value) setShowPlayComment(false)
        return
      }
      if (nextId === 'comments') {
        commentMounted.value = true
        activeView.value = 'comments'
        if (!isShowPlayComment.value) setShowPlayComment(true)
        return
      }
      if (nextId === 'queue') {
        queueMounted.value = true
        activeView.value = 'queue'
        if (isShowPlayComment.value) setShowPlayComment(false)
        if (isShowPlayList.value) setShowPlayList(false)
      }
    }

    const returnToPrimaryView = () => {
      switchView(primaryPlayView.value)
    }

    const handleToggleQueue = () => {
      if (activeView.value === 'queue') {
        returnToPrimaryView()
      } else {
        switchView('queue')
      }
    }

    const hasAmllTimedLyric = computed(() => {
      if (musicInfo.ttml?.trim()) {
        return Boolean(musicInfo.ttml.match(ttmlWordTimingRx) ?? musicInfo.ttml.match(ttmlLineTimingRx))
      }
      const lrc = (appSetting['player.isPlayLxlrc'] && musicInfo.lxlrc) ? musicInfo.lxlrc : (musicInfo.lrc ?? musicInfo.lxlrc)
      if (!lrc) return false
      timestampRx.lastIndex = 0
      let first = null
      let last = null
      let count = 0
      let match
      while ((match = timestampRx.exec(lrc)) !== null) {
        count++
        const parsed = parseTimestamp(match[1])
        if (first == null) first = parsed
        last = parsed
      }
      if (count < 2 || first == null || last == null || last - first <= 1000) return false
      const cleaned = lrc.replace(timestampRx, '')
      let lineStart = 0
      while (lineStart < cleaned.length) {
        let lineEnd = cleaned.indexOf('\n', lineStart)
        if (lineEnd === -1) lineEnd = cleaned.length
        const line = cleaned.slice(lineStart, lineEnd).trim()
        lineStart = lineEnd + 1
        if (line && !isPureMusicLine(line)) return true
      }
      return false
    })
    const hadAmllTimedLyric = ref(false)
    watch([hasAmllTimedLyric, isLyricLoading, visibled], ([hasTimed, loading, isVisible]) => {
      if (!isVisible) {
        hadAmllTimedLyric.value = false
        return
      }
      if (hasTimed) {
        hadAmllTimedLyric.value = true
      } else if (!loading) {
        hadAmllTimedLyric.value = false
      }
    }, { immediate: true })
    const showAmllLyricPlayer = computed(() => {
      if (amllUntimedLines.value.length || amllTimedFailed.value) return false
      return hasAmllTimedLyric.value || (isLyricLoading.value && hadAmllTimedLyric.value)
    })
    const untimedLyricLines = computed(() => {
      if (amllUntimedLines.value.length) return amllUntimedLines.value
      if (hasAmllTimedLyric.value) return []
      const raw = musicInfo.lrc ?? musicInfo.lxlrc
      if (!raw) return []
      const metadataTagAllRxp = /\[[a-zA-Z_]+:[^\]]*\]/g
      const timestampRxp = /\[\d{1,3}(?::\d{1,3}){1,2}(?:[.,]\d{1,3})?\]/g
      const wordRxp = /<(-?\d+),(-?\d+)(?:,-?\d+)?>/g

      const lines = raw
        .split(/\r\n|\n|\r/)
        .map(line => line.trim())
        .filter(line => line.length > 0)
        .map(line => line.replace(metadataTagAllRxp, '').replace(timestampRxp, '').replace(wordRxp, '').trim())
        .filter(line => line.length > 0 && line !== '//' && !isPureMusicLine(line))

      return lines
    })
    const hasUntimedLyric = computed(() => untimedLyricLines.value.length > 0)
    const lyricFontSize = computed(() => {
      let size = appSetting['playDetail.style.fontSize'] / 100 * PLAY_DETAIL_LYRIC_SCALE
      if (isFullscreen.value) size *= PLAY_DETAIL_FULLSCREEN_LYRIC_SCALE
      return size
    })
    const lyricFontPresentation = useLyricFontPresentation(appSetting)
    const lyricFontWeight = computed(() => lyricFontPresentation.value.fontWeight)
    const lyricFontFamily = computed(() => lyricFontPresentation.value.fontFamily)
    const hasAmllLyric = computed(() => Boolean(
      Boolean(musicInfo.ttml?.trim()) || Boolean(musicInfo.lrc?.length) || Boolean(musicInfo.lxlrc?.length),
    ))
    const hasLegacyLyric = computed(() => Boolean(musicInfo.lrc?.length) || Boolean(musicInfo.lxlrc?.length))
    const canOpenCurrentAlbum = computed(() => {
      const currentMusicInfo = playMusicInfo.musicInfo
      return !!currentMusicInfo && canOpenAlbum(currentMusicInfo)
    })

    const lyricMenuVisible = ref(false)
    const lyricMenuXY = reactive({
      x: 0,
      y: 0,
    })
    const lyricInfo = reactive({
      lyric: '',
      tlyric: '',
      rlyric: '',
      lxlyric: '',
      ttml: '',
      rawlyric: '',
      provider: 'legacy',
      musicInfo: null,
    })

    const hide = () => {
      setShowPlayerDetail(false)
    }
    const handleAlbumLink = () => {
      const currentMusicInfo = playMusicInfo.musicInfo
      if (!currentMusicInfo || !canOpenAlbum(currentMusicInfo)) return
      hide()
      toAlbum(currentMusicInfo)
    }

    const handleKeyDown = event => {
      if (event.key !== 'Escape' || !isShowPlayerDetail.value) return
      if (lyricMenuVisible.value) {
        lyricMenuVisible.value = false
        return
      }
      if (isShowSourceModal.value) {
        closeSourceModal()
        return
      }
      if (document.getElementById('root')?.classList.contains('show-modal')) return
      if (isShowPlayList.value) return
      if (!isPrimaryView.value) {
        returnToPrimaryView()
        return
      }
      hide()
    }

    const offsetToastVisible = ref(false)
    const offsetToastText = ref('')
    let offsetToastTimer = null
    let offsetSaveTimer = null

    const cancelOffsetSave = () => {
      if (offsetSaveTimer) clearTimeout(offsetSaveTimer)
      offsetSaveTimer = null
    }

    const saveLyricDebounce = (currentMusicInfo, nextOffset) => {
      cancelOffsetSave()
      if (!currentMusicInfo) return
      const rawMusicInfo = 'progress' in currentMusicInfo ? currentMusicInfo.metadata.musicInfo : currentMusicInfo
      const targetMusicInfo = { ...rawMusicInfo }
      const source = {
        lrc: musicInfo.lrc,
        tlrc: musicInfo.tlrc,
        rlrc: musicInfo.rlrc,
        lxlrc: musicInfo.lxlrc,
        ttml: musicInfo.ttml,
        provider: musicInfo.lyricProvider ?? 'legacy',
      }
      offsetSaveTimer = setTimeout(() => {
        offsetSaveTimer = null
        saveLyricOffset(targetMusicInfo, source, nextOffset)
      }, 600)
    }

    watch(() => musicInfo.id, cancelOffsetSave, { flush: 'sync' })

    const formatOffsetSeconds = offsetMs => {
      const roundedSec = Math.round(offsetMs / 100) / 10
      const formatted = Math.abs(roundedSec).toFixed(1)
      if (roundedSec > 0) return `+${formatted}s`
      if (roundedSec < 0) return `-${formatted}s`
      return '0.0s'
    }

    const showOffsetToast = text => {
      offsetToastText.value = text
      offsetToastVisible.value = true
      if (offsetToastTimer) clearTimeout(offsetToastTimer)
      offsetToastTimer = setTimeout(() => {
        offsetToastVisible.value = false
      }, 1600)
    }

    const handleAdjustOffset = (step, event) => {
      blurPointerActivatedTarget(event)
      const currentTotal = lyric.offset + lyric.tempOffset
      const nextTotal = Math.round(currentTotal + step)
      setLyricOffset(nextTotal)
      showOffsetToast(window.i18n.t('player__lyric_offset_tip', { time: formatOffsetSeconds(nextTotal) }))
      saveLyricDebounce(playMusicInfo.musicInfo, nextTotal)
    }

    const isShowLyricTranslation = computed(() => appSetting['player.isShowLyricTranslation'])

    const handleToggleTranslation = event => {
      blurPointerActivatedTarget(event)
      const next = !appSetting['player.isShowLyricTranslation']
      updateSetting({ 'player.isShowLyricTranslation': next })
      showOffsetToast(next ? window.i18n.t('player__translation_show') : window.i18n.t('player__translation_hide'))
    }

    onMounted(() => {
      window.addEventListener('keydown', handleKeyDown)
    })

    onBeforeUnmount(() => {
      cancelOffsetSave()
      unregisterAutoHideMounse()
      isPlayerDetailCovered.value = false
      window.removeEventListener('keydown', handleKeyDown)
      if (offsetToastTimer) clearTimeout(offsetToastTimer)
      if (bgRevealRaf) {
        cancelAnimationFrame(bgRevealRaf)
        bgRevealRaf = null
      }
    })

    const hideComment = () => {
      setShowPlayComment(false)
    }

    const handleAfterEnter = () => {
      if (!isShowPlayerDetail.value) return
      cancelIdleCacheTrim()
      if (isFullscreen.value) registerAutoHideMounse()

      coverSource.value = musicInfo.pic
      lyricRenderMode.value = 'amll'
      resetAmllFallbackState()
      backgroundReady.value = false
      backgroundFailed.value = false
      visibled.value = true
      isPlayerDetailCovered.value = true
      if (bgRevealRaf) cancelAnimationFrame(bgRevealRaf)
      bgRevealRaf = requestAnimationFrame(() => {
        bgRevealRaf = null
        if (visibled.value && isShowPlayerDetail.value) bgVisibled.value = true
      })
    }

    const handleBeforeLeave = () => {
      isPlayerDetailCovered.value = false
      if (bgRevealRaf) {
        cancelAnimationFrame(bgRevealRaf)
        bgRevealRaf = null
      }
    }

    const handleAfterLeave = () => {
      cancelDeckAnimations()
      if (coverPauseTimer) {
        clearTimeout(coverPauseTimer)
        coverPauseTimer = null
      }
      isCoverPlaying.value = isPlay.value
      isPlayerDetailCovered.value = false
      hideComment()
      activeView.value = primaryPlayView.value
      visibled.value = false
      bgVisibled.value = false
      if (bgRevealRaf) {
        cancelAnimationFrame(bgRevealRaf)
        bgRevealRaf = null
      }
      commentMounted.value = false
      queueMounted.value = false
      coverSource.value = ''
      lyricRenderMode.value = 'amll'
      resetAmllFallbackState()
      backgroundReady.value = false
      backgroundFailed.value = false
      lyricMenuVisible.value = false
      offsetToastVisible.value = false
      if (offsetToastTimer) clearTimeout(offsetToastTimer)

      unregisterAutoHideMounse()
      requestIdleCacheTrim()
    }

    const handleAmllUntimed = lines => {
      amllTimedFailed.value = false
      amllUntimedLines.value = Array.isArray(lines) ? lines : []
    }

    const handleAmllError = error => {
      console.warn('[PlayDetail] AMLL lyric failed, falling back to legacy player', error)
      amllUntimedLines.value = []
      amllTimedFailed.value = true
      lyricRenderMode.value = hasLegacyLyric.value ? 'legacy' : 'amll'
    }

    const handleBackgroundReady = ready => {
      backgroundReady.value = Boolean(ready)
    }

    const handleBackgroundError = error => {
      console.warn('[PlayDetail] AMLL background failed, keeping static background', error)
      backgroundReady.value = false
      backgroundFailed.value = true
    }

    const handleAmllSeek = time => {
      window.app_event.setProgress(time)
      if (!isPlay.value) play()
    }

    const updateLyricInfo = () => {
      const totalOffset = lyric.offset + lyric.tempOffset
      let lrc = musicInfo.lrc
      let tlrc = musicInfo.tlrc
      let rlrc = musicInfo.rlrc
      let lxlrc = musicInfo.lxlrc
      if (totalOffset !== lyric.offset) {
        if (lrc) {
          if (offsetTagRxp.test(lrc)) lrc = lrc.replace(offsetTagAllRxp, `$1[offset:${totalOffset}]`)
          else lrc = `[offset:${totalOffset}]\n` + lrc
        }
        if (tlrc) {
          if (offsetTagRxp.test(tlrc)) tlrc = tlrc.replace(offsetTagAllRxp, `$1[offset:${totalOffset}]`)
          else tlrc = `[offset:${totalOffset}]\n` + tlrc
        }
        if (rlrc) {
          if (offsetTagRxp.test(rlrc)) rlrc = rlrc.replace(offsetTagAllRxp, `$1[offset:${totalOffset}]`)
          else rlrc = `[offset:${totalOffset}]\n` + rlrc
        }
        if (lxlrc) {
          if (offsetTagRxp.test(lxlrc)) lxlrc = lxlrc.replace(offsetTagAllRxp, `$1[offset:${totalOffset}]`)
          else lxlrc = `[offset:${totalOffset}]\n` + lxlrc
        }
      }
      lyricInfo.lyric = lrc
      lyricInfo.tlyric = tlrc
      lyricInfo.rlyric = rlrc
      lyricInfo.lxlyric = lxlrc
      lyricInfo.ttml = musicInfo.ttml
      lyricInfo.rawlyric = musicInfo.rawlrc ?? musicInfo.lrc
      lyricInfo.provider = musicInfo.lyricProvider ?? 'legacy'
      lyricInfo.musicInfo = playMusicInfo.musicInfo
    }

    const handleShowLyricMenu = event => {
      updateLyricInfo()
      lyricMenuXY.x = event.pageX
      lyricMenuXY.y = event.pageY
      if (lyricMenuVisible.value) return
      void nextTick(() => {
        lyricMenuVisible.value = true
      })
    }

    const handleUpdateLyric = ({ lyric: newLyric, tlyric, rlyric, lxlyric, ttml = musicInfo.ttml, offset }) => {
      setMusicInfo({
        lrc: newLyric,
        tlrc: tlyric,
        rlrc: rlyric,
        lxlrc: lxlyric,
        ttml,
      })
      setLyricOffset(offset)
    }

    watch(isFullscreen, isFullscreen => {
      (isFullscreen ? registerAutoHideMounse : unregisterAutoHideMounse)()
    })

    watch(isShowPlayComment, show => {
      if (show) {
        commentMounted.value = true
        activeView.value = 'comments'
      } else if (activeView.value === 'comments') {
        activeView.value = primaryPlayView.value
      }
    }, { immediate: true })

    const isTrackEntering = ref(false)
    const coverFrameRef = ref(null)
    const coverPlayScaleRef = ref(null)
    const deckGhostRef = ref(null)
    const deckGhostPic = ref(activeCoverPic.value || null)
    const deckGhostActive = ref(false)
    const deckGhostOnTop = ref(true)
    const deckGhostScale = ref('1')
    const deckGhostStyle = computed(() => ({ transform: `scale(${deckGhostScale.value})` }))
    let lastDisplayedCoverPic = activeCoverPic.value || ''
    let trackEnterTimer = null
    let trackEnterRaf = 0
    let deckGhostTimer = null
    let deckGhostAnim = null
    let deckAnimToken = 0
    let deckAnimations = []
    const deckTransformRxp = /^matrix(?:3d)?\(([^)]+)\)$/

    watch(activeCoverPic, pic => {
      if (!deckGhostActive.value) deckGhostPic.value = pic || null
      lastDisplayedCoverPic = pic || ''
    }, { flush: 'post' })

    const getCurrentScale = (el, fallback) => {
      if (!el) return fallback
      let transform
      try {
        transform = window.getComputedStyle(el).transform
      } catch (_) {
        return fallback
      }
      const match = transform ? deckTransformRxp.exec(transform) : null
      if (!match) return fallback
      const values = match[1].split(',').map(value => Number.parseFloat(value))
      const a = values[0]
      const b = values[1]
      if (!Number.isFinite(a) || !Number.isFinite(b)) return fallback
      const scale = Math.hypot(a, b)
      return Number.isFinite(scale) && scale > 0 ? scale : fallback
    }

    const cancelDeckAnimations = () => {
      deckAnimToken++
      for (const anim of deckAnimations) anim.cancel()
      deckAnimations = []
      if (deckGhostAnim) {
        deckGhostAnim.cancel()
        deckGhostAnim = null
      }
      if (deckGhostTimer) {
        clearTimeout(deckGhostTimer)
        deckGhostTimer = null
      }
      deckGhostActive.value = false
    }

    const finishDeckGhost = token => {
      if (token !== deckAnimToken) return
      if (deckGhostAnim) {
        deckGhostAnim.cancel()
        deckGhostAnim = null
      }
      if (deckGhostTimer) {
        clearTimeout(deckGhostTimer)
        deckGhostTimer = null
      }
      deckGhostActive.value = false
      deckGhostPic.value = activeCoverPic.value || null
    }

    const easeInOutQuad = t => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2)
    const easeOutCubic = t => 1 - Math.pow(1 - t, 3)
    const easeInQuad = t => t * t
    const easeOutQuad = t => 1 - (1 - t) * (1 - t)

    const triggerDeckCoverSwitch = (prevPic) => {
      cancelDeckAnimations()
      if (!isMotionEnabled() || activeView.value === 'vinyl') return
      const token = deckAnimToken
      const dir = lastTrackSwitchDir.value === 'prev' ? 'prev' : 'next'
      const ghostScale = getCurrentScale(coverPlayScaleRef.value, isCoverPlaying.value ? 1 : 0.94)
      const ghostScaleValue = ghostScale.toFixed(4)
      const isNext = dir === 'next'
      deckGhostScale.value = ghostScaleValue
      deckGhostOnTop.value = isNext
      deckGhostPic.value = prevPic || null
      deckGhostActive.value = Boolean(prevPic)

      const steps = 24

      deckGhostTimer = setTimeout(() => {
        finishDeckGhost(token)
      }, isNext ? 440 : 460)

      void nextTick(() => {
        if (token !== deckAnimToken) return
        const frameEl = coverFrameRef.value
        const ghostEl = deckGhostRef.value

        if (isNext) {
          if (frameEl) {
            const inKeyframes = []
            for (let i = 0; i <= steps; i++) {
              const w = i / steps
              const s = 0.88 + 0.12 * evaluateSpringCurve(0.12, w)
              const opacity = easeOutQuad(Math.min(1, w / 0.35))
              inKeyframes.push({
                transform: `scale(${s.toFixed(4)})`,
                opacity: Number(opacity.toFixed(4)),
                offset: w,
              })
            }
            const inAnim = animateElement(frameEl, inKeyframes, {
              duration: 460,
              delay: 180,
              easing: 'linear',
              fill: 'backwards',
            })
            if (inAnim) deckAnimations.push(inAnim)
          }
        } else if (frameEl) {
          const inKeyframes = []
          for (let i = 0; i <= steps; i++) {
            const v = i / steps
            const t = easeOutCubic(v)
            const inv = 1 - t
            const tx = (35 * inv).toFixed(3)
            const ty = (70 * inv).toFixed(3)
            const rot = (14 * inv).toFixed(3)
            const opacity = easeOutQuad(Math.min(1, v / 0.25))
            inKeyframes.push({
              transform: `translate3d(${tx}%, ${ty}%, 0) rotate(${rot}deg) scale(1)`,
              opacity: Number(opacity.toFixed(4)),
              offset: v,
            })
          }
          const inAnim = animateElement(frameEl, inKeyframes, {
            duration: 500,
            easing: 'linear',
          })
          if (inAnim) deckAnimations.push(inAnim)
        }

        if (!ghostEl) return
        const outKeyframes = []
        if (isNext) {
          for (let i = 0; i <= steps; i++) {
            const v = i / steps
            const p = easeInOutQuad(v)
            const tx = (35 * p).toFixed(3)
            const ty = (70 * p).toFixed(3)
            const rot = (14 * p).toFixed(3)
            const opacity = 1 - Math.min(1, Math.max(0, (p - 0.3) / 0.6))
            outKeyframes.push({
              transform: `translate3d(${tx}%, ${ty}%, 0) rotate(${rot}deg) scale(${ghostScaleValue})`,
              opacity: Number(opacity.toFixed(4)),
              offset: v,
            })
          }
        } else {
          for (let i = 0; i <= steps; i++) {
            const v = i / steps
            const w = easeInQuad(Math.min(1, Math.max(0, (v - 0.1) / 0.55)))
            const s = ghostScale * (1 - 0.12 * w)
            const opacity = 1 - w
            outKeyframes.push({
              transform: `scale(${s.toFixed(4)})`,
              opacity: Number(opacity.toFixed(4)),
              offset: v,
            })
          }
        }
        const outAnim = animateElement(ghostEl, outKeyframes, {
          duration: isNext ? 400 : 420,
          easing: 'linear',
          fill: 'forwards',
        })
        if (outAnim) {
          deckGhostAnim = outAnim
          outAnim.onfinish = () => {
            finishDeckGhost(token)
          }
        }
      })
    }

    const triggerTrackTransition = (prevPic) => {
      if (trackEnterTimer) clearTimeout(trackEnterTimer)
      if (trackEnterRaf) cancelAnimationFrame(trackEnterRaf)
      isTrackEntering.value = false
      triggerDeckCoverSwitch(prevPic)
      trackEnterRaf = requestAnimationFrame(() => {
        trackEnterRaf = 0
        isTrackEntering.value = true
        trackEnterTimer = setTimeout(() => {
          isTrackEntering.value = false
          trackEnterTimer = null
        }, 160)
      })
    }

    onBeforeUnmount(() => {
      cancelDeckAnimations()
      if (trackEnterTimer) clearTimeout(trackEnterTimer)
      if (trackEnterRaf) cancelAnimationFrame(trackEnterRaf)
      if (coverPauseTimer) clearTimeout(coverPauseTimer)
    })

    watch(() => [musicInfo.id, musicInfo.pic], ([id, pic], previous) => {
      const prevPic = lastDisplayedCoverPic || (previous?.[1] ?? '')
      backgroundFailed.value = false
      offsetToastVisible.value = false
      if (offsetToastTimer) clearTimeout(offsetToastTimer)
      if (id != previous?.[0] || pic != previous?.[1]) coverSource.value = pic
      if (id == previous?.[0]) return
      if (previous?.[0] && visibled.value) triggerTrackTransition(prevPic)
      lyricRenderMode.value = 'amll'
      resetAmllFallbackState()
      lyricMenuVisible.value = false
    })

    watch(() => [musicInfo.lrc, musicInfo.lxlrc, musicInfo.ttml], (value, previous) => {
      if (value.some((item, index) => item != previous?.[index])) {
        lyricRenderMode.value = 'amll'
        resetAmllFallbackState()
      }
    })


    return {
      appSetting,
      playMusicInfo,
      isShowPlayerDetail,
      isShowPlayComment,
      musicInfo,
      isPlay,
      coverFrameRef,
      coverPlayScaleRef,
      deckGhostRef,
      deckGhostPic,
      deckGhostActive,
      deckGhostOnTop,
      deckGhostStyle,
      isLyricLoading,
      playProgress,
      playbackRate,
      lyric,
      lyricFontSize,
      lyricFontWeight,
      lyricFontFamily,
      canOpenCurrentAlbum,
      hasAmllLyric,
      hasLegacyLyric,
      lyricRenderMode,
      showFallbackBg,
      backgroundFailed,
      coverSource,
      coverOverride,
      detailThemeVars,
      fallbackBgStyle,
      viewTabs,
      modePillBarRef,
      modePillVisible,
      modePillAnimate,
      modePillStyle,
      activeView,
      isPrimaryView,
      switchView,
      returnToPrimaryView,
      handleToggleQueue,
      hasAmllTimedLyric,
      showAmllLyricPlayer,
      hasUntimedLyric,
      untimedLyricLines,
      lyricMenuVisible,
      lyricMenuXY,
      lyricInfo,
      hide,
      handleAlbumLink,
      hideComment,
      handleAfterEnter,
      handleBeforeLeave,
      handleAfterLeave,
      handleAmllError,
      handleAmllUntimed,
      handleBackgroundReady,
      handleBackgroundError,
      handleAmllSeek,
      handleShowLyricMenu,
      handleUpdateLyric,
      visibled,
      bgVisibled,
      isFullscreen,
      fullscreenExit() {
        void setFullScreen(false).then((fullscreen) => {
          isFullscreen.value = fullscreen
        })
      },
      min() {
        minWindow()
      },
      max() {
        maxWindow()
      },
      close() {
        closeWindow()
      },
      isShowSourceModal,
      sourceModalPage,
      openLyricSourceModal,
      openCoverSourceModal,
      closeSourceModal,
      offsetToastVisible,
      offsetToastText,
      handleAdjustOffset,
      isShowLyricTranslation,
      handleToggleTranslation,
      isTrackEntering,
      isCoverPlaying,
      commentMounted,
      queueMounted,
    }
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  --play-detail-bg: #101014;
  --play-detail-surface: rgba(16, 16, 20, 0.88);
  --play-detail-surface-soft: rgba(16, 16, 20, 0.72);
  --play-detail-text: #ffffff;
  --play-detail-text-muted: rgba(255, 255, 255, 0.74);
  --play-detail-text-faint: rgba(255, 255, 255, 0.52);
  --play-detail-accent: #ffffff;
  --play-detail-accent-strong: #ffffff;
  --color-app-background: var(--play-detail-bg);
  --color-content-background: var(--play-detail-bg);
  --color-content-background-alpha-600: var(--play-detail-surface);
  --color-main-background: var(--play-detail-surface);
  --color-font: var(--play-detail-text);
  --color-font-label: var(--play-detail-text-muted);
  --color-button-font: #101014;
  display: flex;
  flex-flow: column nowrap;
  position: fixed;
  inset: 0;
  width: auto;
  height: auto;
  background-color: var(--play-detail-bg);
  z-index: 10;
  overflow: hidden;
  border-radius: 0;
  color: var(--play-detail-text);
  -webkit-app-region: no-drag;
  contain: strict;
  isolation: isolate;
  box-sizing: border-box;

  * {
    box-sizing: border-box;
  }
}

:global(html.transparent:not(.windowMaximized):not(.fullscreen)) :local(.container) {
  border-radius: @radius-border;
}

.bg {
  position: absolute;
  inset: 0;
  background-color: var(--play-detail-bg);
  opacity: 1;
  z-index: 0;
  pointer-events: none;
  overflow: hidden;
  transition: opacity 0.45s ease;
}

.backgroundScrim {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
  background:
    linear-gradient(180deg, rgba(6, 7, 10, 0.22) 0%, rgba(6, 7, 10, 0.05) 38%, rgba(6, 7, 10, 0.36) 100%),
    linear-gradient(90deg, rgba(6, 7, 10, 0.18) 0%, rgba(6, 7, 10, 0.04) 48%, rgba(6, 7, 10, 0.22) 100%);
}

.headerLayer {
  position: relative;
  flex: 0 0 @height-toolbar;
  width: 100%;
  height: @height-toolbar;
  z-index: 6;
  contain: layout style;

  &:hover .modePillBar,
  &:has(:focus-visible) .modePillBar {
    opacity: 1;
    pointer-events: auto;
    transform: translate3d(0, 0, 0);
    transition:
      opacity 200ms cubic-bezier(0.22, 1, 0.36, 1),
      transform 260ms cubic-bezier(0.22, 1, 0.36, 1);
  }
}

.windowBtnsLayer {
  position: relative;
  width: 100%;
  height: 100%;
  z-index: 1;
}

.modePillStage {
  position: absolute;
  inset: 0;
  z-index: 4;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.detailEnterActive {
  .mixin-motion-crisp();
  contain: layout paint style;
  will-change: transform;
  transition: transform var(--motion-dur-sheet-in) var(--motion-spring-04);
}

.detailLeaveActive {
  .mixin-motion-crisp();
  contain: layout paint style;
  will-change: transform;
  transition: transform var(--motion-dur-sheet-out) var(--motion-ease-in-cubic);
}

.detailEnterFrom {
  transform: translate3d(0, 100%, 0);
}

.detailLeaveTo {
  transform: translate3d(0, 100%, 0);
}

.modePillBar {
  position: relative;
  isolation: isolate;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  opacity: 0;
  pointer-events: none;
  transform: translate3d(0, -7px, 0);
  will-change: opacity, transform;
  backface-visibility: hidden;
  transition:
    opacity 160ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 200ms cubic-bezier(0.4, 0, 1, 1);
}

.modeSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  height: 33px;
  border-radius: 999px;
  background: #ffffff;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
  pointer-events: none;
  z-index: 1;
  transition: none;
  .mixin-motion-crisp();

  &.modePillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.modePill {
  position: relative;
  z-index: auto;
  height: 33px;
  padding: 0 17px;
  border-radius: 999px;
  border: none;
  background: transparent;
  color: rgba(255, 255, 255, 0.82);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  outline: none;
  white-space: nowrap;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &::before {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: 999px;
    background: var(--pd-dock-pill, rgba(255, 255, 255, 0.12));
    z-index: 0;
    pointer-events: none;
    transition: background-color 160ms ease;
  }

  &:hover {
    color: #ffffff;

    &::before {
      background: var(--pd-dock-pill-hover, rgba(255, 255, 255, 0.2));
    }
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px rgba(255, 255, 255, 0.45);
  }

  &.modePillActive {
    color: #101014;

    &:hover {
      color: #101014;
    }

    &:focus-visible {
      box-shadow: 0 0 0 2px rgba(255, 255, 255, 0.55);
    }
  }
}

.modePillText {
  position: relative;
  z-index: 2;
}

.main {
  flex: auto;
  min-height: 0;
  overflow: visible;
  display: grid;
  grid-template-columns: minmax(280px, 0.86fr) minmax(360px, 1.14fr);
  grid-template-rows: minmax(0, 1fr);
  gap: clamp(24px, 4.5vw, 72px);
  margin: 0 clamp(20px, 4.5vw, 72px);
  padding: 0 clamp(4px, 1.5vw, 20px);
  position: relative;
  z-index: 3;

  &.mainShowcase {
    grid-template-columns: minmax(360px, 1.18fr) minmax(260px, 0.82fr);
    max-width: 1240px;
    width: calc(100% - clamp(40px, 9vw, 144px));
    margin: 0 auto;
    padding: 8px 0 12px;
  }
}

.left {
  display: flex;
  flex-flow: column nowrap;
  align-items: center;
  justify-content: center;
  min-width: 0;
  min-height: 0;
  padding: 6px 0 12px;
  overflow: visible;
}

.info {
  display: flex;
  flex-flow: column nowrap;
  justify-content: flex-start;
  width: min(100%, 400px);
  min-height: 0;
}

.artShowcase {
  position: relative;
  width: min(100%, 56vh, 420px);
  aspect-ratio: 1;
  margin: 0 auto;
  display: flex;
  align-items: center;
  justify-content: center;
}

.artGlow {
  position: absolute;
  inset: -12%;
  border-radius: 50%;
  background: radial-gradient(circle, var(--pd-glow, rgba(255, 255, 255, 0.18)) 0%, transparent 64%);
  opacity: 0.22;
  pointer-events: none;
  z-index: 0;
}

.coverStage {
  position: relative;
  z-index: 2;
  width: 100%;
  height: 100%;

  &:hover .artHoverPill {
    opacity: 1;
  }
}

.coverPlayScale {
  width: 100%;
  height: 100%;
  transform: scale(0.94);
  .mixin-motion-crisp();
  transition: transform var(--motion-dur-cover-scale) var(--motion-spring-15);

  &.coverPlaying {
    transform: scale(1);
  }
}

.coverFrame {
  position: relative;
  width: 100%;
  height: 100%;
  border-radius: 18px;
  overflow: hidden;
  cursor: pointer;
  box-shadow: 0 18px 44px -8px rgba(0, 0, 0, 0.4), 0 6px 16px rgba(0, 0, 0, 0.2), 0 0 0 1px rgba(255, 255, 255, 0.1);
  .mixin-motion-crisp();
  will-change: transform, opacity;
}

.deckGhostCover {
  position: absolute;
  inset: 0;
  border-radius: 18px;
  overflow: hidden;
  pointer-events: none;
  box-shadow: 0 18px 46px -8px rgba(0, 0, 0, 0.42), 0 6px 16px rgba(0, 0, 0, 0.2);
  .mixin-motion-crisp();
  will-change: transform, opacity;

  &.deckGhostIdle {
    visibility: hidden;
    opacity: 0;
    z-index: 0;
    pointer-events: none;
    transform: translate3d(0, 0, 0);
  }

  &.deckGhostTop {
    visibility: visible;
    z-index: 4;
  }

  &.deckGhostUnder {
    visibility: visible;
    z-index: 1;
  }
}

.deckGhostImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.coverMedia {
  width: 100%;
  height: 100%;
}

.artHoverPill {
  position: absolute;
  right: 12px;
  bottom: 12px;
  z-index: 3;
  height: 28px;
  padding: 0 10px;
  border-radius: 999px;
  border: none;
  background: rgba(14, 14, 18, 0.72);
  color: #ffffff;
  font-size: 11.5px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  opacity: 0;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out), background-color var(--motion-dur-quick) var(--motion-ease-out);

  &:focus-visible {
    opacity: 1;
  }

  &:hover {
    background: rgba(14, 14, 18, 0.9);
  }
}

.vinylStage {
  position: relative;
  z-index: 1;
  width: 96%;
  height: 96%;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
}

.vinylDisc {
  position: relative;
  width: 94%;
  height: 94%;
  aspect-ratio: 1;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 18px 44px -8px rgba(0, 0, 0, 0.48), 0 0 0 2px rgba(255, 255, 255, 0.08);
  background:
    radial-gradient(circle at center, rgba(255, 255, 255, 0.04) 0%, transparent 50%),
    repeating-radial-gradient(circle at center, #18181d 0px, #18181d 2px, #0e0e11 3.2px, #212128 4.4px);
  animation: ymVinylSpin 24s linear infinite;
  animation-play-state: paused;
  will-change: transform;

  &.vinylSpinning {
    animation-play-state: running;
  }
}

.vinylGrooves {
  position: absolute;
  inset: 14px;
  border-radius: 50%;
  border: 1px solid rgba(255, 255, 255, 0.06);
  pointer-events: none;
}

.vinylLabel {
  position: relative;
  width: 56%;
  height: 56%;
  border-radius: 50%;
  overflow: hidden;
  border: 3px solid #141418;
  box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.16), 0 8px 24px rgba(0, 0, 0, 0.45);
}

.vinylCoverMedia {
  width: 100%;
  height: 100%;
  border-radius: 50%;
}

.vinylSpindle {
  position: absolute;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: radial-gradient(circle, #111114 0%, #111114 45%, rgba(255, 255, 255, 0.42) 65%, #2b2b32 100%);
  border: 1px solid rgba(255, 255, 255, 0.25);
  z-index: 3;
  pointer-events: none;
}

.vinylSheen {
  position: absolute;
  inset: 3%;
  border-radius: 50%;
  background: conic-gradient(
    from -35deg,
    rgba(255, 255, 255, 0.12) 0deg 34deg,
    transparent 62deg 178deg,
    rgba(255, 255, 255, 0.09) 190deg 222deg,
    transparent 248deg 360deg
  );
  pointer-events: none;
}

.tonearm {
  position: absolute;
  top: -10px;
  right: -12px;
  width: 84px;
  height: 156px;
  z-index: 4;
  pointer-events: none;
  transform-origin: 72% 13%;
  transform: rotate(-26deg);
  transition: transform 420ms cubic-bezier(0.22, 1, 0.36, 1);
  filter: drop-shadow(0 8px 16px rgba(0, 0, 0, 0.42));

  &.tonearmEngaged {
    transform: rotate(2deg);
  }
}

@keyframes ymVinylSpin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .vinylDisc {
    animation: none !important;
  }
  .tonearm,
  .coverPlayScale,
  .coverFrame {
    transition: none !important;
  }
}

.emptyArtPlaceholder {
  width: 100%;
  height: 100%;
  background: rgba(255, 255, 255, 0.07);
  display: flex;
  align-items: center;
  justify-content: center;
  color: rgba(255, 255, 255, 0.42);
}

.trackMeta {
  width: 100%;
  margin-top: 24px;
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.trackTitle {
  margin: 0;
  font-size: clamp(20px, 1.85vw, 26px);
  font-weight: 800;
  letter-spacing: -0.02em;
  line-height: 1.24;
  color: #ffffff;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}

.trackSubRow {
  min-width: 0;
}

.trackArtist {
  margin: 0;
  font-size: 14.5px;
  font-weight: 500;
  line-height: 1.4;
  color: rgba(255, 255, 255, 0.74);
  .mixin-ellipsis-1();
}

.trackAlbumRow {
  min-width: 0;
  font-size: 12.5px;
  line-height: 1.35;
  color: rgba(255, 255, 255, 0.54);
  .mixin-ellipsis-1();
}

.albumLink {
  cursor: pointer;
  transition: color @transition-fast;

  &:hover {
    color: #ffffff;
    text-decoration: underline;
  }
}

.albumText {
  color: rgba(255, 255, 255, 0.54);
}

.secondaryPanelCol {
  position: relative;
  min-width: 0;
  min-height: 0;
  height: 100%;
  overflow: hidden;

  > * {
    position: absolute;
    top: 6px;
    right: 0;
    bottom: 6px;
    left: 0;
    width: 100%;
    height: auto !important;
    min-height: 0;
    backface-visibility: hidden;
    -webkit-backface-visibility: hidden;
    transform: translate3d(0, 0, 0);
  }
}

.panelReveal {
  animation: pdPanelReveal var(--motion-dur-fast) var(--motion-ease-out) both;
}

@keyframes pdPanelReveal {
  from {
    opacity: 0;
    transform: translate3d(0, 8px, 0);
  }
  to {
    opacity: 1;
    transform: translate3d(0, 0, 0);
  }
}

.artSwitchEnterActive,
.artSwitchLeaveActive {
  position: absolute !important;
  inset: 0;
  margin: auto;
  .mixin-motion-crisp();
}

.artSwitchEnterActive {
  z-index: 2;
  transition:
    opacity var(--motion-dur-fast) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);
}

.artSwitchLeaveActive {
  z-index: 1;
  pointer-events: none;
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-exit),
    transform var(--motion-dur-quick) var(--motion-ease-exit);
}

.artSwitchEnterFrom {
  opacity: 0;
  transform: translate3d(0, 8px, 0);
}

.artSwitchLeaveTo {
  opacity: 0;
  transform: translate3d(0, 8px, 0);
}

.subPanelEnterActive,
.subPanelLeaveActive {
  will-change: transform, opacity;
  backface-visibility: hidden;
  -webkit-backface-visibility: hidden;
}

.subPanelEnterActive {
  z-index: 2;
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-out-cubic) calc(var(--motion-dur-micro) * 1.1),
    transform var(--motion-dur-quick) var(--motion-ease-out-cubic) calc(var(--motion-dur-micro) * 1.1);
}

.subPanelLeaveActive {
  z-index: 1;
  pointer-events: none;
  transition:
    opacity var(--motion-dur-micro) var(--motion-ease-in-cubic),
    transform var(--motion-dur-micro) var(--motion-ease-in-cubic);
}

.subPanelEnterFrom {
  opacity: 0;
  transform: translate3d(0, 4px, 0);
}

.subPanelLeaveTo {
  opacity: 0;
  transform: translate3d(0, -3px, 0);
}

.showcaseCol {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-width: 0;
  min-height: 0;
  padding: 12px 0 48px;
}

.showcaseStage {
  position: relative;
  width: min(100%, 56vh, 390px);
  aspect-ratio: 1;
  isolation: isolate;
  transform: translateZ(0);
}

.tiltedArtWrap {
  position: relative;
  width: 100%;
  height: 100%;
  cursor: pointer;
  will-change: transform;
  transform: translate3d(0, 0, 0) rotate(0deg) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition: transform 400ms var(--motion-ease-snappy);

  &.tiltRight {
    transform: translate3d(0, 0, 0) rotate(3.2deg) scale3d(1, 1, 1);
  }

  &.tiltLeft {
    transform: translate3d(0, 0, 0) rotate(-2.4deg) scale3d(1, 1, 1);
  }

  &:hover {
    transform: translate3d(0, 0, 0) rotate(0deg) scale3d(1.015, 1.015, 1);
  }
}

.tiltedArt {
  position: relative;
  z-index: 1;
  width: 100%;
  height: 100%;
  border-radius: 22px;
  box-shadow: 0 20px 44px -10px rgba(0, 0, 0, 0.4), 0 6px 16px rgba(0, 0, 0, 0.2), 0 0 0 1px rgba(255, 255, 255, 0.1);
}

.showcaseCaption {
  position: absolute;
  top: calc(100% + 20px);
  left: 0;
  right: 0;
  text-align: center;
  pointer-events: none;
}

.captionEnterActive {
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-fast) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);
}

.captionLeaveActive {
  .mixin-motion-crisp();
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-exit),
    transform var(--motion-dur-quick) var(--motion-ease-exit);
}

.captionEnterFrom,
.captionLeaveTo {
  opacity: 0;
  transform: translate3d(0, 6px, 0);
}

.showcaseTitle {
  font-size: 17px;
  font-weight: 700;
  color: #ffffff;
  .mixin-ellipsis-1();
}

.showcaseArtist {
  margin-top: 3px;
  font-size: 13px;
  color: rgba(255, 255, 255, 0.64);
  .mixin-ellipsis-1();
}

.right {
  position: relative;
  min-width: 0;
  min-height: 0;
  height: 100%;
  overflow: hidden;
}

.emptyPlaceholder {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: flex-start;
  padding: 0 10% 0 clamp(16px, 3vw, 48px);
  pointer-events: auto;
  user-select: none;
  z-index: 2;
}

.emptyText {
  font-size: calc(var(--amll-lp-font-size, 2.4rem) * 1.15);
  font-family: var(--playDetail-lrc-font-family, inherit);
  font-weight: var(--playDetail-lrc-font-weight, 400);
  color: var(--play-detail-text-muted, rgba(225, 235, 239, .65));
  line-height: 1.4;
  letter-spacing: 0.02em;
  text-shadow: 0 2px 12px rgba(0, 0, 0, .4);
  transition: color 0.3s ease;
  cursor: default;

  &:hover {
    color: var(--play-detail-text, #f4f7f8);
  }
}

.offsetControls {
  position: absolute;
  top: 18px;
  right: 24px;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: auto;
  user-select: none;

  &::before {
    content: '';
    position: absolute;
    top: -18px;
    right: -24px;
    bottom: -16px;
    left: -22px;
    z-index: 0;
    pointer-events: auto;
  }

  &:hover .offsetBtns,
  &:has(:focus-visible) .offsetBtns,
  .offsetBtnsVisible {
    opacity: 1;
    pointer-events: auto;
    transition: opacity 140ms ease;

    .offsetBtn {
      opacity: 1;
      transform: translate3d(0, 0, 0);
      transition:
        opacity 180ms cubic-bezier(0.22, 1, 0.36, 1),
        transform 220ms cubic-bezier(0.22, 1, 0.36, 1);

      &:nth-child(1) {
        transition-delay: 0ms, 0ms;
      }

      &:nth-child(2) {
        transition-delay: 35ms, 35ms;
      }

      &:nth-child(3) {
        transition-delay: 70ms, 70ms;
      }
    }
  }
}

.offsetToastPill {
  position: absolute;
  top: 2px;
  right: calc(100% + 12px);
  padding: 5px 12px;
  border-radius: 12px;
  font-size: 12px;
  font-family: inherit;
  font-weight: 500;
  line-height: 1.4;
  white-space: nowrap;
  letter-spacing: -0.01em;
  color: var(--play-detail-text, #f4f7f8);
  background: color-mix(in srgb, var(--play-detail-surface, rgba(30, 30, 32, 1)) 94%, transparent);
  border: 0.5px solid rgba(255, 255, 255, 0.18);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.32), 0 2px 6px rgba(0, 0, 0, 0.15);
  pointer-events: none;
}

.offsetBtns {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  gap: 9px;
  align-items: center;
  opacity: 0;
  pointer-events: none;
  transition: opacity 160ms ease;
}

.offsetBtn {
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  padding: 0;
  border: none;
  background: transparent;
  cursor: pointer;
  outline: none;
  opacity: 0;
  transform: translate3d(0, -6px, 0);
  backface-visibility: hidden;
  transition:
    opacity 150ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 1, 1);

  &:hover .offsetBtnInner {
    color: #ffffff;
    background-color: rgba(255, 255, 255, .16);
    border-color: rgba(255, 255, 255, .18);
  }

  &:focus-visible .offsetBtnInner {
    color: #ffffff;
    border-color: rgba(255, 255, 255, .36);
    box-shadow: 0 0 0 2px rgba(255, 255, 255, .45);
  }
}

.offsetBtnInner {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  border: 1px solid transparent;
  border-radius: 50%;
  background: transparent;
  color: rgba(255, 255, 255, .55);
  transition:
    color @transition-fast,
    background-color @transition-fast,
    border-color @transition-fast;
}

.transBtn {
  margin-top: 2px;

  &.transBtnActive .offsetBtnInner {
    background-color: rgba(255, 255, 255, .24);
    color: #ffffff;
    border-color: rgba(255, 255, 255, .32);
    box-shadow: 0 2px 8px rgba(0, 0, 0, .25);
  }

  &.transBtnActive:hover .offsetBtnInner {
    background-color: rgba(255, 255, 255, .34);
    border-color: rgba(255, 255, 255, .4);
  }
}

@media (prefers-reduced-motion: reduce) {
  .modePillBar,
  .headerLayer:hover .modePillBar,
  .headerLayer:has(:focus-visible) .modePillBar {
    transform: none !important;
    transition: opacity 0.2s ease !important;
  }
  .offsetBtns,
  .offsetControls:hover .offsetBtns,
  .offsetControls:has(:focus-visible) .offsetBtns,
  .offsetControls .offsetBtnsVisible {
    transition: opacity 0.2s ease !important;
  }
  .offsetBtn,
  .offsetControls:hover .offsetBtn,
  .offsetControls:has(:focus-visible) .offsetBtn,
  .offsetControls .offsetBtnsVisible .offsetBtn {
    transform: none !important;
    transition-delay: 0ms !important;
    transition: opacity 0.2s ease !important;
  }
}

.trackEnter {
  animation: trackSwitchFadeIn 150ms cubic-bezier(0.22, 1, 0.36, 1) both;
}

@keyframes trackSwitchFadeIn {
  from {
    opacity: .74;
    transform: translate3d(0, 6px, 0);
  }
  to {
    opacity: 1;
    transform: translate3d(0, 0, 0);
  }
}

.lyricSlot {
  position: relative;
  min-width: 0;
  min-height: 0;
  height: 100%;
  overflow: hidden;

  > * {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    flex: none;
  }
}

.footerLayer {
  position: relative;
  z-index: 4;
}

@media (max-width: 820px) {
  .modeSlidingPill {
    height: 28px;
  }

  .modePill {
    height: 28px;
    padding: 0 11px;
    font-size: 12px;
  }

  .main {
    grid-template-columns: minmax(190px, .72fr) minmax(280px, 1.28fr);
    gap: 18px;
    margin: 0 20px;
    padding: 0;

    &.mainShowcase {
      grid-template-columns: 1fr;
      width: calc(100% - 40px);
    }
  }

  .showcaseCol {
    display: none;
  }

  .info {
    width: min(100%, 300px);
  }

  .artShowcase {
    width: min(100%, 44vh, 300px);
  }
}

@media (max-width: 640px) {
  .modePillBar {
    gap: 4px;
  }

  .modePill {
    padding: 0 9px;
    font-size: 11.5px;
  }

  .main {
    grid-template-columns: 1fr;
    grid-template-rows: minmax(150px, .64fr) minmax(240px, 1.36fr);
    gap: 10px;
    margin: 0 16px;

    &.mainShowcase {
      grid-template-rows: 1fr;
      width: calc(100% - 32px);
    }
  }

  .left {
    flex-flow: row nowrap;
    justify-content: flex-start;
    align-items: center;
    padding: 4px 0;
  }

  .info {
    flex-flow: row nowrap;
    align-items: center;
    gap: 14px;
    width: 100%;
  }

  .artShowcase {
    flex: 0 0 120px;
    width: 120px;
    height: 120px;
    max-height: none;
    margin: 0;
  }

  .tonearm {
    display: none;
  }

  .trackMeta {
    margin-top: 0;
  }
}
</style>
