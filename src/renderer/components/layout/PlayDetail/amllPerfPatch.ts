import { LyricPlayer } from '@applemusic-like-lyrics/core'

/**
 * Minimal performance / correctness patch layer for
 * `@applemusic-like-lyrics/core@0.7.2`.
 *
 * `0.7.2` already ships native dirty-checked group styling, off-screen DOM
 * attach/detach, duet wrapper classes and a mostly clean `dispose()`. Only the
 * remaining gaps are patched here:
 *
 * 1. `DomLyricPlayer.dispose()` still leaks `resizeObserver` & `currentLyricGroups`.
 * 2. `BottomLineEl` writes `innerHTML` every frame even when already empty.
 * 3. Background vocal lines start sweeping before their own first word timestamp.
 * 4. Upstream PR #653: reversed word float / emphasize animations keep running
 *    after `disable()`.
 * 5. `0.7.2` core has no zero-size guard: when the container becomes
 *    `display: none` (`0×0`), its ResizeObserver stamps `heights[i] = 0` /
 *    `isMeasured[i] = 1`, collapses `prefixSums`, clamps `scrollEngine.offset`
 *    at `containerHeight = 0` and detaches every line via `isInRenderRange()`.
 *    All size-sensitive entry points are therefore guarded here and an explicit
 *    visibility restore helper is exported.
 * 6. `0.7.2` writes literal `blur(0.00px)` on zero-blur line wrappers, forcing a
 *    redundant Chromium GPU filter RenderPass for every visible line.
 * 7. `LyricLineEl.measureWords()` reads `paddingLeft` from only the first word
 *    and applies it to every word; per-word measurement is required because
 *    non-emphasized words use `.4em` padding while emphasized words use `1em`.
 */

const ACTIVE_CLASS = 'FmKaba_active'
const FLOAT_WORD_ID = 'float-word'
const EMPHASIZE_FLOAT_ID = 'emphasize-word-float-only'
const EMPHASIZE_WORD_ID = 'emphasize-word'
const EMPHASIZE_REVERSE_DURATION_MS = 250
const MAX_SETTLE_MS = 1200
const BACKGROUND_OVERSCAN_PX = 240

type TimerId = ReturnType<typeof setTimeout>

interface LineWordInternal {
  mainElement?: HTMLElement | null
  width?: number
  height?: number
  padding?: number
  elementAnimations?: Animation[]
}

interface MaskAnimatorInternal {
  setCurrentTime: (time: number, shouldPlay?: boolean) => void
  pause: () => void
}

interface LyricLineInternal {
  element: HTMLElement
  lyricPlayer: {
    getCurrentTime: () => number
  }
  lyricLine?: {
    startTime: number
    isBG?: boolean
    words?: Array<{ startTime: number }>
  }
  splittedWords?: LineWordInternal[]
  isEnabled?: boolean
  maskAnimator?: MaskAnimatorInternal
}

interface LayoutCalculatorInternal {
  setLineHeight?: (index: number, height: number) => void
  updateUnmeasuredHeights?: (defaultHeight: number) => void
}

interface LineGroupInternal {
  element?: HTMLElement
}

interface PlayerInternal {
  currentLyricGroups: Array<{ mainLine?: object }>
  resizeObserver?: ResizeObserver
  getBottomLineElement?: () => HTMLElement
  getElement?: () => HTMLElement
  size?: [number, number]
  isPageVisible?: boolean
  defaultLineHeight?: number
  layoutCalculator?: LayoutCalculatorInternal
  calcLayout?: (reason: unknown) => void
  onResize?: () => void
  update?: (delta?: number) => void
}

const patchedLineProtos = new WeakSet<object>()
const patchedGroupProtos = new WeakSet<object>()
const patchedBottomElements = new WeakSet<Element>()
const patchedCalculatorProtos = new WeakSet<object>()
const patchedPlayerMethods = new WeakMap<object, Set<string>>()

