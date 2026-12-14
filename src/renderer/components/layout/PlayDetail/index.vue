<template lang="pug">
div(style="display: contents")
  transition(enter-active-class="animated-detail-in slideInRight" leave-active-class="animated-detail-out slideOutDown" @after-enter="handleAfterEnter" @before-leave="handleBeforeLeave" @after-leave="handleAfterLeave")
    div(v-if="isShowPlayerDetail" :data-tauri-drag-region="isFullscreen ? null : 'deep'" data-tauri-drag-dblclick="false" :class="[$style.container, { fullscreen: isFullscreen }]")
      div(v-if="showFallbackBg" :class="$style.bg" :style="fallbackBgStyle")
      AmllBackground(
        v-if="bgVisibled && coverSource && !backgroundFailed"
        :album="coverSource"
        :is-playing="isPlay"
        :has-lyric="!!(musicInfo.ttml || musicInfo.lrc || musicInfo.lxlrc)"
        :bg-mode="appSetting['playDetail.bgMode']"
        @ready="handleBackgroundReady($event)"
        @error="handleBackgroundError"
      )
      div(:class="$style.backgroundScrim")
      //- div(:class="$style.bg" :style="bgStyle")
      //- div(:class="$style.bg2")
      ControlBtnsLeftHeader(v-if="appSetting['common.controlBtnPosition'] == 'left'" :class="$style.headerLayer")
      ControlBtnsRightHeader(v-else :class="$style.headerLayer")
      div(:class="[$style.main, {[$style.showComment]: isShowPlayComment}]")
        div.left(:class="$style.left")
          //- div(:class="$style.info")
          div(data-tauri-drag-region="false" :class="[$style.info, { [$style.trackEnter]: isTrackEntering }]")
            AppleMusicCover(
              v-if="playMusicInfo.musicInfo"
              :class="[$style.img, $style.clickableCover]"
              :music-info="playMusicInfo.musicInfo"
              :fallback-src="musicInfo.pic"
              :cover-override="coverOverride"
              :is-playing="isPlay"
              :aria-label="$t('cover_picker__title')"
              @click="openCoverSourceModal"
            )
            div.description(:class="['scroll', $style.description]")
              p {{ $t('player__music_name') }}{{ musicInfo.name }}
              p
                | {{ $t('player__music_singer') }}
                common-singer-links(
                  v-if="playMusicInfo.musicInfo"
                  :source="playMusicInfo.musicInfo.source"
                  :singer="musicInfo.singer"
                  @navigate="hide"
                )
                span(v-else) {{ musicInfo.singer }}
              p(v-if="musicInfo.album")
                | {{ $t('player__music_album') }}
                span(
                  v-if="canOpenCurrentAlbum"
                  :class="['select', $style.albumLink]"
                  :aria-label="musicInfo.album"
                  @click.stop="handleAlbumLink"
                ) {{ musicInfo.album }}
                span(v-else :aria-label="musicInfo.album") {{ musicInfo.album }}

        div(data-tauri-drag-region="false" :class="[$style.lyricSlot, { [$style.trackEnter]: isLyricEntering }]")
          transition(enter-active-class="animated-quick fadeIn" leave-active-class="animated-quick fadeOut")
            div(v-if="visibled && lyricRenderMode != 'legacy'" :class="$style.right" :style="{ '--amll-lp-font-size': lyricFontSize + 'rem' }")
              AmllLyricPlayer(
                v-if="showAmllLyricPlayer"
                :music-id="musicInfo.id"
                :source="musicInfo"
                :now-play-time="playProgress.nowPlayTime"
                :is-playing="isPlay"
                :playback-rate="playbackRate"
                :lyric-offset="lyric.offset"
                :temp-offset="lyric.tempOffset"
                :align="appSetting['playDetail.style.align']"
                :font-size="lyricFontSize"
                :show-translation="appSetting['player.isShowLyricTranslation']"
                :show-romanization="appSetting['player.isShowLyricRoma']"
                :swap-extended-lyrics="appSetting['player.isSwapLyricTranslationAndRoma']"
                :use-word-lyrics="appSetting['player.isPlayLxlrc']"
                @ready="handleAmllReady"
                @seek="handleAmllSeek"
                @contextmenu="handleShowLyricMenu"
                @error="handleAmllError"
              )
              UntimedLyricPlayer(
                v-else-if="hasUntimedLyric && !isLyricLoading"
                :key="musicInfo.id"
                :lines="untimedLyricLines"
                :music-id="musicInfo.id"
                :align="appSetting['playDetail.style.align']"
                :font-size="lyricFontSize"
                @contextmenu="handleShowLyricMenu"
              )
              div(
                v-else-if="!isLyricLoading"
                :class="$style.emptyPlaceholder"
                @contextmenu.stop.prevent="handleShowLyricMenu"
              )
                div(:class="$style.emptyText") {{ $t('player__no_lyric') || '无歌词' }}
              div(v-if="hasAmllTimedLyric" :class="$style.offsetControls")
                transition(enter-active-class="animated fadeIn" leave-active-class="animated fadeOut")
                  div(v-if="offsetToastVisible" :class="$style.offsetToastPill") {{ offsetToastText }}
                div(
                  :class="[$style.offsetBtns, { [$style.offsetBtnsVisible]: offsetToastVisible }]"
                )
                  button(
                    type="button"
                    :class="$style.offsetBtn"
                    :aria-label="$t('lyric_menu__offset_add_100')"
                    @click.stop="handleAdjustOffset(100)"
                  )
                    svg(viewBox="0 0 24 24" width="20" height="20" fill="currentColor")
                      path(fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.477 2 12s4.477 10 10 10 10-4.477 10-10S17.523 2 12 2zm1 6a1 1 0 0 0-2 0v3H8a1 1 0 0 0 0 2h3v3a1 1 0 0 0 2 0v-3h3a1 1 0 0 0 0-2h-3V8z")
                  button(
                    type="button"
                    :class="$style.offsetBtn"
                    :aria-label="$t('lyric_menu__offset_dec_100')"
                    @click.stop="handleAdjustOffset(-100)"
                  )
                    svg(viewBox="0 0 24 24" width="20" height="20" fill="currentColor")
                      path(fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.477 2 12s4.477 10 10 10 10-4.477 10-10S17.523 2 12 2zM8 11a1 1 0 0 0 0 2h8a1 1 0 1 0 0-2H8z")
                  button(
                    type="button"
                    :class="[$style.offsetBtn, $style.transBtn, { [$style.transBtnActive]: isShowLyricTranslation }]"
                    :aria-label="isShowLyricTranslation ? $t('player__translation_hide') : $t('player__translation_show')"
                    @click.stop="handleToggleTranslation"
                  )
                    svg(viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round")
                      path(d="M8.25 3v2.5M3.25 5.5h10M10.75 5.5c-.6 3.8-3 6.7-7.25 8.5M5.75 8c1.5 2.3 3.8 4.3 6.75 5.8")
                      path(d="M12.75 20.5 16.75 11.5l4 9M14.1 17.5h5.3")
              LyricMenu(
                v-if="lyricMenuVisible"
                v-model="lyricMenuVisible"
                :xy="lyricMenuXY"
                :lyric-info="lyricInfo"
                @update-lyric="handleUpdateLyric"
              )
            LyricPlayer(v-else-if="visibled && lyricRenderMode == 'legacy'")
        music-comment(v-if="visibled && commentMounted" data-tauri-drag-region="false" :class="$style.comment" :show="isShowPlayComment" :music-info="playMusicInfo.musicInfo" @close="hideComment")
      play-bar(data-tauri-drag-region="false" :class="$style.footerLayer")
      transition(enter-active-class="animated-fast fadeIn" leave-active-class="animated-fast fadeOut")
        common-audio-visualizer(v-if="appSetting['player.audioVisualization'] && visibled")
      material-modal(:show="isShowSourceModal" bg-close="bg-close" teleport="#root" animate-in="modalFadeIn" animate-out="modalFadeOut" @close="closeSourceModal")
        LyricSourcePanel(v-if="isShowSourceModal && sourceModalPage == 'lyric'" @close="closeSourceModal" @open-cover="openCoverSourceModal")
        CoverSourcePanel(v-else-if="isShowSourceModal" @back="openLyricSourceModal" @close="closeSourceModal")
</template>


<script>
import { ref, watch, reactive, nextTick, computed, onMounted, onBeforeUnmount, defineAsyncComponent } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import {
  isShowPlayerDetail,
  isPlayerDetailCovered,
  isShowPlayComment,
  isShowPlayList,
  isPlay,
  isLyricLoading,
  musicInfo,
  playMusicInfo,
} from '@renderer/store/player/state'
import {
  setShowPlayerDetail,
  setShowPlayComment,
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
import ControlBtnsLeftHeader from './ControlBtnsLeftHeader.vue'
import ControlBtnsRightHeader from './ControlBtnsRightHeader.vue'
import { registerAutoHideMounse, unregisterAutoHideMounse } from './autoHideMounse'
import { requestIdleCacheTrim, cancelIdleCacheTrim } from '@renderer/core/windowLifecycle'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { play } from '@renderer/core/player/action'
import { closeWindow, maxWindow, minWindow, setFullScreen, saveLyricEdited } from '@renderer/utils/ipc'
import { debounce } from '@common/utils/common'
import { getCoverOverride } from '@renderer/utils/coverSettings'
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
const LyricSourcePanel = defineAsyncComponent(async() => import('./components/LyricSourcePanel.vue'))
const CoverSourcePanel = defineAsyncComponent(async() => import('./components/CoverSourcePanel.vue'))

const PLAY_DETAIL_LYRIC_SCALE = 1.2
const PLAY_DETAIL_FULLSCREEN_LYRIC_SCALE = 1.1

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

const saveLyricDebounce = debounce((currentMusicInfo, nextOffset) => {
  if (!currentMusicInfo) return
  let lrc = musicInfo.lrc
  let tlrc = musicInfo.tlrc
  let rlrc = musicInfo.rlrc
  let lxlrc = musicInfo.lxlrc
  const ttml = musicInfo.ttml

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

  const rawMusicInfo = 'progress' in currentMusicInfo ? currentMusicInfo.metadata.musicInfo : currentMusicInfo
  void saveLyricEdited(rawMusicInfo, {
    lyric: lrc,
    tlyric: tlrc,
    rlyric: rlrc,
    lxlyric: lxlrc,
    provider: musicInfo.lyricProvider ?? 'legacy',
  })
}, 600)

export default {
  name: 'CorePlayDetail',
  components: {
    ControlBtnsLeftHeader,
    ControlBtnsRightHeader,
    LyricPlayer,
    PlayBar,
    AmllLyricPlayer,
    UntimedLyricPlayer,
    AmllBackground,
    AppleMusicCover,
    LyricMenu,
    MusicComment,
    LyricSourcePanel,
    CoverSourcePanel,
  },
  setup() {
    const { canOpenAlbum, toAlbum } = useAlbumLink()
    const visibled = ref(false)
    const bgVisibled = ref(false)
    let bgRevealRaf = null
    const commentMounted = ref(false)
    const lyricRenderMode = ref('amll')
    const backgroundReady = ref(false)
    const backgroundFailed = ref(false)
    const coverSource = ref(musicInfo.pic)
    const showFallbackBg = computed(() => !bgVisibled.value || !coverSource.value || backgroundFailed.value || !backgroundReady.value)
    const coverOverride = computed(() => {
      if (!playMusicInfo.musicInfo) return null
      return getCoverOverride(playMusicInfo.musicInfo)
    })
    const fallbackBgStyle = computed(() => {
      const pic = coverSource.value ?? musicInfo.pic
      if (!pic) return {}
      return {
        backgroundImage: `radial-gradient(circle at 50% 30%, rgba(255, 255, 255, 0.08) 0%, rgba(0, 0, 0, 0.6) 100%), url("${pic}")`,
        backgroundSize: 'cover',
        backgroundPosition: 'center',
        filter: 'blur(22px) saturate(1.5) brightness(0.62)',
        transform: 'scale(1.12)',
      }
    })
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
    const showAmllLyricPlayer = computed(() => hasAmllTimedLyric.value || (isLyricLoading.value && hadAmllTimedLyric.value))
    const untimedLyricLines = computed(() => {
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
      if (isShowPlayComment.value) {
        hideComment()
        return
      }
      hide()
    }

    const offsetToastVisible = ref(false)
    const offsetToastText = ref('')
    let offsetToastTimer = null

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

    const handleAdjustOffset = step => {
      const currentTotal = lyric.offset + lyric.tempOffset
      const nextTotal = Math.round(currentTotal + step)
      setLyricOffset(nextTotal)
      showOffsetToast(window.i18n.t('player__lyric_offset_tip', { time: formatOffsetSeconds(nextTotal) }))
      saveLyricDebounce(playMusicInfo.musicInfo, nextTotal)
    }

    const isShowLyricTranslation = computed(() => appSetting['player.isShowLyricTranslation'])

    const handleToggleTranslation = () => {
      const next = !appSetting['player.isShowLyricTranslation']
      updateSetting({ 'player.isShowLyricTranslation': next })
      showOffsetToast(next ? window.i18n.t('player__translation_show') : window.i18n.t('player__translation_hide'))
    }

    onMounted(() => {
      window.addEventListener('keydown', handleKeyDown)
    })

    onBeforeUnmount(() => {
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
      cancelIdleCacheTrim()
      if (isFullscreen.value) registerAutoHideMounse()

      coverSource.value = musicInfo.pic
      lyricRenderMode.value = 'amll'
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
      isPlayerDetailCovered.value = false
      hideComment(false)
      visibled.value = false
      bgVisibled.value = false
      if (bgRevealRaf) {
        cancelAnimationFrame(bgRevealRaf)
        bgRevealRaf = null
      }
      commentMounted.value = false
      coverSource.value = ''
      lyricRenderMode.value = 'amll'
      backgroundReady.value = false
      backgroundFailed.value = false
      lyricMenuVisible.value = false
      offsetToastVisible.value = false
      if (offsetToastTimer) clearTimeout(offsetToastTimer)

      unregisterAutoHideMounse()
      requestIdleCacheTrim()
    }

    const handleAmllError = error => {
      console.warn('[PlayDetail] AMLL lyric failed, falling back to legacy player', error)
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
      if (show) commentMounted.value = true
    }, { immediate: true })

    const isTrackEntering = ref(false)
    const isLyricEntering = ref(false)
    let trackEnterTimer = null
    let trackEnterRaf = 0
    let lyricEnterTimer = null
    let pendingLyricReadyAnim = false

    const triggerTrackTransition = () => {
      if (trackEnterTimer) clearTimeout(trackEnterTimer)
      if (trackEnterRaf) cancelAnimationFrame(trackEnterRaf)
      isTrackEntering.value = false
      pendingLyricReadyAnim = true
      trackEnterRaf = requestAnimationFrame(() => {
        trackEnterRaf = 0
        isTrackEntering.value = true
        trackEnterTimer = setTimeout(() => {
          isTrackEntering.value = false
          trackEnterTimer = null
        }, 160)
      })
    }

    const handleAmllReady = () => {
      if (!pendingLyricReadyAnim || !visibled.value) return
      pendingLyricReadyAnim = false
      if (lyricEnterTimer) clearTimeout(lyricEnterTimer)
      isLyricEntering.value = true
      lyricEnterTimer = setTimeout(() => {
        isLyricEntering.value = false
        lyricEnterTimer = null
      }, 160)
    }

    onBeforeUnmount(() => {
      if (trackEnterTimer) clearTimeout(trackEnterTimer)
      if (trackEnterRaf) cancelAnimationFrame(trackEnterRaf)
      if (lyricEnterTimer) clearTimeout(lyricEnterTimer)
    })

    watch(() => [musicInfo.id, musicInfo.pic], ([id, pic], previous) => {
      backgroundFailed.value = false
      offsetToastVisible.value = false
      if (offsetToastTimer) clearTimeout(offsetToastTimer)
      // Switch the displayed artwork immediately. Motion discovery happens
      // independently and must not leave the previous track's cover visible.
      if (id != previous?.[0] || pic != previous?.[1]) coverSource.value = pic
      if (id == previous?.[0]) return
      if (previous?.[0] && visibled.value) triggerTrackTransition()
      lyricRenderMode.value = 'amll'
      lyricMenuVisible.value = false
    })

    watch(() => [musicInfo.lrc, musicInfo.lxlrc, musicInfo.ttml], (value, previous) => {
      if (value.some((item, index) => item != previous?.[index])) lyricRenderMode.value = 'amll'
    })


    return {
      appSetting,
      playMusicInfo,
      isShowPlayerDetail,
      isShowPlayComment,
      musicInfo,
      isPlay,
      isLyricLoading,
      playProgress,
      playbackRate,
      lyric,
      lyricFontSize,
      canOpenCurrentAlbum,
      hasAmllLyric,
      hasLegacyLyric,
      lyricRenderMode,
      showFallbackBg,
      backgroundFailed,
      coverSource,
      coverOverride,
      fallbackBgStyle,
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
      handleAmllReady,
      handleAmllError,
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
      isLyricEntering,
      commentMounted,
    }
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

@control-btn-width: @height-toolbar * .26;

.container {
  --play-detail-bg: #0d1720;
  --play-detail-surface: rgba(7, 15, 23, .88);
  --play-detail-surface-soft: rgba(7, 15, 23, .72);
  --play-detail-text: #f4f7f8;
  --play-detail-text-muted: rgba(225, 235, 239, .78);
  --play-detail-text-faint: rgba(225, 235, 239, .56);
  --play-detail-accent: var(--color-theme, #79d7b4);
  --play-detail-accent-strong: var(--color-primary-dark-100, #50c99f);
  --color-app-background: var(--play-detail-bg);
  --color-content-background: var(--play-detail-bg);
  --color-content-background-alpha-600: var(--play-detail-surface);
  --color-main-background: var(--play-detail-surface);
  --color-font: var(--play-detail-text);
  --color-font-label: var(--play-detail-text-muted);
  --color-button-font: var(--color-1000);
  --color-primary: var(--play-detail-accent);
  display: flex;
  flex-flow: column nowrap;
  position: fixed;
  inset: 0;
  width: auto;
  height: auto;
  background-color: var(--play-detail-bg);
  z-index: 10;
  // -webkit-app-region: drag;
  overflow: hidden;
  border-radius: 0;
  color: var(--play-detail-text);
  // border-left: 12px solid var(--color-primary-alpha-900);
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
  inset: -24px;
  background: var(--background-image) var(--background-image-position) no-repeat;
  background-color: var(--play-detail-bg);
  background-size: var(--background-image-size);
  opacity: 1;
  z-index: 0;
  pointer-events: none;
  overflow: hidden;
  transition: opacity .5s ease;
  &:before {
    content: '';
    display: block;
    width: 100%;
    height: 100%;
    background-color: rgba(7, 15, 23, .48);
    opacity: 1;
  }
  &:after {
    position: absolute;
    left: 0;
    top: 0;
    content: '';
    display: block;
    width: 100%;
    height: 100%;
    background-color: rgba(7, 15, 23, .24);
    opacity: 1;
  }
}
.backgroundScrim {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
  background:
    linear-gradient(90deg, rgba(7, 15, 23, .26) 0%, rgba(7, 15, 23, .14) 52%, rgba(7, 15, 23, .34) 100%),
    linear-gradient(0deg, rgba(7, 15, 23, .34) 0%, rgba(7, 15, 23, .06) 44%);
}
// .bg2 {
//   position: absolute;
//   width: 100%;
//   height: 100%;
//   top: 0;
//   left: 0;
//   z-index: -1;
//   background-color: rgba(255, 255, 255, .8);
// }

.main {
  flex: auto;
  min-height: 0;
  overflow: hidden;
  display: grid;
  grid-template-columns: minmax(260px, .82fr) minmax(360px, 1.18fr);
  gap: clamp(20px, 4vw, 72px);
  margin: 0 clamp(18px, 4vw, 64px);
  padding: 0 clamp(4px, 1.5vw, 24px);
  position: relative;
  z-index: 3;

  &.showComment {
    grid-template-columns: minmax(180px, .58fr) minmax(280px, 1fr);

    .left {
      .description p {
        font-size: 12px;
      }
    }

    .comment {
      opacity: 1;
      transform: scaleX(1);
    }
  }
}
.left {
  display: flex;
  flex-flow: column nowrap;
  align-items: center;
  justify-content: center;
  min-width: 0;
  min-height: 0;
  padding: 12px 0 20px;
  overflow: hidden;
  transition: opacity @transition-normal;
}

.info {
  display: flex;
  flex-flow: column nowrap;
  justify-content: flex-start;
  width: min(100%, 430px);
  min-height: 0;
}
.clickableCover {
  cursor: pointer;
}
.img {
  display: block;
  width: 100%;
  aspect-ratio: 1;
  object-fit: cover;
  max-width: 100%;
  max-height: min(62vh, 520px);
  min-width: 0;
  border-radius: 10px;
  box-shadow: 0 20px 50px rgba(0, 0, 0, .24);
  opacity: .94;
}
.description {
  width: 100%;
  margin-top: 20px;
  padding: 0 4px 15px;
  min-height: 0;
  p {
    margin: 0;
    line-height: 1.55;
    font-size: 14px;
    color: var(--play-detail-text-muted);
    text-shadow: 0 1px 12px rgba(0, 0, 0, .34);
    overflow-wrap: break-word;
  }
}
.albumLink {
  cursor: pointer;
  transition: color @transition-fast;

  &:hover {
    color: var(--play-detail-accent);
    text-decoration: underline;
  }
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
  font-family: inherit;
  font-weight: var(--font-weight, inherit);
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
  gap: 10px;
  pointer-events: auto;
  user-select: none;

  &:hover .offsetBtns {
    opacity: 1;
  }
}

.offsetToastPill {
  padding: 5px 12px;
  border-radius: 12px;
  font-size: 12px;
  font-family: inherit;
  font-weight: var(--font-weight, inherit);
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
  display: flex;
  flex-direction: column;
  gap: 9px;
  align-items: center;
  opacity: .38;
  pointer-events: auto;
  transition: opacity @transition-fast;

  // Compact hover hit buffer around the buttons without blocking top lyric lines
  &::before {
    content: '';
    position: absolute;
    inset: -8px -10px;
    z-index: 0;
    pointer-events: auto;
  }

  &:hover,
  &:focus-within,
  &.offsetBtnsVisible {
    opacity: 1;
  }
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
  border: 0.5px solid transparent;
  background: transparent;
  color: rgba(255, 255, 255, .55);
  cursor: pointer;
  outline: none;
  border-radius: 50%;
  transition: color @transition-fast,
              background-color @transition-fast,
              border-color @transition-fast;

  &:hover {
    color: #ffffff;
    background-color: rgba(255, 255, 255, .16);
    border-color: rgba(255, 255, 255, .18);
  }

  &:active {
    transform: scale(0.92);
    transition: transform 0.08s ease-out;
  }
}

.transBtn {
  margin-top: 2px;

  &.transBtnActive {
    background-color: rgba(255, 255, 255, .24);
    color: #ffffff;
    border-color: rgba(255, 255, 255, .32);
    box-shadow: 0 2px 8px rgba(0, 0, 0, .25);

    &:hover {
      background-color: rgba(255, 255, 255, .34);
      border-color: rgba(255, 255, 255, .4);
    }
  }
}

@media (prefers-reduced-motion: reduce) {
  .offsetBtns {
    transform: none !important;
    transition: opacity 0.2s ease !important;
  }
  .offsetBtn {
    transform: none !important;
    transition: opacity 0.2s ease, background-color 0.2s ease, color 0.2s ease !important;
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

  // Keep the AMLL and legacy renderers in the same grid slot while the
  // transition briefly keeps both elements mounted during a track switch.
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

.container :global(.footer) {
  position: relative;
  z-index: 3;
}

.footerLayer {
  position: relative;
  z-index: 3;
}

.headerLayer {
  position: relative;
  z-index: 5;
  contain: layout style;
  transform: translateZ(0);
  will-change: transform;
}

.comment {
  position: absolute;
  right: 0;
  top: 0;
  z-index: 4;
  width: min(50%, 720px);
  height: 100%;
  opacity: 0;
  margin-left: 10px;
  transform: scaleX(0);
  transform-origin: right center;
  transition: opacity @transition-normal, transform @transition-normal;
}

@media (max-width: 820px) {
  .main {
    grid-template-columns: minmax(190px, .72fr) minmax(280px, 1.28fr);
    gap: 18px;
    margin: 0 20px;
    padding: 0;
  }

  .info {
    width: min(100%, 300px);
  }

  .img {
    max-height: 48vh;
  }
}

@media (max-width: 640px) {
  .main,
  .main.showComment {
    grid-template-columns: 1fr;
    grid-template-rows: minmax(170px, .7fr) minmax(240px, 1.3fr);
    gap: 10px;
    margin: 0 16px;
  }

  .left {
    flex-flow: row nowrap;
    justify-content: flex-start;
    align-items: center;
    padding: 8px 0;
  }

  .info {
    flex-flow: row nowrap;
    align-items: center;
    gap: 14px;
    width: 100%;
  }

  .img {
    flex: 0 0 132px;
    width: 132px;
    height: 132px;
    max-height: none;
  }

  .description {
    margin-top: 0;
    padding: 0;
  }

  .comment {
    width: 100%;
  }
}


</style>
