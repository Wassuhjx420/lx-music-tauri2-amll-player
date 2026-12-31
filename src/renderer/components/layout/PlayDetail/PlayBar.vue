<template>
  <div :class="$style.footerDock">
    <base-tooltip-group placement="top" :offset="10" :delay="600">
      <div :class="$style.segRow">
        <!-- Seg 1: Collapse PlayDetail -->
        <button
          type="button"
          :class="[$style.seg, $style.iconPill]"
          :aria-label="$t('player__hide_detail_tip')"
          @click="hideDetail"
        >
          <ChevronDown :size="20" :stroke-width="2.1" aria-hidden="true" />
        </button>

        <!-- Seg 2: Wide Scrubber Pill -->
        <div :class="$style.scrubberWrap">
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
            :data-tooltip="status || undefined"
            ignore-tip
            @pointermove="handleScrubPointerMove"
            @pointerleave="handleScrubPointerLeave"
          >
            <div
              v-if="ghostFillStyle"
              :class="$style.hoverGhostFill"
              :style="ghostFillStyle"
            />
            <div
              :class="[$style.scrubberFill, { [$style.barTransition]: isActiveTransition && !dragging }]"
              :style="{ transform: `scaleX(${displayProgress})` }"
              @transitionend="handleTransitionEnd"
            />
            <div
              :class="[$style.autoMixShimmer, { [$style.autoMixShimmerActive]: isAutoMixing && !dragging }]"
              aria-hidden="true"
            >
              <div :class="$style.autoMixShimmerBeam" />
            </div>
            <div
              v-if="dragging"
              :class="[$style.scrubHairline, $style.scrubHairlineDrag]"
              :style="{ transform: `translate3d(${dragX - 1}px, 0, 0)` }"
            />
            <div
              v-else-if="showHoverPreview"
              :class="$style.scrubHairline"
              :style="{ transform: `translate3d(${hoverX - 1}px, 0, 0)` }"
            />
            <div :class="$style.scrubberTimes">
              <span :class="$style.timeText">
                <common-odometer-number :value="displayedElapsedStr" :instant="dragging" />
              </span>
              <span v-if="isAutoMixing" :class="$style.autoMixBadge" :title="autoMixTooltip" ignore-tip>
                <span :class="$style.autoMixDot" aria-hidden="true" />
                <span>{{ autoMixBadgeLabel }}</span>
              </span>
              <span :class="$style.timeText">
                <common-odometer-number :value="maxPlayTimeStr" />
              </span>
            </div>
          </div>
          <div
            :class="[$style.hoverBubble, { [$style.hoverBubbleVisible]: showHoverPreview }]"
            :style="hoverBubbleStyle"
            aria-hidden="true"
          >
            {{ hoverTimeStr }}
          </div>
        </div>

        <!-- Seg 3: Play Mode (Shuffle) -->
        <common-toggle-play-mode-btn kind="shuffle" :pill="true" />

        <!-- Seg 4: Contrast Transport Capsule -->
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

        <!-- Seg 5: Love Heart -->
        <button
          type="button"
          :class="[$style.seg, $style.iconPill, { [$style.loved]: isLoved }]"
          :disabled="!playMusicInfo.musicInfo"
          :aria-label="$t('list__collect')"
          @click="toggleLove"
        >
          <common-like-heart ref="heartRef" :loved="isLoved" :size="19" />
        </button>

        <!-- Seg 6: More Player Tools -->
        <div ref="toolsWrapRef" :class="$style.toolsWrap">
          <button
            type="button"
            :class="[$style.seg, $style.iconPill, { [$style.activePill]: toolsOpen }]"
            :aria-expanded="toolsOpen"
            :aria-label="$t('play_detail__more_controls')"
            @click.stop="toggleToolsPopover"
          >
            <SlidersHorizontal :size="18" :stroke-width="2" aria-hidden="true" />
            <span :class="[$style.dot, { [$style.dotVisible]: toolsOpen }]" aria-hidden="true" />
          </button>

          <transition
            :enter-active-class="$style.toolsPopEnterActive"
            :enter-from-class="$style.toolsPopHidden"
            :leave-active-class="$style.toolsPopLeaveActive"
            :leave-to-class="$style.toolsPopHidden"
          >
            <div
              v-if="toolsOpen"
              :class="$style.toolsPopover"
              role="dialog"
              aria-label="播放控制"
              ignore-tip
              @click.stop
            >
              <div :class="$style.tileGrid">
                <button
                  type="button"
                  :class="$style.tileBtn"
                  :disabled="!playMusicInfo.musicInfo"
                  ignore-tip
                  @click="handleOpenLyricSource"
                >
                  <FileText :size="18" :stroke-width="1.9" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_lyric') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.tileBtn"
                  ignore-tip
                  @click="handleOpenSoundEffect"
                >
                  <AudioLines :size="18" :stroke-width="1.9" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_fx') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.tileBtn"
                  :disabled="!playMusicInfo.musicInfo"
                  ignore-tip
                  @click="handleOpenAddMusic"
                >
                  <ListPlus :size="18" :stroke-width="1.9" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_collect') }}</span>
                </button>
              </div>

              <div :class="$style.panelDivider" aria-hidden="true" />

              <div :class="$style.sliderSection">
                <div :class="$style.sliderGroup">
                  <div :class="$style.sliderHeader">
                    <span :class="$style.sliderTitle">歌词字号</span>
                    <div :class="$style.sliderValueGroup">
                      <button
                        v-if="fontSize !== 100"
                        type="button"
                        :class="$style.resetIconBtn"
                        :aria-label="$t('lyric_menu__size_reset')"
                        @click.stop="setPlayDetailLyricFont(100)"
                      >
                        <RotateCcw :size="12" :stroke-width="2.2" aria-hidden="true" />
                      </button>
                      <span :class="$style.sliderValue">{{ fontSize }}%</span>
                    </div>
                  </div>
                  <div
                    ref="fontSliderRef"
                    :class="[$style.pillSlider, { [$style.pillSliderDragging]: fontDragging }]"
                    role="slider"
                    tabindex="0"
                    ignore-tip
                    aria-label="歌词字号"
                    :aria-valuemin="70"
                    :aria-valuemax="200"
                    :aria-valuenow="fontSize"
                    @keydown="handleFontSliderKeydown"
                  >
                    <div
                      :class="[$style.pillSliderFill, { [$style.pillSliderFillSmooth]: !fontDragging }]"
                      :style="{ transform: `scaleX(${fontRatio})` }"
                    />
                  </div>
                </div>

                <div :class="$style.sliderGroup">
                  <div :class="$style.sliderHeader">
                    <span :class="$style.sliderTitle">播放倍速</span>
                    <div :class="$style.sliderValueGroup">
                      <button
                        v-if="playbackRate !== 1"
                        type="button"
                        :class="$style.resetIconBtn"
                        :aria-label="$t('player__playback_rate_reset_btn')"
                        @click.stop="handleUpdatePlaybackRate(100)"
                      >
                        <RotateCcw :size="12" :stroke-width="2.2" aria-hidden="true" />
                      </button>
                      <span :class="$style.sliderValue">
                        <common-odometer-number :value="playbackRate.toFixed(2)" :instant="rateDragging" />x
                      </span>
                    </div>
                  </div>
                  <div
                    ref="rateSliderRef"
                    :class="[$style.pillSlider, { [$style.pillSliderDragging]: rateDragging }]"
                    role="slider"
                    tabindex="0"
                    ignore-tip
                    aria-label="播放倍速"
                    :aria-valuemin="50"
                    :aria-valuemax="200"
                    :aria-valuenow="Math.round(playbackRate * 100)"
                    @keydown="handleRateSliderKeydown"
                  >
                    <div
                      :class="[$style.pillSliderFill, { [$style.pillSliderFillSmooth]: !rateDragging }]"
                      :style="{ transform: `scaleX(${rateRatio})` }"
                    />
                  </div>
                </div>
              </div>
            </div>
          </transition>
        </div>

        <!-- Seg 7: Volume Pill -->
        <common-volume-btn :pill="true" :on-cover="true" />

        <!-- Seg 8: Integrated Queue View Switch -->
        <button
          type="button"
          :class="[$style.seg, $style.iconPill, { [$style.activePill]: activeView === 'queue' }]"
          :aria-label="$t('player__play_list')"
          @click="$emit('toggle-queue')"
        >
          <ListMusic :size="19" :stroke-width="2" aria-hidden="true" />
          <span :class="[$style.dot, { [$style.dotVisible]: activeView === 'queue' }]" aria-hidden="true" />
        </button>
      </div>
    </base-tooltip-group>

    <common-sound-effect-btn ref="soundEffectRef" hide-button />
    <common-list-add-modal v-model:show="isShowAddMusicTo" :music-info="playMusicInfo.musicInfo" />
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import {
  AudioLines,
  ChevronDown,
  FileText,
  ListMusic,
  ListPlus,
  Pause,
  Play,
  RotateCcw,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
} from '@lucide/vue'
import { formatPlayTime2 } from '@common/utils/common'
import { collectMusic, playNext, playPrev, togglePlay, uncollectMusic } from '@renderer/core/player'
import { autoMixState, isShowPlayerDetail, status, isPlay, playMusicInfo } from '@renderer/store/player/state'
import { setShowPlayerDetail } from '@renderer/store/player/action'
import { playProgress } from '@renderer/store/player/playProgress'
import { playbackRate } from '@renderer/store/player/playbackRate'
import { loveList } from '@renderer/store/list/state'
import { checkListExistMusic } from '@renderer/store/list/action'
import { isPendingUnlike } from '@renderer/store/library/pendingUnlike'
import { showToast } from '@renderer/utils/toast'
import {
  appSetting,
  setPlayDetailLyricFont,
} from '@renderer/store/setting'
import usePlayProgress from '@renderer/utils/compositions/usePlayProgress'
import { openLyricSourceModal } from '@renderer/utils/sourceModal'
import { bindDrag } from '@renderer/utils/springMotion'