/** Walk the prototype chain and return the exact prototype owning `methodName`. */
const findMethodOwner = (instance: object, methodName: string): Record<string, any> | null => {
  let proto = Object.getPrototypeOf(instance) as object | null
  while (proto && proto !== Object.prototype) {
    if (Object.prototype.hasOwnProperty.call(proto, methodName)) return proto as Record<string, any>
    proto = Object.getPrototypeOf(proto) as object | null
  }
  return null
}

const hasRenderableSize = (player: object): boolean => {
  const size = (player as PlayerInternal).size
  return Boolean(size && Number.isFinite(size[0]) && Number.isFinite(size[1]) && size[0] > 0 && size[1] > 0)
}

const lineCleanupTimers = new WeakMap<object, TimerId>()
const playerCleanupTimers = new WeakMap<object, Set<TimerId>>()

const cancelLineCleanup = (line: LyricLineInternal) => {
  const timer = lineCleanupTimers.get(line)
  if (timer === undefined) return
  clearTimeout(timer)
  lineCleanupTimers.delete(line)
  playerCleanupTimers.get(line.lyricPlayer as unknown as object)?.delete(timer)
}

const scheduleLineCleanup = (
  line: LyricLineInternal,
  delayMs: number,
  reversed: Animation[],
) => {
  cancelLineCleanup(line)
  const player = line.lyricPlayer as unknown as object
  const timer = setTimeout(() => {
    if (lineCleanupTimers.get(line) === timer) lineCleanupTimers.delete(line)
    playerCleanupTimers.get(player)?.delete(timer)
    if (line.isEnabled) return
    for (const animation of reversed) {
      if (animation.playState !== 'running') continue
      animation.cancel()
    }
  }, delayMs)

  lineCleanupTimers.set(line, timer)
  let timers = playerCleanupTimers.get(player)
  if (!timers) {
    timers = new Set<TimerId>()
    playerCleanupTimers.set(player, timers)
  }
  timers.add(timer)
}

const clearPlayerCleanupTimers = (player: object) => {
  const timers = playerCleanupTimers.get(player)
  if (!timers) return
  for (const timer of timers) clearTimeout(timer)
  timers.clear()
  playerCleanupTimers.delete(player)
}

const getBgLineStartTime = (line: LyricLineInternal): number | null => {
  if (!line.lyricLine?.isBG) return null
  return line.lyricLine.words?.[0]?.startTime ?? line.lyricLine.startTime ?? null
}

const freezeBgLineBeforeStart = (line: LyricLineInternal) => {
  line.element.classList.remove(ACTIVE_CLASS)
  line.element.firstElementChild?.classList.remove(ACTIVE_CLASS)

  for (const word of line.splittedWords ?? []) {
    for (const animation of word.elementAnimations ?? []) {
      const delay = animation.effect?.getComputedTiming().delay
      if (typeof delay === 'number' && delay < 0) animation.effect?.updateTiming({ delay: 0 })
      animation.pause()
      animation.currentTime = 0
    }
  }

  line.maskAnimator?.setCurrentTime(0, false)
  line.maskAnimator?.pause()
}

/** Upstream PR #653 backport: settle reversed animations on a disabled line. */
const settleDisabledAnimations = (line: LyricLineInternal) => {
  const reversed: Animation[] = []
  let maxSettleMs = 0

  for (const word of line.splittedWords ?? []) {
    for (const animation of word.elementAnimations ?? []) {
      const timing = animation.effect?.getComputedTiming()
      const delay = Number(timing?.delay ?? 0)
      const currentTime = Number(animation.currentTime ?? 0)
      const animationId = animation.id ?? ''

      // Already finished: nothing to settle.
      if (animation.playState === 'finished') continue

      // Never visibly started: drop it immediately instead of animating invisible frames.
      if (animation.playState === 'idle' || currentTime <= delay) {
        animation.cancel()
        continue
      }

      if (animationId === FLOAT_WORD_ID || animationId.includes(EMPHASIZE_FLOAT_ID)) {
        // Core already reversed these; it only needs to sink back to its start point.
        maxSettleMs = Math.max(maxSettleMs, currentTime - delay)
        reversed.push(animation)
        continue
      }

      if (animationId.includes(EMPHASIZE_WORD_ID) && animation.playState === 'running') {
        const visible = Math.max(0, currentTime - delay)
        animation.playbackRate = -Math.max(1, visible / EMPHASIZE_REVERSE_DURATION_MS)
        animation.play()
        maxSettleMs = Math.max(maxSettleMs, EMPHASIZE_REVERSE_DURATION_MS)
        reversed.push(animation)
      }
    }
  }

  if (!reversed.length) return
  scheduleLineCleanup(line, Math.min(MAX_SETTLE_MS, Math.ceil(maxSettleMs) + 32), reversed)
}

