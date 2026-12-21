<template>
  <div :class="$style.footerDock">
    <base-tooltip-group placement="top" :offset="10">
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
        <div
          ref="scrubberRef"
          :class="[$style.seg, $style.scrubberSeg, { [$style.scrubDragging]: dragging }]"
          role="slider"
          :aria-valuemin="0"
          :aria-valuemax="100"
          :aria-valuenow="Math.round(displayProgress * 100)"
          :data-tooltip="status || undefined"
        >
          <div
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

        <!-- Seg 6: More Player Tools Popup -->
        <material-popup-btn ref="toolsPopupRef" :class="$style.toolsWrap">
          <button
            type="button"
            :class="[$style.seg, $style.iconPill]"
            :aria-label="$t('play_detail__more_controls')"
          >
            <SlidersHorizontal :size="18" :stroke-width="2" aria-hidden="true" />
          </button>
          <template #content>
            <div :class="$style.toolsPanel">
              <div :class="$style.quickChipRow">
                <button
                  type="button"
                  :class="$style.chipBtn"
                  :disabled="!playMusicInfo.musicInfo"
                  @click="handleOpenLyricSource"
                >
                  <FileText :size="14" :stroke-width="2" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_lyric') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.chipBtn"
                  :disabled="!playMusicInfo.musicInfo"
                  @click="handleOpenCoverSource"
                >
                  <ImageIcon :size="14" :stroke-width="2" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_cover') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.chipBtn"
                  @click="handleOpenSoundEffect"
                >
                  <SlidersHorizontal :size="14" :stroke-width="2" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_fx') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.chipBtn"
                  :disabled="!playMusicInfo.musicInfo"
                  @click="handleOpenAddMusic"
                >
                  <ListPlus :size="14" :stroke-width="2" aria-hidden="true" />
                  <span>{{ $t('play_detail__tool_collect') }}</span>
                </button>
              </div>

              <div :class="$style.toggleRow">
                <button
                  type="button"
                  :class="[$style.togglePill, { [$style.toggleActive]: appSetting['player.audioVisualization'] }]"
                  @click="toggleAudioVisualization"
                >
                  <span>{{ $t('play_detail__tool_visualizer') }}</span>
                </button>
              </div>

              <div :class="$style.sliderGroup">
                <div :class="$style.sliderHeader">
                  <span>{{ $t('lyric_menu__lrc_size', { size: fontSize }) }}</span>
                  <button
                    type="button"
                    :class="$style.miniResetBtn"
                    :disabled="fontSize == 100"
                    @click.stop="setPlayDetailLyricFont(100)"
                  >{{ $t('lyric_menu__size_reset') }}</button>
                </div>
                <base-slider-bar
                  :class="$style.slider"
                  :value="fontSize"
                  :min="70"
                  :max="200"
                  :step="5"
                  @change="handleFontSizeChange"
                />
              </div>

              <div :class="$style.sliderGroup">
                <div :class="$style.sliderHeader">
                  <span>
                    {{ $t('player__playback_rate') }}
                    <common-odometer-number :value="playbackRate.toFixed(2)" :overshoot="true" />x
                  </span>
                  <button
                    type="button"
                    :class="$style.miniResetBtn"
                    :disabled="playbackRate == 1"
                    @click.stop="handleUpdatePlaybackRate(100)"
                  >{{ $t('player__playback_rate_reset_btn') }}</button>
                </div>
                <base-slider-bar
                  :class="$style.slider"
                  :value="playbackRate * 100"
                  :min="50"
                  :max="200"
                  @change="handleUpdatePlaybackRate"
                />
              </div>
            </div>
          </template>
        </material-popup-btn>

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
  ChevronDown,
  FileText,
  Image as ImageIcon,
  ListMusic,
  ListPlus,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
} from '@lucide/vue'
import { useI18n } from '@renderer/plugins/i18n'
import { dialog } from '@renderer/plugins/Dialog'
import { setMediaDeviceId } from '@renderer/plugins/player'
import { collectMusic, playNext, playPrev, togglePlay, uncollectMusic } from '@renderer/core/player'
import { status, isPlay, playMusicInfo } from '@renderer/store/player/state'
import { setShowPlayerDetail } from '@renderer/store/player/action'
import { playProgress } from '@renderer/store/player/playProgress'
import { playbackRate } from '@renderer/store/player/playbackRate'
import { loveList } from '@renderer/store/list/state'
import { checkListExistMusic } from '@renderer/store/list/action'
import {
  appSetting,
  saveMediaDeviceId,
  setEnableAudioVisualization,
  setPlayDetailLyricFont,
} from '@renderer/store/setting'
import usePlayProgress from '@renderer/utils/compositions/usePlayProgress'
import { openCoverSourceModal, openLyricSourceModal } from '@renderer/utils/sourceModal'
import { bindDrag } from '@renderer/utils/springMotion'