defineProps({
  activeView: {
    type: String,
    default: 'cover',
  },
})

defineEmits(['toggle-queue'])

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

const scrubberRef = ref(null)
const toolsWrapRef = ref(null)
const fontSliderRef = ref(null)
const rateSliderRef = ref(null)
const soundEffectRef = ref(null)
const heartRef = ref(null)
const toolsOpen = ref(false)
const fontDragging = ref(false)
const rateDragging = ref(false)
const isShowAddMusicTo = ref(false)
const inLoveList = ref(false)
const currentTrackId = computed(() => {
  const info = playMusicInfo.musicInfo
  if (!info) return ''
  return 'progress' in info ? info.metadata.musicInfo.id : info.id
})
const isLoved = computed(() => inLoveList.value && !isPendingUnlike(currentTrackId.value))
let loveSyncSeq = 0
const pressedBtn = ref(null)

const onPressDown = (key) => {
  pressedBtn.value = key
}
const onPressEnd = () => {
  pressedBtn.value = null
}
const dragging = ref(false)
const dragProgress = ref(0)
let disposeScrubDrag = null
let disposeFontDrag = null
let disposeRateDrag = null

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

const scrubberWidth = ref(0)
const hoverRatio = ref(null)
let dragRect = null
let hoverRaf = 0
let hoverClientX = 0