const patchLinePrototype = (lineProto: Record<string, any>) => {
  if (patchedLineProtos.has(lineProto)) return
  patchedLineProtos.add(lineProto)

  const origEnable = lineProto.enable as ((time?: number, shouldPlay?: boolean) => unknown) | undefined
  const origResume = lineProto.resume as (() => unknown) | undefined
  const origDisable = lineProto.disable as (() => void) | undefined
  const origDispose = lineProto.dispose as (() => void) | undefined
  const origOnLineSizeChange = lineProto.onLineSizeChange as ((size: [number, number]) => void) | undefined
  const origMeasureWords = lineProto.measureWords as (() => void) | undefined

  // 7. Measure padding / size per word (upstream reuses the first word's padding for all words).
  if (typeof origMeasureWords === 'function') {
    lineProto.measureWords = function(this: LyricLineInternal) {
      const words = this.splittedWords
      if (!words || words.length === 0) return
      const paddingCache = new Map<string, [number, number, number, number]>()
      for (const word of words) {
        const el = word.mainElement
        if (!el) {
          word.width = 0
          word.height = 0
          word.padding = 0
          continue
        }
        let paddings = paddingCache.get(el.className)
        if (!paddings) {
          const style = getComputedStyle(el)
          paddings = [
            Number.parseFloat(style.paddingLeft) || 0,
            Number.parseFloat(style.paddingRight) || 0,
            Number.parseFloat(style.paddingTop) || 0,
            Number.parseFloat(style.paddingBottom) || 0,
          ]
          paddingCache.set(el.className, paddings)
        }
        const [paddingLeft, paddingRight, paddingTop, paddingBottom] = paddings
        // `word.padding` models one horizontal side; left/right padding are symmetric in CSS.
        word.padding = paddingLeft
        word.width = Math.max(0, el.clientWidth - paddingLeft - paddingRight)
        word.height = Math.max(0, el.clientHeight - paddingTop - paddingBottom)
      }
    }
  }

  // 5. Never record a `0×0` line size (it corrupts `lastLineSize` and the mask).
  if (typeof origOnLineSizeChange === 'function') {
    lineProto.onLineSizeChange = function(this: LyricLineInternal, size: [number, number]) {
      if (!size || !Number.isFinite(size[0]) || !Number.isFinite(size[1]) || size[0] <= 0 || size[1] <= 0) return
      origOnLineSizeChange.call(this, size)
    }
  }

  // 1. Never sweep a background vocal line before its own first word timestamp.
  if (typeof origEnable === 'function') {
    lineProto.enable = function(this: LyricLineInternal, maskAnimationTime?: number, shouldPlay?: boolean) {
      cancelLineCleanup(this)
      const bgStartTime = getBgLineStartTime(this)
      if (bgStartTime != null) {
        const effectiveTime = maskAnimationTime ?? this.lyricPlayer.getCurrentTime()
        if (effectiveTime < bgStartTime) {
          const result = origEnable.call(this, maskAnimationTime, false)
          freezeBgLineBeforeStart(this)
          return result
        }
      }
      return origEnable.call(this, maskAnimationTime, shouldPlay)
    }
  }

  if (typeof origResume === 'function') {
    lineProto.resume = function(this: LyricLineInternal) {
      const bgStartTime = getBgLineStartTime(this)
      if (bgStartTime != null && this.lyricPlayer.getCurrentTime() < bgStartTime) {
        freezeBgLineBeforeStart(this)
        return undefined
      }
      return origResume.call(this)
    }
  }

  // 2. Upstream PR #653: stop lingering float / emphasize animations on disabled lines.
  if (typeof origDisable === 'function') {
    lineProto.disable = function(this: LyricLineInternal) {
      cancelLineCleanup(this)
      origDisable.call(this)
      settleDisabledAnimations(this)
    }
  }

  if (typeof origDispose === 'function') {
    lineProto.dispose = function(this: LyricLineInternal) {
      cancelLineCleanup(this)
      origDispose.call(this)
    }
  }
}