defineProps({
  activeView: {
    type: String,
    default: 'cover',
  },
})

defineEmits(['toggle-queue'])

const t = useI18n()

const scrubberRef = ref(null)
const toolsPopupRef = ref(null)
const soundEffectRef = ref(null)
const heartRef = ref(null)
const isShowAddMusicTo = ref(false)
const isLoved = ref(false)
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

const computeRatio = (clientX) => {
  const el = scrubberRef.value
  if (!el) return 0
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return 0
  return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
}

onMounted(() => {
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

const hideDetail = () => {
  setShowPlayerDetail(false)
}

const fontSize = computed(() => appSetting['playDetail.style.fontSize'])

const handleFontSizeChange = (value) => {
  setPlayDetailLyricFont(Math.min(200, Math.max(70, Math.round(value))))
}

const handleUpdatePlaybackRate = (val) => {
  window.app_event.setPlaybackRate(Math.round(val) / 100)
}

const hasTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const toggleAudioVisualization = async() => {
  const newSetting = !appSetting['player.audioVisualization']
  if (!hasTauri && newSetting && appSetting['player.mediaDeviceId'] != 'default') {
    const confirm = await dialog.confirm({
      message: t('setting__player_audio_visualization_tip'),
      cancelButtonText: t('cancel_button_text'),
      confirmButtonText: t('confirm_button_text'),
    })
    if (!confirm) return
    await setMediaDeviceId('default').catch(_ => _)
    saveMediaDeviceId('default')
  }
  setEnableAudioVisualization(newSetting)
}

const handleOpenLyricSource = () => {
  toolsPopupRef.value?.hide?.()
  openLyricSourceModal()
}

const handleOpenCoverSource = () => {
  toolsPopupRef.value?.hide?.()
  openCoverSourceModal()
}

const handleOpenSoundEffect = () => {
  toolsPopupRef.value?.hide?.()
  soundEffectRef.value?.open?.()
}

const handleOpenAddMusic = () => {
  toolsPopupRef.value?.hide?.()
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

.scrubberSeg {
  position: relative;
  flex: 1 1 auto;
  width: auto;
  min-width: 140px;
  overflow: hidden;
  cursor: pointer;
  display: flex;
  align-items: center;
  user-select: none;
  touch-action: pan-y;
  transition: background-color 150ms ease, transform var(--motion-dur-instant) var(--motion-ease-press);

  &:hover .scrubberFill,
  &.scrubDragging .scrubberFill {
    background-color: rgba(255, 255, 255, 0.34);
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
  pointer-events: none;
  font-size: 12px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.9);
}

.timeText {
  .mixin-tabular-nums();
  text-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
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
  transition: transform 210ms var(--motion-spring-12);
  .mixin-motion-crisp();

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

.toolsWrap {
  flex: none;
  height: var(--ym-dock-height);
  display: inline-flex;
  align-items: center;
}

.toolsPanel {
  width: 248px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.quickChipRow {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}

.chipBtn {
  height: 32px;
  padding: 0 10px;
  border-radius: 10px;
  border: 1px solid var(--ym-line);
  background: var(--ym-surface);
  color: var(--ym-ink);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;

  &:hover:not(:disabled) {
    background: var(--ym-raised);
  }

  &:disabled {
    opacity: 0.4;
    cursor: default;
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
}

.toggleRow {
  display: flex;
  gap: 6px;
}

.togglePill {
  flex: 1 1 0;
  height: 30px;
  padding: 0 10px;
  border-radius: 10px;
  border: 1px solid var(--ym-line);
  background: transparent;
  color: var(--ym-muted);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease;

  &:hover {
    color: var(--ym-ink);
    background: var(--ym-glass-surface);
  }

  &.toggleActive {
    background: var(--color-primary-alpha-900);
    border-color: var(--color-primary-alpha-600);
    color: var(--color-primary);
  }
}

.sliderGroup {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.sliderHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--ym-muted);
}

.miniResetBtn {
  padding: 2px 7px;
  border-radius: 6px;
  border: none;
  background: var(--ym-surface);
  color: var(--color-primary);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;

  &:disabled {
    opacity: 0.4;
    color: var(--ym-muted);
    cursor: default;
  }
}

.slider {
  width: 100%;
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
  .scrubberSeg {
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