const hoverX = computed(() => (hoverRatio.value ?? 0) * scrubberWidth.value)
const dragX = computed(() => dragProgress.value * scrubberWidth.value)
const showHoverPreview = computed(() =>
  hoverRatio.value !== null && !dragging.value && playProgress.maxPlayTime > 0,
)
const hoverTimeStr = computed(() =>
  formatPlayTime2((hoverRatio.value ?? 0) * playProgress.maxPlayTime),
)
const hoverBubbleX = computed(() => {
  const max = Math.max(26, scrubberWidth.value - 26)
  return Math.min(max, Math.max(26, hoverX.value))
})
const hoverBubbleStyle = computed(() => ({
  transform: `translate3d(${hoverBubbleX.value}px, 0, 0) translateX(-50%)`,
}))
const ghostFillStyle = computed(() => {
  if (!showHoverPreview.value) return null
  const hover = hoverRatio.value ?? 0
  const current = displayProgress.value
  if (hover <= current) return null
  return {
    left: `${current * 100}%`,
    width: `${(hover - current) * 100}%`,
  }
})
const displayedElapsedStr = computed(() =>
  dragging.value && playProgress.maxPlayTime > 0
    ? formatPlayTime2(dragProgress.value * playProgress.maxPlayTime)
    : nowPlayTimeStr.value,
)