/** 6. Drop the literal `blur(0.00px)` AMLL writes on zero-blur line wrappers. */
const patchGroupPrototype = (groupProto: Record<string, any>) => {
  if (patchedGroupProtos.has(groupProto)) return
  patchedGroupProtos.add(groupProto)

  const origRenderStyles = groupProto.renderStyles as ((...args: any[]) => unknown) | undefined
  if (typeof origRenderStyles !== 'function') return

  groupProto.renderStyles = function(this: LineGroupInternal) {
    origRenderStyles.call(this)
    const style = this.element?.style
    if (style && style.filter === 'blur(0.00px)') style.filter = ''
  }
}

type MethodWrapper = (orig: (...args: any[]) => any) => (...args: any[]) => any

const patchPlayerMethod = (instance: object, methodName: string, wrap: MethodWrapper) => {
  const owner = findMethodOwner(instance, methodName)
  if (!owner) return
  let patched = patchedPlayerMethods.get(owner)
  if (!patched) {
    patched = new Set<string>()
    patchedPlayerMethods.set(owner, patched)
  }
  if (patched.has(methodName)) return
  const orig = owner[methodName] as ((...args: any[]) => any) | undefined
  if (typeof orig !== 'function') return
  patched.add(methodName)
  owner[methodName] = wrap(orig)
}

/** Guard `LayoutCalculator` against zero / non-finite measurements (patched once). */
const patchLayoutCalculator = (player: LyricPlayer) => {
  const calculator = (player as unknown as PlayerInternal).layoutCalculator
  if (!calculator) return
  const calcProto = Object.getPrototypeOf(calculator) as Record<string, any> | null
  if (!calcProto || patchedCalculatorProtos.has(calcProto)) return
  patchedCalculatorProtos.add(calcProto)

  const origSetLineHeight = calcProto.setLineHeight as ((index: number, height: number) => void) | undefined
  if (typeof origSetLineHeight === 'function') {
    calcProto.setLineHeight = function(index: number, height: number) {
      // A `0` height permanently stamps `heights[i] = 0; isMeasured[i] = 1`.
      if (!Number.isFinite(height) || height <= 0) return
      origSetLineHeight.call(this, index, height)
    }
  }

  const origUpdateUnmeasured = calcProto.updateUnmeasuredHeights as ((defaultHeight: number) => void) | undefined
  if (typeof origUpdateUnmeasured === 'function') {
    calcProto.updateUnmeasuredHeights = function(defaultHeight: number) {
      if (!Number.isFinite(defaultHeight) || defaultHeight <= 0) return
      origUpdateUnmeasured.call(this, defaultHeight)
    }
  }
}

const patchPlayerPrototype = (player: object) => {
  // 3. 0.7.2 dispose() forgets the resizeObserver & currentLyricGroups teardown.
  patchPlayerMethod(player, 'dispose', orig => function(this: PlayerInternal) {
    try {
      orig.call(this)
    } finally {
      clearPlayerCleanupTimers(this)
      try {
        this.resizeObserver?.disconnect()
      } catch {}
      this.currentLyricGroups = []
    }
  })

  // 5. Never run layout math against a `0×0` (`display: none`) container.
  patchPlayerMethod(player, 'calcLayout', orig => function(this: PlayerInternal, reason: unknown) {
    if (!hasRenderableSize(this)) return undefined
    return orig.call(this, reason)
  })

  patchPlayerMethod(player, 'onResize', orig => function(this: PlayerInternal) {
    if (!hasRenderableSize(this)) return undefined
    return orig.call(this)
  })

  patchPlayerMethod(player, 'update', orig => function(this: PlayerInternal, delta?: number) {
    if (!hasRenderableSize(this)) return undefined
    // Self-heal a stale page-visibility flag when the document is visible again.
    if (this.isPageVisible === false && typeof document !== 'undefined' && document.visibilityState === 'visible') {
      this.isPageVisible = true
    }
    return orig.call(this, delta)
  })
}

