<template>
  <div
    ref="root"
    :class="[$style.root, { [$style.noBlur]: blurDegraded }]"
    :style="rootStyle"
    @contextmenu.stop.prevent="handleContextMenu"
  />
</template>

<script setup lang="ts">
import '@applemusic-like-lyrics/core/style.css'
import { LayoutReason, LyricPlayer } from '@applemusic-like-lyrics/core'
import type { LyricLineMouseEvent, OptimizeLyricOptions } from '@applemusic-like-lyrics/core'
import { onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { getCurrentTime } from '@renderer/plugins/player'
import { appSetting } from '@renderer/store/setting'
import { getHeavyRenderResumeAt, isWindowVisible, onHeavyRenderPause, onWindowFocus, onWindowSleep, onWindowWake } from '@renderer/core/windowLifecycle'
import {
  parseAmllLyric,
  type AmllLyricOptions,
  type AmllLyricSource,
} from './amllLyricAdapter'
import {
  installAmllPerfPatch,
  prepareAmllLyricGroups,
  restoreAmllPlayerVisibility,
} from './amllPerfPatch'

interface Props {
  musicId?: string
  source: AmllLyricSource
  nowPlayTime: number
  isPlaying: boolean
  visible?: boolean
  playbackRate: number
  lyricOffset: number
  tempOffset: number
  align: 'left' | 'center' | 'right'
  fontSize: number
  fontWeight: number
  fontFamily: string
  showTranslation: boolean
  showRomanization: boolean
  swapExtendedLyrics: boolean
  useWordLyrics: boolean
}

const props = withDefaults(defineProps<Props>(), {
  musicId: undefined,
  visible: true,
})
const emit = defineEmits<{
  ready: []
  error: [error: unknown]
  seek: [seconds: number]
  contextmenu: [eventInfo: MouseEvent]
  untimed: [lines: string[]]
}>()

const root = ref<HTMLElement | null>(null)
const rootStyle = ref<Record<string, string>>({})
const blurDegraded = ref(false)

let player: LyricPlayer | null = null
let animationFrame = 0
let lastFrameTime = 0
let estimatedPlayTime = 0
let lastSubmittedTimeMs = -1
let slowFrameStreak = 0
let hasFailed = false
let lyricLoadId = 0
let pausedUpdateUntil = 0
let bgGroups: LyricPlayer['currentLyricGroups'] = []
let delayedBackgroundLines = new WeakSet<object>()
let frozenBackgroundLines = new WeakSet<object>()
let normalizedAnimations = new WeakSet<Animation>()
let normalizedBgLines = new WeakSet<object>()
let resizeObserver: ResizeObserver | null = null
let resizeTimer: ReturnType<typeof setTimeout> | null = null
let resizeRaf = 0
let visibilityRestoreRaf = 0
let visibilityRestorePending = false
let heavyResumeTimer: ReturnType<typeof setTimeout> | null = null
let emptyClearTimer: ReturnType<typeof setTimeout> | null = null
let pendingVisualRelayout = false
let lastRootWidth = 0
let lastRootHeight = 0
let lastDriftSeekPerfMs = 0
let idleRecoveryPending = false

const isRenderActive = () => isWindowVisible.value && props.visible

const scheduleResizeCalc = () => {
  if (!props.visible) return
  if (resizeRaf) cancelAnimationFrame(resizeRaf)
  resizeRaf = requestAnimationFrame(() => {
    resizeRaf = 0
    if (!player || hasFailed || !props.visible) return
    const currentWidth = root.value?.clientWidth ?? 0
    const currentHeight = root.value?.clientHeight ?? 0
    if (currentWidth <= 0 || currentHeight <= 0) return
    if (visibilityRestorePending) {
      if (!restoreAmllPlayerVisibility(player)) return
      cancelVisibilityRestore()
      visibilityRestorePending = false
      pendingVisualRelayout = false
      syncVisibilityRestore(player)
      return
    }
    const coreSize = player.size
    const coreSizeStale = !coreSize || coreSize[0] <= 0 || coreSize[1] <= 0 ||
      Math.abs(coreSize[0] - currentWidth) > 1 || Math.abs(coreSize[1] - currentHeight) > 1
    if (coreSizeStale && !restoreAmllPlayerVisibility(player)) return
    const widthChanged = currentWidth > 0 && Math.abs(currentWidth - lastRootWidth) > 1
    const heightChanged = currentHeight > 0 && Math.abs(currentHeight - lastRootHeight) > 1
    const needVisual = pendingVisualRelayout
    pendingVisualRelayout = false
    if (!widthChanged && !heightChanged && !needVisual) return

    if (widthChanged || needVisual) {
      applyRootStyle()
      lastRootWidth = currentWidth
    }
    if (heightChanged) {
      lastRootHeight = currentHeight
    }
    player.calcLayout(needVisual ? LayoutReason.ConfigChange : LayoutReason.Resize)
    player.update(0)
  })
}

const handleResize = () => {
  if (resizeTimer) clearTimeout(resizeTimer)
  resizeTimer = setTimeout(() => {
    resizeTimer = null
    scheduleResizeCalc()
  }, 64)
}

const lrcOptimizeOptions: OptimizeLyricOptions = {
  normalizeSpaces: true,
  resetLineTimestamps: true,
  syncMainAndBackgroundLines: true,
  cleanUnintentionalOverlaps: true,
  tryAdvanceStartTime: false,
}

const ttmlOptimizeOptions: OptimizeLyricOptions = {
  normalizeSpaces: false,
  // TTML retains the parser's group timestamp: a main line starts when its earlier x-bg does.
  // The individual words still carry their own native timestamps for progressive highlighting.
  resetLineTimestamps: false,
  syncMainAndBackgroundLines: false,
  cleanUnintentionalOverlaps: false,
  tryAdvanceStartTime: false,
}

const getEffectiveTime = (time: number) => Math.round(
  time * 1000 + props.lyricOffset + props.tempOffset,
)

const stopAnimation = () => {
  if (!animationFrame) return
  cancelAnimationFrame(animationFrame)
  animationFrame = 0
  lastFrameTime = 0
}

const fail = (error: unknown) => {
  if (hasFailed) return
  hasFailed = true
  stopAnimation()
  cancelVisibilityRestore()
  visibilityRestorePending = false
  if (heavyResumeTimer) {
    clearTimeout(heavyResumeTimer)
    heavyResumeTimer = null
  }
  if (emptyClearTimer) {
    clearTimeout(emptyClearTimer)
    emptyClearTimer = null
  }
  bgGroups = []
  delayedBackgroundLines = new WeakSet<object>()
  frozenBackgroundLines = new WeakSet<object>()
  normalizedAnimations = new WeakSet<Animation>()
  normalizedBgLines = new WeakSet<object>()
  if (player) {
    removePlayerListeners(player)
    player.dispose()
    player = null
  }
  emit('error', error)
}

const getTextAlign = () => {
  if (props.align === 'center') return 'center'
  return props.align === 'right' ? 'right' : 'left'
}

const getWrapperAlignItems = () => {
  if (props.align === 'center') return 'center'
  return props.align === 'right' ? 'flex-end' : 'flex-start'
}

const applyRootStyle = () => {
  rootStyle.value = {
    '--amll-lp-color': 'var(--play-detail-text, #f4f7f8)',
    '--amll-lp-font-size': `${props.fontSize}rem`,
    '--amll-lp-font-weight': String(props.fontWeight),
    '--amll-lp-font-family': props.fontFamily || 'inherit',
    '--amll-lp-width': '100%',
    '--lyric-line-padding-x': '1em',
    '--amll-lp-line-padding-x': '1em',
    '--amll-lp-hover-bg-color': 'rgba(255, 255, 255, .09)',
    '--amll-text-align': getTextAlign(),
    '--amll-wrapper-align': getWrapperAlignItems(),
  }
}

const updateVisualConfig = () => {
  applyRootStyle()
  if (!player) return
  player.setAlignAnchor('center')
  player.setAlignPosition(0.34)
  pendingVisualRelayout = true
  handleResize()
  const fontsReady = typeof document !== 'undefined' ? document.fonts?.ready : undefined
  if (props.fontFamily.includes('__LX_Lyric_Composite_') && fontsReady !== undefined) {
    void fontsReady.then(() => {
      if (!player || hasFailed) return
      pendingVisualRelayout = true
      handleResize()
    })
  }
}

const syncCurrentTime = (isSeek = false) => {
  if (!player) return
  const currentTime = getEffectiveTime(estimatedPlayTime)
  let submittedTime = currentTime
  if (isSeek) {
    lastSubmittedTimeMs = currentTime
    player.setCurrentTime(currentTime, true)
  } else if (props.isPlaying) {
    submittedTime = lastSubmittedTimeMs >= 0 ? Math.max(lastSubmittedTimeMs, currentTime) : currentTime
    lastSubmittedTimeMs = submittedTime
    player.setCurrentTime(submittedTime, false)
  } else {
    lastSubmittedTimeMs = currentTime
    player.setCurrentTime(currentTime, false)
  }
  if (!bgGroups.length) {
    player.update(0)
    return
  }
  syncBackgroundLinePlayback(submittedTime)
  player.update(0)
  syncBackgroundLinePlayback(submittedTime)
}

interface AmllAnimationWord {
  elementAnimations?: Animation[]
}

interface AmllMaskAnimator {
  setCurrentTime: (time: number, shouldPlay?: boolean) => void
  pause: () => void
  resume?: () => void
  animations?: Animation[]
}

interface AmllLineInternals {
  built?: boolean
  splittedWords?: AmllAnimationWord[]
  maskAnimator?: AmllMaskAnimator
}

const getLineInternals = (line: object) => line as AmllLineInternals

const normalizeBackgroundAnimationDelays = (bgLine: object) => {
  if (normalizedBgLines.has(bgLine)) return false
  const lineInternals = getLineInternals(bgLine)
  const words = lineInternals.splittedWords
  if (!words?.length) return false

  let changed = false
  for (const word of words) {
    for (const animation of word.elementAnimations ?? []) {
      if (normalizedAnimations.has(animation)) continue
      normalizedAnimations.add(animation)
      const delay = animation.effect?.getComputedTiming().delay
      if (typeof delay == 'number' && delay < 0) animation.effect?.updateTiming({ delay: 0 })
      changed = true
    }
  }
  if (lineInternals.built) normalizedBgLines.add(bgLine)

  return changed
}

const isAnyBackgroundAnimationRunning = (bgLine: object) => {
  const lineInternals = getLineInternals(bgLine)
  for (const animation of lineInternals.maskAnimator?.animations ?? []) {
    if (animation.playState === 'running') return true
  }
  const words = lineInternals.splittedWords
  if (!words?.length) return false
  for (const word of words) {
    for (const animation of word.elementAnimations ?? []) {
      if (animation.playState === 'running') return true
    }
  }
  return false
}

const setBackgroundAnimationsBeforeStart = (bgLine: object) => {
  const line = bgLine as {
    getElement: () => HTMLElement
    pause: () => void
  }
  line.pause()

  const element = line.getElement()
  element.classList.remove('FmKaba_active')
  element.firstElementChild?.classList.remove('FmKaba_active')

  const lineInternals = getLineInternals(bgLine)
  for (const word of lineInternals.splittedWords ?? []) {
    for (const animation of word.elementAnimations ?? []) {
      animation.pause()
      const delay = animation.effect?.getComputedTiming().delay
      animation.currentTime = typeof delay == 'number' && delay < 0 ? delay : 0
    }
  }

  lineInternals.maskAnimator?.setCurrentTime(0, false)
  lineInternals.maskAnimator?.pause()
}

const setBackgroundWrapperBeforeStart = (group: typeof player extends null ? never : NonNullable<typeof player>['currentLyricGroups'][number], bgLine: object) => {
  // The background line is visible with the main line, but it must not slide
  // in before its own first word timestamp.
  group.bgSlideY.setPosition(0)
  group.bgSlideY.setTargetPosition(0)

  const element = (bgLine as { getElement: () => HTMLElement }).getElement()
  const wrapper = element.parentElement
  if (!wrapper?.classList.contains('FmKaba_bgWrapper')) return
  wrapper.classList.remove('FmKaba_bgWrapperHidden')
  wrapper.classList.add('FmKaba_bgWrapperActive')
}

const releaseBackgroundWrapper = (group: typeof player extends null ? never : NonNullable<typeof player>['currentLyricGroups'][number], bgLine: object, currentTime: number) => {
  group.bgSlideY.setPosition(0)
  group.bgSlideY.setTargetPosition(0)

  const line = bgLine as {
    getElement: () => HTMLElement
    enable: (time?: number, shouldPlay?: boolean) => void
  }
  const wrapper = line.getElement().parentElement
  if (wrapper?.classList.contains('FmKaba_bgWrapper')) {
    wrapper.classList.remove('FmKaba_bgWrapperHidden')
    wrapper.classList.add('FmKaba_bgWrapperActive')
  }
  line.enable(currentTime, props.isPlaying)
}

// AMLL groups background vocals with their main line. Core therefore enables
// both animations when the main line becomes active, while a TTML background
// line can have its own later word timestamps. Keep the background text visible
// but frozen until its first word is due, then resume from the real time.
const syncBackgroundLinePlayback = (currentTime: number) => {
  if (!player || hasFailed || !bgGroups.length) return

  for (const group of bgGroups) {
    const bgLine = group.bgLine
    if (!bgLine) continue

    const line = bgLine.getLine()
    const backgroundStartTime = line.words[0]?.startTime ?? line.startTime
    const normalizedNow = normalizeBackgroundAnimationDelays(bgLine)

    if (!group.isActive) continue

    if (currentTime < backgroundStartTime) {
      const lineInternals = getLineInternals(bgLine)
      const isBuilt = Boolean(lineInternals.built)
      if (!isBuilt || !frozenBackgroundLines.has(bgLine) || isAnyBackgroundAnimationRunning(bgLine)) {
        if (isBuilt) frozenBackgroundLines.add(bgLine)
        delayedBackgroundLines.add(bgLine)
        setBackgroundAnimationsBeforeStart(bgLine)
        setBackgroundWrapperBeforeStart(group, bgLine)
      }
      continue
    }

    frozenBackgroundLines.delete(bgLine)
    if (delayedBackgroundLines.has(bgLine)) {
      delayedBackgroundLines.delete(bgLine)
      releaseBackgroundWrapper(group, bgLine, currentTime)
    } else if (normalizedNow) {
      // The line may have been built after the group was first enabled. Reapply
      // the current time once so its newly-created animations use native TTML
      // timestamps instead of the group's activation time.
      void bgLine.enable(currentTime, props.isPlaying)
    }
  }
}

const snapToLiveTime = (targetTimeSec: number) => {
  if (!player || hasFailed) return
  estimatedPlayTime = targetTimeSec
  const effectiveTime = getEffectiveTime(estimatedPlayTime)
  lastSubmittedTimeMs = effectiveTime
  player.resetScroll()
  player.setCurrentTime(effectiveTime, true)
  player.calcLayout(LayoutReason.RebuildView)
  player.update(0)
  syncBackgroundLinePlayback(effectiveTime)
}

const stepPlayerPhysics = (deltaMs: number) => {
  if (!player || deltaMs <= 0) return
  // AMLL core clamps each update() call to MAX_FRAME_DELTA=100ms;
  // sub-stepping preserves real-time spring speed even during transient low-FPS frames.
  let remaining = Math.min(deltaMs, 450)
  while (remaining > 0) {
    const step = Math.min(100, remaining)
    player.update(step)
    remaining -= step
  }
}

const animationTick = (time: number) => {
  if (!player || hasFailed || !isRenderActive() || (!props.isPlaying && time >= pausedUpdateUntil)) {
    animationFrame = 0
    lastFrameTime = 0
    return
  }
  if (time < getHeavyRenderResumeAt()) {
    animationFrame = 0
    lastFrameTime = 0
    scheduleHeavyResume()
    return
  }

  try {
    const rawDelta = lastFrameTime ? Math.max(0, time - lastFrameTime) : 0
    lastFrameTime = time
    if (props.isPlaying) {
      const rate = Math.max(props.playbackRate, 0)
      let currentTime: number
      if (rawDelta > 450) {
        // rAF just recovered from background throttling/freeze; snap to the live
        // audio clock in a single frame instead of letting the spring chase lines.
        snapToLiveTime(getCurrentTime())
        currentTime = getEffectiveTime(estimatedPlayTime)
      } else {
        const liveTime = getCurrentTime()
        const diff = liveTime - estimatedPlayTime
        if (Math.abs(diff) > 1.5) {
          snapToLiveTime(liveTime)
          currentTime = getEffectiveTime(estimatedPlayTime)
        } else if (Math.abs(diff) > 0.6) {
          estimatedPlayTime = liveTime
          syncCurrentTime(true)
          stepPlayerPhysics(rawDelta * rate)
          currentTime = getEffectiveTime(estimatedPlayTime)
        } else {
          // Only the spring physics step is clamped; the playback clock must always
          // advance by the real elapsed time or a stalled frame permanently desyncs it.
          const prevEstimated = estimatedPlayTime
          const stepSec = rawDelta / 1000 * rate
          estimatedPlayTime += stepSec
          if (diff > 0.03) {
            estimatedPlayTime += Math.min(diff * 0.15, stepSec * 0.5)
          } else if (diff < -0.03) {
            // Soften forward advance only; never rewind the lyric clock.
            estimatedPlayTime = Math.max(prevEstimated, estimatedPlayTime + Math.max(diff * 0.1, -stepSec * 0.3))
          }
          const rawTimeMs = getEffectiveTime(estimatedPlayTime)
          const safeTimeMs = lastSubmittedTimeMs >= 0 ? Math.max(lastSubmittedTimeMs, rawTimeMs) : rawTimeMs
          lastSubmittedTimeMs = safeTimeMs
          player.setCurrentTime(safeTimeMs, false)
          currentTime = safeTimeMs
          stepPlayerPhysics(rawDelta * rate)
        }
      }
      if (rawDelta > 0 && rawDelta <= 450 && !blurDegraded.value) {
        if (rawDelta > 55) {
          slowFrameStreak++
          if (slowFrameStreak >= 10) {
            // A sustained <18 FPS frame budget means the compositor is thrashing
            // on the per-line blur passes: drop blur for the rest of this session.
            blurDegraded.value = true
            player.setEnableBlur(false)
          }
        } else if (rawDelta < 40) {
          slowFrameStreak = 0
        }
      }
      syncBackgroundLinePlayback(currentTime)
    } else {
      // AMLL's scroll gestures update spring targets synchronously, but the
      // targets still need update() frames while the playback is paused.
      player.update(Math.min(100, rawDelta))
    }
    animationFrame = requestAnimationFrame(animationTick)
  } catch (error) {
    fail(error)
  }
}

const startAnimation = () => {
  if (animationFrame || !player || hasFailed || !isRenderActive()) return
  lastFrameTime = 0
  animationFrame = requestAnimationFrame(animationTick)
}

const scheduleHeavyResume = () => {
  if (heavyResumeTimer) {
    clearTimeout(heavyResumeTimer)
    heavyResumeTimer = null
  }
  const delay = Math.max(0, getHeavyRenderResumeAt() - performance.now()) + 16
  heavyResumeTimer = setTimeout(() => {
    heavyResumeTimer = null
    if (!player || hasFailed || !isRenderActive()) return
    if (performance.now() < getHeavyRenderResumeAt()) {
      scheduleHeavyResume()
      return
    }
    try {
      estimatedPlayTime = getCurrentTime()
      syncCurrentTime(false)
      if (props.isPlaying) startAnimation()
    } catch (error) {
      fail(error)
    }
  }, delay)
}

const wakePausedScrollAnimation = () => {
  if (props.isPlaying || !player || hasFailed || !isRenderActive()) return
  pausedUpdateUntil = performance.now() + 900
  startAnimation()
}

const syncPlayingState = () => {
  if (!player || hasFailed) return
  try {
    if (props.isPlaying && isRenderActive()) {
      const liveTime = getCurrentTime()
      const liveDiff = Math.abs(liveTime - estimatedPlayTime)
      if (liveDiff > 1.5) {
        snapToLiveTime(liveTime)
      } else if (liveDiff > 0.35) {
        estimatedPlayTime = liveTime
        const seekTime = getEffectiveTime(estimatedPlayTime)
        lastSubmittedTimeMs = seekTime
        player.setCurrentTime(seekTime, true)
      }
      player.resume()
      const currentTime = getEffectiveTime(estimatedPlayTime)
      syncBackgroundLinePlayback(currentTime)
      player.update(0)
      syncBackgroundLinePlayback(currentTime)
      startAnimation()
    } else {
      player.pause()
      pausedUpdateUntil = 0
      stopAnimation()
      if (props.visible) {
        const currentTime = getEffectiveTime(estimatedPlayTime)
        syncBackgroundLinePlayback(currentTime)
        player.update(0)
        syncBackgroundLinePlayback(currentTime)
      }
    }
  } catch (error) {
    fail(error)
  }
}

const cancelVisibilityRestore = () => {
  if (!visibilityRestoreRaf) return
  cancelAnimationFrame(visibilityRestoreRaf)
  visibilityRestoreRaf = 0
}

const syncVisibilityRestore = (currentPlayer: LyricPlayer) => {
  lastRootWidth = root.value?.clientWidth ?? 0
  lastRootHeight = root.value?.clientHeight ?? 0
  estimatedPlayTime = props.isPlaying ? getCurrentTime() : props.nowPlayTime
  const effectiveTime = getEffectiveTime(estimatedPlayTime)
  lastSubmittedTimeMs = effectiveTime
  currentPlayer.resetScroll()
  currentPlayer.setCurrentTime(effectiveTime, true)
  currentPlayer.calcLayout(LayoutReason.RebuildView)
  currentPlayer.update(0)
  syncBackgroundLinePlayback(effectiveTime)
  syncPlayingState()
}

const scheduleVisibilityRestore = (retry = 0) => {
  cancelVisibilityRestore()
  visibilityRestorePending = true
  // Wait one frame so `v-show` has removed `display: none` and layout is real.
  visibilityRestoreRaf = requestAnimationFrame(() => {
    visibilityRestoreRaf = 0
    if (!player || hasFailed || !props.visible) return
    try {
      if (!restoreAmllPlayerVisibility(player)) {
        if (retry < 1) {
          scheduleVisibilityRestore(retry + 1)
          return
        }
        handleResize()
        return
      }
      visibilityRestorePending = false
      syncVisibilityRestore(player)
    } catch (error) {
      fail(error)
    }
  })
}

const clearLyricDisplay = (currentPlayer: LyricPlayer) => {
  stopAnimation()
  lastSubmittedTimeMs = -1
  bgGroups = []
  delayedBackgroundLines = new WeakSet<object>()
  frozenBackgroundLines = new WeakSet<object>()
  normalizedAnimations = new WeakSet<Animation>()
  currentPlayer.pause()
  currentPlayer.setLyricLines([], 0)
  currentPlayer.update(0)
}

const loadLyric = async() => {
  if (hasFailed) {
    try {
      createPlayer()
      updateVisualConfig()
    } catch (error) {
      fail(error)
      return
    }
  }
  const currentPlayer = player
  if (!currentPlayer) return
  const currentLoadId = ++lyricLoadId
  if (emptyClearTimer) {
    clearTimeout(emptyClearTimer)
    emptyClearTimer = null
  }

  if (!props.source.ttml?.trim() && !props.source.lrc && !props.source.lxlrc) {
    // Wait briefly for cached lyrics from SQLite on track switch so cached
    // switches transition directly without a blank-clear + double-layout cycle.
    emptyClearTimer = setTimeout(() => {
      emptyClearTimer = null
      if (player !== currentPlayer || currentLoadId !== lyricLoadId || hasFailed) return
      clearLyricDisplay(currentPlayer)
    }, 45)
    return
  }

  try {
    const options: AmllLyricOptions = {
      useWordLyrics: props.useWordLyrics,
      showTranslation: props.showTranslation,
      showRomanization: props.showRomanization,
      swapExtendedLyrics: props.swapExtendedLyrics,
      allowBorrowedTranslation: appSetting['lyric.autoMatchTranslation'],
    }
    const parsed = parseAmllLyric(props.source, options)

    if (!parsed.lines.length) {
      if (parsed.untimedLines.length) {
        clearLyricDisplay(currentPlayer)
        emit('untimed', parsed.untimedLines)
        return
      }
      fail(new Error('No valid lyric lines'))
      return
    }

    estimatedPlayTime = props.nowPlayTime
    lastSubmittedTimeMs = -1
    slowFrameStreak = 0
    delayedBackgroundLines = new WeakSet<object>()
    frozenBackgroundLines = new WeakSet<object>()
    normalizedAnimations = new WeakSet<Animation>()
    normalizedBgLines = new WeakSet<object>()
    currentPlayer.setLyricProcessConfig({
      optimizeOptions: parsed.format == 'ttml' ? ttmlOptimizeOptions : lrcOptimizeOptions,
    })
    currentPlayer.setLyricLines(parsed.lines, getEffectiveTime(estimatedPlayTime))
    lastSubmittedTimeMs = getEffectiveTime(estimatedPlayTime)
    prepareAmllLyricGroups(currentPlayer)
    bgGroups = currentPlayer.currentLyricGroups.filter(group => Boolean(group.bgLine))
    lastRootWidth = root.value?.clientWidth ?? 0
    lastRootHeight = root.value?.clientHeight ?? 0
    currentPlayer.calcLayout(LayoutReason.RebuildView)
    if (player !== currentPlayer || currentLoadId !== lyricLoadId || hasFailed) return
    // 仅当首帧布局时容器尺寸尚未就绪（如 PlayDetail 刚展开）才延迟二次重排
    if (!root.value || root.value.clientWidth === 0 || root.value.clientHeight === 0) {
      await new Promise<void>(resolve => setTimeout(resolve, 0))
      if (player !== currentPlayer || currentLoadId !== lyricLoadId || hasFailed) return
      lastRootWidth = root.value?.clientWidth ?? 0
      lastRootHeight = root.value?.clientHeight ?? 0
      currentPlayer.calcLayout(LayoutReason.Resize)
    }
    currentPlayer.update(0)
    syncPlayingState()
    emit('ready')
  } catch (error) {
    fail(error)
  }
}

const handleLineClick = (event: Event) => {
  if (!(event instanceof MouseEvent)) return
  const lyricEvent = event as LyricLineMouseEvent
  if (lyricEvent.lineIndex < 0 || !lyricEvent.line) return

  const line = lyricEvent.line.getLine()
  const offset = props.lyricOffset + props.tempOffset
  const startTime = line.words[0]?.startTime ?? line.startTime
  if (!Number.isFinite(startTime)) return
  const seconds = Math.max(0, (startTime - offset) / 1000)

  // Emit the seek first: the Rust audio IPC must not wait behind local layout/style writes.
  emit('seek', seconds)
  player?.resetScroll()
  estimatedPlayTime = seconds
  syncCurrentTime(true)
  if (!props.isPlaying && isRenderActive()) {
    pausedUpdateUntil = performance.now() + 900
    startAnimation()
  }
}

const handleContextMenu = (event: Event) => {
  if (!(event instanceof MouseEvent)) return
  if (event.target instanceof Element && event.target.closest('[data-amll-role="line-wrapper"]')) return
  emit('contextmenu', event)
}

const handleLineContextMenu = (event: Event) => {
  if (!(event instanceof MouseEvent)) return
  emit('contextmenu', event)
}

const removePlayerListeners = (currentPlayer: LyricPlayer) => {
  currentPlayer.removeEventListener('line-click', handleLineClick)
  currentPlayer.removeEventListener('line-contextmenu', handleLineContextMenu)
  currentPlayer.getElement().removeEventListener('wheel', wakePausedScrollAnimation)
  currentPlayer.getElement().removeEventListener('touchstart', wakePausedScrollAnimation)
  currentPlayer.getElement().removeEventListener('touchmove', wakePausedScrollAnimation)
}

const createPlayer = () => {
  if (!root.value) throw new Error('AMLL lyric root is unavailable')
  hasFailed = false
  const nextPlayer = new LyricPlayer()
  player = nextPlayer
  nextPlayer.setEnableAutoSeekDetection(false)
  installAmllPerfPatch(nextPlayer)
  root.value.appendChild(nextPlayer.getElement())
  nextPlayer.addEventListener('line-click', handleLineClick)
  nextPlayer.addEventListener('line-contextmenu', handleLineContextMenu)
  nextPlayer.getElement().addEventListener('wheel', wakePausedScrollAnimation, { passive: true })
  nextPlayer.getElement().addEventListener('touchstart', wakePausedScrollAnimation, { passive: true })
  nextPlayer.getElement().addEventListener('touchmove', wakePausedScrollAnimation, { passive: true })
  return nextPlayer
}

let removeWindowSleepListener: (() => void) | null = null
let removeWindowWakeListener: (() => void) | null = null
let removeWindowFocusListener: (() => void) | null = null
let removeHeavyPauseListener: (() => void) | null = null

onMounted(() => {
  try {
    createPlayer()
    if (typeof ResizeObserver !== 'undefined' && root.value) {
      resizeObserver = new ResizeObserver(() => {
        handleResize()
      })
      resizeObserver.observe(root.value)
    } else {
      window.addEventListener('resize', handleResize)
    }
    removeWindowSleepListener = onWindowSleep(() => {
      idleRecoveryPending = true
      slowFrameStreak = 0
      stopAnimation()
      player?.pause()
    })
    removeWindowWakeListener = onWindowWake(() => {
      const liveTime = getCurrentTime()
      estimatedPlayTime = liveTime
      if (!player || hasFailed || !props.visible) return
      idleRecoveryPending = false
      restoreAmllPlayerVisibility(player)
      snapToLiveTime(liveTime)
      syncPlayingState()
    })
    removeWindowFocusListener = onWindowFocus(() => {
      if (!player || hasFailed || !isRenderActive()) return
      const liveTime = getCurrentTime()
      if (idleRecoveryPending || Math.abs(liveTime - estimatedPlayTime) > 0.35) {
        idleRecoveryPending = false
        snapToLiveTime(liveTime)
      }
    })
    removeHeavyPauseListener = onHeavyRenderPause(() => {
      stopAnimation()
      scheduleHeavyResume()
    })
    updateVisualConfig()
    void loadLyric()
  } catch (error) {
    fail(error)
  }
})

watch(
  () => [
    props.musicId,
    props.source.lrc,
    props.source.tlrc,
    props.source.rlrc,
    props.source.lxlrc,
    props.source.ttml,
    props.showTranslation,
    props.showRomanization,
    props.swapExtendedLyrics,
    props.useWordLyrics,
    appSetting['lyric.autoMatchTranslation'],
  ],
  loadLyric,
)

watch(
  () => [props.nowPlayTime, props.lyricOffset, props.tempOffset],
  ([time, lyricOffset, tempOffset], previous) => {
    if (!player || hasFailed) return
    const previousTime = previous?.[0] ?? time
    const offsetChanged = lyricOffset !== previous?.[1] || tempOffset !== previous?.[2]
    const isSeek = offsetChanged || Math.abs(time - previousTime) > 0.75
    const drift = Math.abs(time - estimatedPlayTime)

    if (!isRenderActive()) {
      estimatedPlayTime = time
      return
    }

    // Normal playback is driven by animationTick; ignore 220ms timeupdate chatter
    // unless it represents a real seek or a large desync.
    if (props.isPlaying && animationFrame && !isSeek && drift <= 0.6) return

    // Recover the animation loop if it was stopped during a heavy-render pause
    // whose resume timer fired early (or the loop was dropped while playing).
    if (props.isPlaying && !animationFrame && performance.now() >= getHeavyRenderResumeAt()) {
      startAnimation()
    }

    const isDriftCorrection = !isSeek && drift > 0.6
    if (isDriftCorrection) {
      const nowPerf = performance.now()
      if (nowPerf - lastDriftSeekPerfMs < 500) return
      lastDriftSeekPerfMs = nowPerf
    }

    if (isSeek || !props.isPlaying || !animationFrame || drift > 0.6) {
      if (!isSeek && drift > 1.5) {
        snapToLiveTime(time)
      } else {
        estimatedPlayTime = time
        syncCurrentTime(isSeek || isDriftCorrection)
      }
    }
  },
)

watch(() => props.isPlaying, syncPlayingState)
watch(() => props.visible, visible => {
  if (!visible) {
    cancelVisibilityRestore()
    visibilityRestorePending = false
    slowFrameStreak = 0
    stopAnimation()
    player?.pause()
    return
  }
  scheduleVisibilityRestore()
})
watch(() => [props.align, props.fontSize, props.fontWeight, props.fontFamily], updateVisualConfig)

onBeforeUnmount(() => {
  if (removeWindowSleepListener) {
    removeWindowSleepListener()
    removeWindowSleepListener = null
  }
  if (removeWindowWakeListener) {
    removeWindowWakeListener()
    removeWindowWakeListener = null
  }
  if (removeWindowFocusListener) {
    removeWindowFocusListener()
    removeWindowFocusListener = null
  }
  if (removeHeavyPauseListener) {
    removeHeavyPauseListener()
    removeHeavyPauseListener = null
  }
  if (resizeObserver) {
    resizeObserver.disconnect()
    resizeObserver = null
  } else {
    window.removeEventListener('resize', handleResize)
  }
  if (resizeTimer) {
    clearTimeout(resizeTimer)
    resizeTimer = null
  }
  if (resizeRaf) {
    cancelAnimationFrame(resizeRaf)
    resizeRaf = 0
  }
  cancelVisibilityRestore()
  visibilityRestorePending = false
  if (heavyResumeTimer) {
    clearTimeout(heavyResumeTimer)
    heavyResumeTimer = null
  }
  if (emptyClearTimer) {
    clearTimeout(emptyClearTimer)
    emptyClearTimer = null
  }
  stopAnimation()
  bgGroups = []
  delayedBackgroundLines = new WeakSet<object>()
  frozenBackgroundLines = new WeakSet<object>()
  normalizedAnimations = new WeakSet<Animation>()
  normalizedBgLines = new WeakSet<object>()
  rootStyle.value = {}
  if (!player) return
  removePlayerListeners(player)
  player.dispose()
  player = null
})
</script>

<style lang="less" module>
.root {
  position: relative;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  contain: strict;
  isolation: isolate;
  text-align: var(--amll-text-align, left);
  -webkit-mask-image: linear-gradient(transparent 0%, #fff 8%, #fff 92%, transparent 100%);

  :global(.amll-lyric-player) {
    position: absolute;
    inset: 0;
    padding: 1vh 0 2vh;
    text-align: var(--amll-text-align, left);
    font-family: var(--amll-lp-font-family, inherit);
    font-weight: var(--amll-lp-font-weight, 400);
    mix-blend-mode: normal;
    color: var(--play-detail-text, #f4f7f8);
  }

  :global(.amll-lyric-player [data-amll-role="line-wrapper"]) {
    align-items: var(--amll-wrapper-align, flex-start);
    gap: .3em;
    padding: .4em var(--lyric-line-padding-x, 1em);
    text-align: var(--amll-text-align, left);
    font-family: var(--amll-lp-font-family, inherit);
    font-weight: var(--amll-lp-font-weight, 400);
    cursor: pointer;
    pointer-events: auto;
    contain: layout style;
  }

  &.noBlur :global(.amll-lyric-player [data-amll-role="line-wrapper"]) {
    filter: none !important;
  }

  // 统一由 WAAPI 在逐字唱到时按需错峰提升合成层，严禁在切行瞬间批量切换 will-change 制造 GPU 图层创建尖峰
  :global(.amll-lyric-player [data-amll-role="main"] > span),
  :global(.amll-lyric-player [data-amll-role="main"] span.FmKaba_emphasizeWrapper),
  :global(.amll-lyric-player [data-amll-role="main"] .FmKaba_emphasize > span) {
    will-change: auto;
  }

  // 非强调词默认内层 span 无 padding，mask-image 会按 border-box 裁掉 y/g/p/q/j 等下行部；对称扩充绘制区且不改变排版尺寸
  :global(.amll-lyric-player [data-amll-role="main"] span.FmKaba_emphasizeWrapper > span:not(.FmKaba_emphasize)) {
    margin: -.4em;
    padding: .4em;
  }

  :global(.amll-lyric-player [data-amll-role="main"]),
  :global(.amll-lyric-player [data-amll-role="translation"]),
  :global(.amll-lyric-player [data-amll-role="romanization"]),
  :global(.amll-lyric-player .FmKaba_lyricBgLine) {
    // Let the line's native alignment flow into its main and extended text.
    // AMLL uses the parent line's right alignment for duet lyrics.
    text-align: inherit !important;
    text-shadow: 0 1px 3px rgba(0, 0, 0, .72);
  }

  :global(.amll-lyric-player .FmKaba_lyricBgLine) {
    opacity: .68;
    color: var(--play-detail-text-muted, rgba(235, 242, 247, .84));
  }

  :global(.amll-lyric-player [data-amll-role="translation"]),
  :global(.amll-lyric-player [data-amll-role="romanization"]) {
    opacity: .74;
    color: var(--play-detail-text-muted, rgba(235, 242, 247, .88));
    // AMLL's default min-size keeps translations at 10px, which prevents the detail-page size control from scaling them.
    font-size: .5em;
    margin-top: .15em;
  }

  // Keep the native duet alignment on the line itself; child text inherits it.
  :global(.amll-lyric-player .FmKaba_lyricDuetLine) {
    text-align: right !important;
  }

  // Restore AMLL's duet geometry after the detail-page reading-column overrides.
  :global(.amll-lyric-player.FmKaba_hasDuetLine [data-amll-role="line"]:not(.FmKaba_lyricDuetLine)) {
    padding-right: 15%;
  }

  :global(.amll-lyric-player.FmKaba_hasDuetLine .FmKaba_lyricDuetLine) {
    padding-left: 15%;
  }

  :global(.amll-lyric-player.FmKaba_hasDuetLine [data-amll-role="line-wrapper"].FmKaba_isDuetWrapper) {
    align-items: flex-end;
  }

  :global(.amll-lyric-player.FmKaba_hasDuetLine [data-amll-role="line-wrapper"].FmKaba_isDuetWrapper .FmKaba_bgWrapper) {
    transform-origin: 100% 0;
  }

  :global(.amll-lyric-player.FmKaba_hasDuetLine [data-amll-role="line-wrapper"].FmKaba_isDuetWrapper .FmKaba_bgWrapperTop) {
    transform-origin: 100% 100%;
  }
}
</style>