const computeRatio = (clientX) => {
  if (!dragRect || dragRect.width <= 0) return 0
  return Math.min(1, Math.max(0, (clientX - dragRect.left) / dragRect.width))
}

const handleScrubPointerMove = (event) => {
  if (!scrubberRef.value || dragging.value) return
  hoverClientX = event.clientX
  if (hoverRaf) return
  hoverRaf = requestAnimationFrame(() => {
    hoverRaf = 0
    const el = scrubberRef.value
    if (!el || dragging.value) return
    const rect = el.getBoundingClientRect()
    scrubberWidth.value = rect.width
    if (rect.width <= 0) return
    hoverRatio.value = Math.min(1, Math.max(0, (hoverClientX - rect.left) / rect.width))
  })
}

const handleScrubPointerLeave = () => {
  if (hoverRaf) cancelAnimationFrame(hoverRaf)
  hoverRaf = 0
  hoverRatio.value = null
}

onMounted(() => {
  if (!scrubberRef.value) return
  disposeScrubDrag = bindDrag(scrubberRef.value, {
    axis: 'x',
    focusOnStart: false,
    enabled: () => playProgress.maxPlayTime > 0,
    start(event) {
      dragRect = scrubberRef.value.getBoundingClientRect()
      scrubberWidth.value = dragRect.width
      handleScrubPointerLeave()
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

const handleWindowPointerDown = (event) => {
  if (!toolsOpen.value) return
  if (toolsWrapRef.value?.contains(event.target)) return
  toolsOpen.value = false
}

const handleWindowKeyDown = (event) => {
  if (!toolsOpen.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    event.stopImmediatePropagation()
    toolsOpen.value = false
  }
}

const handleExternalPopupOpen = () => {
  toolsOpen.value = false
}

watch(isShowPlayerDetail, (show) => {
  if (!show) toolsOpen.value = false
})

window.app_event.on('myListUpdate', handleListUpdate)
window.addEventListener('pointerdown', handleWindowPointerDown, true)
window.addEventListener('keydown', handleWindowKeyDown, true)
window.addEventListener('lx:popup-open', handleExternalPopupOpen)

onBeforeUnmount(() => {
  handleScrubPointerLeave()
  dragRect = null
  disposeScrubDrag?.()
  disposeScrubDrag = null
  disposeFontDrag?.()
  disposeFontDrag = null
  disposeRateDrag?.()
  disposeRateDrag = null
  window.app_event.off('myListUpdate', handleListUpdate)
  window.removeEventListener('pointerdown', handleWindowPointerDown, true)
  window.removeEventListener('keydown', handleWindowKeyDown, true)
  window.removeEventListener('lx:popup-open', handleExternalPopupOpen)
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

const hideDetail = () => {
  setShowPlayerDetail(false)
}

const FONT_MIN = 70
const FONT_MAX = 200
const FONT_STEP = 5
const RATE_MIN = 50
const RATE_MAX = 200

const fontSize = computed(() => appSetting['playDetail.style.fontSize'])
const fontRatio = computed(() => {
  return Math.min(1, Math.max(0, (fontSize.value - FONT_MIN) / (FONT_MAX - FONT_MIN)))
})
const rateRatio = computed(() => {
  return Math.min(1, Math.max(0, (playbackRate.value * 100 - RATE_MIN) / (RATE_MAX - RATE_MIN)))
})

const handleFontSizeChange = (value) => {
  const snapped = Math.round(value / FONT_STEP) * FONT_STEP
  setPlayDetailLyricFont(Math.min(FONT_MAX, Math.max(FONT_MIN, snapped)))
}

const handleUpdatePlaybackRate = (val) => {
  const clamped = Math.min(RATE_MAX, Math.max(RATE_MIN, Math.round(val)))
  window.app_event.setPlaybackRate(clamped / 100)
}

const ratioFromEl = (el, clientX) => {
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return 0
  return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
}

const bindPanelSliders = () => {
  disposeFontDrag?.()
  disposeFontDrag = null
  disposeRateDrag?.()
  disposeRateDrag = null

  if (fontSliderRef.value) {
    const el = fontSliderRef.value
    disposeFontDrag = bindDrag(el, {
      axis: 'x',
      focusOnStart: false,
      start(event) {
        fontDragging.value = true
        handleFontSizeChange(FONT_MIN + ratioFromEl(el, event.clientX) * (FONT_MAX - FONT_MIN))
      },
      move(event) {
        handleFontSizeChange(FONT_MIN + ratioFromEl(el, event.clientX) * (FONT_MAX - FONT_MIN))
      },
      end() {
        fontDragging.value = false
      },
    })
  }

  if (rateSliderRef.value) {
    const el = rateSliderRef.value
    disposeRateDrag = bindDrag(el, {
      axis: 'x',
      focusOnStart: false,
      start(event) {
        rateDragging.value = true
        handleUpdatePlaybackRate(RATE_MIN + ratioFromEl(el, event.clientX) * (RATE_MAX - RATE_MIN))
      },
      move(event) {
        handleUpdatePlaybackRate(RATE_MIN + ratioFromEl(el, event.clientX) * (RATE_MAX - RATE_MIN))
      },
      end() {
        rateDragging.value = false
      },
    })
  }
}

watch([toolsOpen, fontSliderRef, rateSliderRef], () => {
  if (toolsOpen.value) {
    bindPanelSliders()
  } else {
    disposeFontDrag?.()
    disposeFontDrag = null
    disposeRateDrag?.()
    disposeRateDrag = null
    fontDragging.value = false
    rateDragging.value = false
  }
}, { flush: 'post' })

const handleFontSliderKeydown = (event) => {
  if (event.key === 'ArrowRight' || event.key === 'ArrowUp') {
    event.preventDefault()
    handleFontSizeChange(fontSize.value + FONT_STEP)
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') {
    event.preventDefault()
    handleFontSizeChange(fontSize.value - FONT_STEP)
  }
}

const handleRateSliderKeydown = (event) => {
  if (event.key === 'ArrowRight' || event.key === 'ArrowUp') {
    event.preventDefault()
    handleUpdatePlaybackRate(Math.round(playbackRate.value * 100) + 5)
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') {
    event.preventDefault()
    handleUpdatePlaybackRate(Math.round(playbackRate.value * 100) - 5)
  }
}

const toggleToolsPopover = () => {
  const next = !toolsOpen.value
  if (next) {
    window.dispatchEvent(new CustomEvent('lx:popup-open'))
  }
  toolsOpen.value = next
}

const handleOpenLyricSource = () => {
  toolsOpen.value = false
  openLyricSourceModal()
}

const handleOpenSoundEffect = () => {
  toolsOpen.value = false
  soundEffectRef.value?.open?.()
}

const handleOpenAddMusic = () => {
  toolsOpen.value = false
  if (playMusicInfo.musicInfo) isShowAddMusicTo.value = true
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.footerDock {
  --ym-dock-height: 56px;
  --ym-dock-pill-width: 56px;
  --ym-dock-radius: 20px;
  --ym-dock-dot-bottom: 8px;
  position: relative;
  flex: none;
  width: 100%;
  display: flex;
  justify-content: center;
  align-items: center;
  padding: 8px clamp(20px, 3vw, 38px) 18px;
  pointer-events: none;
  contain: layout style;
}

.segRow {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  pointer-events: auto;
}

.seg {
  height: var(--ym-dock-height);
  border-radius: var(--ym-dock-radius);
  background-color: var(--pd-dock-pill, rgba(255, 255, 255, 0.12));
  border: none;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.26);
  transition: background-color 150ms ease, color 150ms ease;
}

.iconPill {
  position: relative;
  width: var(--ym-dock-height);
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  color: rgba(255, 255, 255, 0.88);
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.86);

  &:hover:not(:disabled) {
    background-color: var(--pd-dock-pill-hover, rgba(255, 255, 255, 0.2));
    color: #ffffff;
  }

  &:disabled {
    opacity: 0.38;
    cursor: default;
  }

  &.loved {
    color: var(--ym-heart, #ff3b5c);

    &:hover {
      color: var(--ym-heart, #ff3b5c);
    }
  }

  &.activePill {
    background-color: rgba(255, 255, 255, 0.22);
    color: #ffffff;
  }
}

.dot {
  position: absolute;
  bottom: var(--ym-dock-dot-bottom, 8px);
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background-color: #ffffff;
  transform: scale(0);
  transition: transform 260ms var(--motion-spring-30);
  .mixin-motion-crisp();

  &.dotVisible {
    transform: scale(1);
  }
}

.scrubberWrap {
  position: relative;
  flex: 1 1 0;
  min-width: 160px;
  height: var(--ym-dock-height);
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
    border: 1px solid var(--color-primary-light-400-alpha-700);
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
    background-color: rgba(255, 255, 255, 0.34);
  }

  &.scrubDragging {
    cursor: grabbing;
  }
}

.hoverGhostFill {
  position: absolute;
  top: 0;
  bottom: 0;
  background-color: rgba(255, 255, 255, 0.1);
  pointer-events: none;
}

.scrubHairline {
  position: absolute;
  top: 0;
  bottom: 0;
  z-index: 1;
  width: 2px;
  background-color: rgba(255, 255, 255, 0.92);
  pointer-events: none;
  will-change: transform;
}

.scrubHairlineDrag {
  top: 10px;
  bottom: 10px;
  border-radius: 1px;
  background-color: #ffffff;
}

.hoverBubble {
  position: absolute;
  bottom: calc(100% + 10px);
  left: 0;
  z-index: 6;
  padding: 5px 10px;
  border-radius: 999px;
  background-color: rgba(24, 24, 28, 0.94);
  border: none;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.32);
  color: #ffffff;
  font-size: 12px;
  font-weight: 700;
  line-height: 1;
  white-space: nowrap;
  pointer-events: none;
  opacity: 0;
  .mixin-tabular-nums();
  will-change: opacity, transform;
  transition: opacity 150ms ease;
}

.hoverBubbleVisible {
  opacity: 1;
}

:global(:root.disableAnimation) .hoverBubble {
  transition: none;
}

.scrubberFill {
  position: absolute;
  inset: 0;
  transform-origin: left center;
  background-color: rgba(255, 255, 255, 0.24);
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
  padding: 0 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  pointer-events: none;
  font-size: 12px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.9);
}

.timeText {
  flex: 1 1 0;
  .mixin-tabular-nums();
  text-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);

  &:last-child {
    text-align: right;
  }
}

.autoMixBadge {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 6px;
  border: 1px solid rgba(255, 255, 255, 0.16);
  border-radius: 999px;
  background-color: rgba(255, 255, 255, 0.08);
  color: rgba(255, 255, 255, 0.84);
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
}

.autoMixDot {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background-color: var(--color-primary-light-400);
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
  background: linear-gradient(90deg, transparent 0%, rgba(255, 255, 255, 0.34) 48%, var(--color-primary-light-400) 56%, transparent 100%);
  opacity: 0.45;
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

.transportSeg {
  width: 156px;
  padding: 0;
  overflow: hidden;
  display: flex;
  align-items: stretch;
  justify-content: space-between;
  background-color: #ffffff;
  color: #101014;

  &:hover {
    background-color: #ffffff;
  }
}

.transportBtn,
.primaryPlayBtn {
  flex: 1 1 0;
  width: 52px;
  height: 100%;
  border: none;
  border-radius: var(--ym-dock-radius);
  background: transparent;
  color: #101014;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  margin: 0;
  line-height: 0;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) ease;

  &:hover {
    background-color: rgba(16, 16, 20, 0.08);
  }
}

.transportIcon,
.playIconStage {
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
  .mixin-motion-crisp();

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
:global(:root.disableAnimation) .autoMixShimmer,
:global(:root.disableAnimation) .scrubberSeg,
:global(:root.disableAnimation) .scrubberSeg::after {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .pressWrap,
  .playIconSlot,
  .autoMixShimmer,
  .scrubberSeg,
  .scrubberSeg::after {
    transition: none;
  }
}

.toolsWrap {
  position: relative;
  flex: none;
  height: var(--ym-dock-height);
  display: inline-flex;
  align-items: center;
}

.toolsPopover {
  position: absolute;
  bottom: calc(100% + 12px);
  right: -102px;
  z-index: 40;
  width: 260px;
  padding: 14px;
  box-sizing: border-box;
  border-radius: 20px;
  background-color: rgba(24, 24, 28, 0.94);
  border: none;
  box-shadow: 0 18px 44px rgba(0, 0, 0, 0.52), 0 2px 8px rgba(0, 0, 0, 0.24);
  color: rgba(255, 255, 255, 0.92);
  display: flex;
  flex-direction: column;
  gap: 14px;
  user-select: none;
}

.toolsPopEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.toolsPopLeaveActive {
  pointer-events: none;
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.toolsPopHidden {
  opacity: 0;
}

:global(:root.disableAnimation) .toolsPopEnterActive,
:global(:root.disableAnimation) .toolsPopLeaveActive {
  transition: none;
}

.tileGrid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}

.tileBtn {
  height: 60px;
  padding: 8px 6px;
  border: none;
  border-radius: 14px;
  background-color: rgba(255, 255, 255, 0.08);
  color: rgba(255, 255, 255, 0.9);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.2;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out);

  svg {
    display: block;
    flex: none;
  }

  span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  &:hover:not(:disabled) {
    background-color: rgba(255, 255, 255, 0.16);
    color: #ffffff;
  }

  &:active:not(:disabled) {
    background-color: rgba(255, 255, 255, 0.22);
  }

  &:disabled {
    opacity: 0.36;
    cursor: default;
  }
}

.panelDivider {
  height: 1px;
  background-color: rgba(255, 255, 255, 0.08);
}

.sliderSection {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.sliderGroup {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.sliderHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  line-height: 1;
}

.sliderTitle {
  font-weight: 600;
  color: rgba(255, 255, 255, 0.64);
}

.sliderValueGroup {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.sliderValue {
  font-size: 12px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.94);
  .mixin-tabular-nums();
}

.resetIconBtn {
  width: 20px;
  height: 20px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background-color: rgba(255, 255, 255, 0.1);
  color: rgba(255, 255, 255, 0.78);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background-color: rgba(255, 255, 255, 0.2);
    color: #ffffff;
  }
}

.pillSlider {
  position: relative;
  width: 100%;
  height: 12px;
  border-radius: 999px;
  background-color: rgba(255, 255, 255, 0.14);
  overflow: hidden;
  cursor: pointer;
  touch-action: none;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover,
  &.pillSliderDragging {
    background-color: rgba(255, 255, 255, 0.2);

    .pillSliderFill {
      background-color: #ffffff;
    }
  }

  &.pillSliderDragging {
    cursor: grabbing;
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px rgba(255, 255, 255, 0.36);
  }
}

.pillSliderFill {
  position: absolute;
  inset: 0;
  border-radius: 999px;
  transform-origin: left center;
  background-color: rgba(255, 255, 255, 0.88);
  pointer-events: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.pillSliderFillSmooth {
  transition:
    transform var(--motion-dur-micro) var(--motion-ease-out),
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out);
}

@media (prefers-reduced-motion: reduce) {
  .toolsPopEnterActive,
  .toolsPopLeaveActive,
  .pillSliderFillSmooth,
  .hoverBubble {
    transition: none;
  }
}

@media (max-width: 780px) {
  .footerDock {
    --ym-dock-height: 46px;
    --ym-dock-pill-width: 46px;
    --ym-dock-radius: 16px;
    --ym-dock-dot-bottom: 6px;
    padding: 6px 16px 14px;
  }
  .segRow {
    gap: 6px;
  }
  .iconPill {
    width: 46px;
  }
  .toolsPopover {
    right: -96px;
  }
  .scrubberWrap {
    min-width: 90px;
  }
  .transportSeg {
    width: 138px;
    padding: 0;
  }
  .transportBtn,
  .primaryPlayBtn {
    width: 46px;
  }
}
</style>