const patchBottomLineInnerHtml = (player: LyricPlayer) => {
  const bottomEl = (player as unknown as PlayerInternal).getBottomLineElement?.()
  if (!bottomEl || patchedBottomElements.has(bottomEl)) return
  const desc = Object.getOwnPropertyDescriptor(Element.prototype, 'innerHTML')
  if (!desc?.get || !desc?.set) return

  const htmlDesc = desc
  Object.defineProperty(bottomEl, 'innerHTML', {
    configurable: true,
    get() {
      if ((this as Element).childNodes.length === 0) return ''
      return htmlDesc.get ? htmlDesc.get.call(this) : ''
    },
    set(val: string) {
      htmlDesc.set?.call(this, val)
    },
  })
  patchedBottomElements.add(bottomEl)
}

let probedOnce = false
const probeInternalPrototypes = () => {
  if (probedOnce) return
  probedOnce = true
  try {
    const probe = new LyricPlayer()
    patchPlayerPrototype(probe)
    patchLayoutCalculator(probe)
    probe.setLyricLines([{
      words: [{ word: ' ', startTime: 0, endTime: 100 }],
      translatedLyric: '',
      romanLyric: '',
      startTime: 0,
      endTime: 100,
      isBG: false,
      isDuet: false,
    }], 0)
    const firstLine = (probe as unknown as PlayerInternal).currentLyricGroups[0]?.mainLine
    if (firstLine) patchLinePrototype(Object.getPrototypeOf(firstLine))
    const firstGroup = (probe as unknown as PlayerInternal).currentLyricGroups[0]
    if (firstGroup) patchGroupPrototype(Object.getPrototypeOf(firstGroup))
    probe.dispose()
  } catch {
    // Fallback: prototypes are patched lazily from prepareAmllLyricGroups()
  }
}

/** Install performance patches for a LyricPlayer instance (call right after `new LyricPlayer()`). */
export const installAmllPerfPatch = (player: LyricPlayer) => {
  patchPlayerPrototype(player)
  patchLayoutCalculator(player)
  probeInternalPrototypes()
  patchBottomLineInnerHtml(player)
}

/**
 * Heal a player that was laid out while hidden (`display: none` → `0×0`).
 *
 * @returns `true` when the container has real dimensions and core state was resynced.
 */
export const restoreAmllPlayerVisibility = (player: LyricPlayer): boolean => {
  if (!player) return false
  const p = player as unknown as PlayerInternal
  p.isPageVisible = true

  const element = p.getElement?.()
  if (!element) return false
  let width = element.clientWidth
  let height = element.clientHeight
  if (width <= 0 || height <= 0) {
    const rect = element.getBoundingClientRect()
    width = rect.width
    height = rect.height
  }
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return false

  const size = p.size
  if (size) {
    size[0] = width
    size[1] = height
  }
  p.onResize?.()
  const defaultLineHeight = p.defaultLineHeight
  const fallbackHeight = typeof defaultLineHeight === 'number' && Number.isFinite(defaultLineHeight) && defaultLineHeight > 0
    ? defaultLineHeight
    : height / 5
  p.layoutCalculator?.updateUnmeasuredHeights?.(fallbackHeight)
  return true
}

/** Call right after `player.setLyricLines(...)`. */
export const prepareAmllLyricGroups = (player: LyricPlayer) => {
  const firstGroup = (player as unknown as PlayerInternal).currentLyricGroups[0]
  const firstLine = firstGroup?.mainLine
  if (firstLine) patchLinePrototype(Object.getPrototypeOf(firstLine))
  if (firstGroup) patchGroupPrototype(Object.getPrototypeOf(firstGroup))
  player.setOverscanPx(BACKGROUND_OVERSCAN_PX)
}
