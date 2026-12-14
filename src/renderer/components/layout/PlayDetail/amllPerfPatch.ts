import { LyricPlayer } from '@applemusic-like-lyrics/core'

const WINDOW_LOOKBEHIND = 6
const WINDOW_LOOKAHEAD = 10
const EVICT_MARGIN = 6
const PREWARM_SLICE_BUDGET_MS = 2.0
const PREWARM_MAX_PER_SLICE = 1
const EVICT_MAX_PER_SLICE = 2
const PREWARM_LAYOUT_BATCH_SIZE = 6
const HEIGHT_DIFF_THRESHOLD_PX = 2

const patchedPlayerProtos = new WeakSet<object>()
const patchedGroupProtos = new WeakSet<object>()
const patchedLineProtos = new WeakSet<object>()
const patchedBottomElements = new WeakSet<Element>()

interface PlayerPerfState {
  layoutEpoch: number
  prewarmToken: number
  prewarmTimer: number
  prewarmIdleId: number
  useSoftHide: boolean
  lastWindowAnchor: number
}

const playerStates = new WeakMap<object, PlayerPerfState>()

interface PatchedLineWordInternal {
  elementAnimations?: Animation[]
  maskAnimations?: Animation[]
}

interface PatchedLineInternal {
  element: HTMLElement
  lyricPlayer: {
    getEnableSpring: () => boolean
    getCurrentTime: () => number
    getIsPlaying?: () => boolean
    size: [number, number]
  }
  lyricLine?: {
    startTime: number
    isBG?: boolean
    words?: Array<{ startTime: number }>
  }
  splittedWords?: PatchedLineWordInternal[]
  isEnabled?: boolean
  lineTransforms: {
    scale: {
      getCurrentPosition: () => number
    }
  }
  blur: number
  delay: number
  built: boolean
  currentBrightAlpha: number
  currentDarkAlpha: number
  targetBrightAlpha: number
  targetDarkAlpha: number
  show: () => void
  pause: () => void
  teardownContent: () => void
  enable: (maskAnimationTime?: number, shouldPlay?: boolean) => void
  resume?: () => void
  update: (delta?: number) => void
  updateMaskImageSync: () => void
  __lastBrightAlphaStr?: string
  __lastDarkAlphaStr?: string
  __lastScaleStr?: string
  __lastFilterStr?: string
  __lastDelayStr?: string
  __bgFrozenBeforeStart?: boolean
}

interface PatchedPlayerInternal {
  getElement: () => HTMLElement
  size: [number, number]
  currentLyricGroups: PatchedGroupInternal[]
  lyricGroupSize: WeakMap<object, [number, number]>
  currentLyricLines?: unknown[]
  processedLines?: unknown[]
  scrolledHandler?: ReturnType<typeof setTimeout>
  onPageShow?: EventListener
  onPageHide?: EventListener
  resizeObserver: ResizeObserver
  getOverscanPx: () => number
  getEnableSpring: () => boolean
  getIsPlaying: () => boolean
  getCurrentTime: () => number
  getAlwaysPostpositionBackground: () => boolean
  dispose?: () => void
  timelineState?: {
    scrollToIndex?: number
    hotGroups?: Set<unknown>
    bufferedGroups?: Set<unknown>
  }
}

interface PatchedGroupInternal {
  element: HTMLElement
  bgWrapper?: HTMLElement
  mainLine: PatchedLineInternal
  bgLine?: PatchedLineInternal
  lyricPlayer: PatchedPlayerInternal
  posY: {
    getCurrentPosition: () => number
    update: (delta: number) => void
  }
  bgSlideY: {
    getCurrentPosition: () => number
    update: (delta: number) => void
  }
  isActive: boolean
  lastIsActive?: boolean
  opacity: number
  blur: number
  delay: number
  isBgFirst: boolean
  isInSight: boolean
  show: () => void
  hide: () => void
  renderStyles: () => void
  onLineSizeChange: (size: [number, number]) => void
  __softHidden?: boolean
  __layoutEpoch?: number
  __lastYStr?: string
  __lastOpacityStr?: string
  __lastBlurStr?: string
  __lastDelayStr?: string
  __lastBgTransformStr?: string
  __lastBgMarginTopStr?: string
  __lastBgHidden?: boolean
  __cachedBgHeight?: number
}

const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v)

const resetLineStyleCache = (line?: PatchedLineInternal) => {
  if (!line) return
  line.__lastBrightAlphaStr = undefined
  line.__lastDarkAlphaStr = undefined
  line.__lastScaleStr = undefined
  line.__lastFilterStr = undefined
  line.__lastDelayStr = undefined
}

const resetGroupStyleCache = (group: PatchedGroupInternal) => {
  group.__softHidden = false
  group.__lastYStr = undefined
  group.__lastOpacityStr = undefined
  group.__lastBlurStr = undefined
  group.__lastDelayStr = undefined
  group.__lastBgTransformStr = undefined
  group.__lastBgMarginTopStr = undefined
  group.__lastBgHidden = undefined
  group.__cachedBgHeight = 0
  resetLineStyleCache(group.mainLine)
  resetLineStyleCache(group.bgLine)
}

const getOrCreateState = (player: object): PlayerPerfState => {
  let state = playerStates.get(player)
  if (!state) {
    state = {
      layoutEpoch: 1,
      prewarmToken: 0,
      prewarmTimer: 0,
      prewarmIdleId: 0,
      useSoftHide: true,
      lastWindowAnchor: -1,
    }
    playerStates.set(player, state)
  }
  return state
}

const patchBottomLineInnerHtml = (player: LyricPlayer) => {
  const bottomEl = player.getBottomLineElement?.()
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

const freezeBgLineBeforeStart = (line: PatchedLineInternal) => {
  line.element.classList.remove('FmKaba_active')
  line.element.firstElementChild?.classList.remove('FmKaba_active')
  for (const word of line.splittedWords ?? []) {
    for (const animation of word.elementAnimations ?? []) {
      const delay = animation.effect?.getComputedTiming().delay
      if (typeof delay === 'number' && delay < 0) animation.effect?.updateTiming({ delay: 0 })
      animation.pause()
      animation.currentTime = 0
    }
    for (const animation of word.maskAnimations ?? []) {
      animation.pause()
      animation.currentTime = 0
    }
  }
  line.__bgFrozenBeforeStart = true
}

const getBgLineStartTime = (line: PatchedLineInternal) => {
  if (!line.lyricLine?.isBG) return null
  return line.lyricLine.words?.[0]?.startTime ?? line.lyricLine.startTime
}

const patchLinePrototype = (lineProto: Record<string, any>) => {
  if (patchedLineProtos.has(lineProto)) return
  patchedLineProtos.add(lineProto)

  const origSetTransform = lineProto.setTransform as (...args: any[]) => void
  const origEnable = lineProto.enable as ((maskAnimationTime?: number, shouldPlay?: boolean) => void) | undefined
  const origResume = lineProto.resume as (() => void) | undefined

  // 0. Prevent TTML/LRC background vocal lines from sweeping before their own first word timestamp
  if (typeof origEnable === 'function') {
    lineProto.enable = function(this: PatchedLineInternal, maskAnimationTime?: number, shouldPlay?: boolean) {
      const bgStartTime = getBgLineStartTime(this)
      if (bgStartTime != null) {
        const effectiveTime = maskAnimationTime ?? this.lyricPlayer.getCurrentTime()
        if (effectiveTime < bgStartTime) {
          origEnable.call(this, maskAnimationTime, false)
          freezeBgLineBeforeStart(this)
          return
        }
        this.__bgFrozenBeforeStart = false
      }
      origEnable.call(this, maskAnimationTime, shouldPlay)
    }
  }

  if (typeof origResume === 'function') {
    lineProto.resume = function(this: PatchedLineInternal) {
      const bgStartTime = getBgLineStartTime(this)
      if (bgStartTime != null && this.lyricPlayer.getCurrentTime() < bgStartTime) {
        freezeBgLineBeforeStart(this)
        return
      }
      origResume.call(this)
    }
  }

  // 1. Dirty-checked rebuildStyle without setAttribute('style') clobbering & without dead blur(0px)
  lineProto.rebuildStyle = function(this: PatchedLineInternal) {
    const scaleStr = (this.lineTransforms.scale.getCurrentPosition() / 100).toFixed(4)
    if (this.__lastScaleStr !== scaleStr) {
      this.__lastScaleStr = scaleStr
      this.element.style.transform = `scale(${scaleStr})`
    }

    if (!this.lyricPlayer.getEnableSpring()) {
      const delayStr = `${this.delay}ms`
      if (this.__lastDelayStr !== delayStr) {
        this.__lastDelayStr = delayStr
        this.element.style.transitionDelay = delayStr
      }
    } else if (this.__lastDelayStr) {
      this.__lastDelayStr = ''
      this.element.style.transitionDelay = ''
    }

    // LyricLineEl.blur is 0 in AMLL 0.5.2 (group wrapper handles blur).
    // Clearing filter when blur <= 0.01 eliminates a redundant GPU Filter RenderPass per line.
    const clampedBlur = Math.min(5, this.blur || 0)
    const filterStr = clampedBlur > 0.01 ? `blur(${clampedBlur.toFixed(2)}px)` : ''
    if (this.__lastFilterStr !== filterStr) {
      this.__lastFilterStr = filterStr
      this.element.style.filter = filterStr
    }
  }

  // 2. Dirty-checked applyAlphaToDom (0 CSS variable writes/sec once converged)
  lineProto.applyAlphaToDom = function(this: PatchedLineInternal, delta: number) {
    const dt = delta || 0.016
    const ATTACK_SPEED = 50
    const RELEASE_SPEED = 7

    const brightDiff = this.targetBrightAlpha - this.currentBrightAlpha
    if (Math.abs(brightDiff) < 0.001) {
      this.currentBrightAlpha = this.targetBrightAlpha
    } else {
      const brightSpeed = brightDiff > 0 ? ATTACK_SPEED : RELEASE_SPEED
      const brightFactor = 1 - Math.exp(-brightSpeed * dt)
      this.currentBrightAlpha += brightDiff * brightFactor
    }

    const darkDiff = this.targetDarkAlpha - this.currentDarkAlpha
    if (Math.abs(darkDiff) < 0.001) {
      this.currentDarkAlpha = this.targetDarkAlpha
    } else {
      const darkSpeed = darkDiff > 0 ? ATTACK_SPEED : RELEASE_SPEED
      const darkFactor = 1 - Math.exp(-darkSpeed * dt)
      this.currentDarkAlpha += darkDiff * darkFactor
    }

    const brightStr = this.currentBrightAlpha.toFixed(3)
    if (this.__lastBrightAlphaStr !== brightStr) {
      this.__lastBrightAlphaStr = brightStr
      this.element.style.setProperty('--bright-mask-alpha', brightStr)
    }

    const darkStr = this.currentDarkAlpha.toFixed(3)
    if (this.__lastDarkAlphaStr !== darkStr) {
      this.__lastDarkAlphaStr = darkStr
      this.element.style.setProperty('--dark-mask-alpha', darkStr)
    }
  }

  // 3. Keep cached alpha/filter strings synced when setTransform runs
  lineProto.setTransform = function(this: PatchedLineInternal, ...args: any[]) {
    const force = Boolean(args[3])
    const blur = Number(args[2] ?? this.blur ?? 0)
    const enableSpring = this.lyricPlayer.getEnableSpring()

    origSetTransform.apply(this, args)

    if (force || !enableSpring) {
      this.__lastBrightAlphaStr = String(this.currentBrightAlpha)
      this.__lastDarkAlphaStr = String(this.currentDarkAlpha)
    } else {
      const clampedBlur = Math.min(5, blur)
      const filterStr = clampedBlur > 0.01 ? `blur(${clampedBlur.toFixed(2)}px)` : ''
      if (this.__lastFilterStr !== filterStr) {
        this.__lastFilterStr = filterStr
        this.element.style.filter = filterStr
      }
    }
  }
}

const insertGroupInOrder = (group: PatchedGroupInternal) => {
  if (group.element.parentElement) return
  const playerEl = group.lyricPlayer.getElement()
  const groups = group.lyricPlayer.currentLyricGroups
  const myIndex = groups.indexOf(group)
  let referenceNode: Node | null = null
  if (myIndex !== -1) {
    for (let i = myIndex + 1; i < groups.length; i++) {
      if (groups[i].element.parentElement === playerEl) {
        referenceNode = groups[i].element
        break
      }
    }
  }
  playerEl.insertBefore(group.element, referenceNode)
}

const patchGroupPrototype = (groupProto: Record<string, any>) => {
  if (patchedGroupProtos.has(groupProto)) return
  patchedGroupProtos.add(groupProto)

  const origShow = groupProto.show as () => void
  const origHide = groupProto.hide as () => void
  const origOnLineSizeChange = groupProto.onLineSizeChange as (size: [number, number]) => void

  // 1. Safe isInSight getter: never read clientHeight on disconnected or soft-hidden elements
  Object.defineProperty(groupProto, 'isInSight', {
    configurable: true,
    get(this: PatchedGroupInternal) {
      const t = this.posY.getCurrentPosition()
      let h = this.lyricPlayer.lyricGroupSize?.get(this)?.[1]
      if (h === undefined || h === 0) {
        if (this.element.isConnected && !this.__softHidden) {
          h = this.element.clientHeight || 0
        } else {
          h = this.lyricPlayer.size[1] / 5 || 80
        }
      }
      const pb = this.lyricPlayer.size[1]
      const ov = this.lyricPlayer.getOverscanPx()
      return !(t > pb + h + ov || t < -h - ov)
    },
  })

  // 2. Soft-show: instant visibility restore without rebuilding DOM or WAAPI animations
  groupProto.show = function(this: PatchedGroupInternal) {
    const state = getOrCreateState(this.lyricPlayer)
    if (this.__softHidden) {
      this.__softHidden = false
      this.element.style.contentVisibility = ''
      this.element.style.visibility = ''
      if (this.element.parentElement) {
        this.lyricPlayer.resizeObserver.observe(this.element)
      }
      if (this.__layoutEpoch !== state.layoutEpoch) {
        this.__layoutEpoch = state.layoutEpoch
        this.__cachedBgHeight = 0
        if (this.mainLine.built) this.mainLine.updateMaskImageSync()
        if (this.bgLine?.built) this.bgLine.updateMaskImageSync()
      }
      this.renderStyles()
      if (this.isActive && this.lyricPlayer.getIsPlaying()) {
        const now = this.lyricPlayer.getCurrentTime()
        this.mainLine.enable(now, true)
        this.bgLine?.enable(now, true)
      }
      return
    }

    const wasBuilt = this.mainLine.built
    origShow.call(this)
    if (!wasBuilt && this.mainLine.built) {
      this.__layoutEpoch = state.layoutEpoch
    }
  }

  // 3. Soft-hide: keep built DOM & masks alive off-screen via content-visibility: hidden
  groupProto.hide = function(this: PatchedGroupInternal) {
    const state = getOrCreateState(this.lyricPlayer)
    if (!state.useSoftHide) {
      origHide.call(this)
      return
    }
    if (!this.element.parentElement || this.__softHidden) return

    // CRITICAL: unobserve BEFORE hiding so ResizeObserver never records height = 0
    this.lyricPlayer.resizeObserver.unobserve(this.element)
    this.mainLine.pause()
    this.bgLine?.pause()
    this.element.style.contentVisibility = 'hidden'
    this.element.style.visibility = 'hidden'
    this.__softHidden = true
  }

  // 4. Skip style/alpha work on soft-hidden off-screen groups
  groupProto.update = function(this: PatchedGroupInternal, delta: number) {
    if (this.isInSight) {
      this.show()
    } else {
      this.hide()
    }

    if (this.__softHidden) {
      if (this.lyricPlayer.getEnableSpring()) {
        this.posY.update(delta)
      }
      return
    }

    if (this.lyricPlayer.getEnableSpring()) {
      this.posY.update(delta)
      this.bgSlideY.update(delta)
      this.renderStyles()
    }
    this.mainLine.update(delta)
    this.bgLine?.update(delta)
  }

  // 5. Dirty-checked renderStyles + cached bgWrapper height (zero layout thrash)
  groupProto.renderStyles = function(this: PatchedGroupInternal) {
    const yStr = this.posY.getCurrentPosition().toFixed(1)
    if (this.__lastYStr !== yStr) {
      this.__lastYStr = yStr
      this.element.style.transform = `translateY(${yStr}px)`
    }

    const opacityStr = this.opacity.toFixed(3)
    if (this.__lastOpacityStr !== opacityStr) {
      this.__lastOpacityStr = opacityStr
      this.element.style.opacity = opacityStr
    }

    const blurVal = Math.min(5, this.blur)
    const blurStr = blurVal > 0.05 ? `blur(${blurVal.toFixed(2)}px)` : ''
    if (this.__lastBlurStr !== blurStr) {
      this.__lastBlurStr = blurStr
      this.element.style.filter = blurStr
    }

    if (!this.lyricPlayer.getEnableSpring()) {
      const delayStr = `${this.delay}ms`
      if (this.__lastDelayStr !== delayStr) {
        this.__lastDelayStr = delayStr
        this.element.style.transitionDelay = delayStr
      }
    } else if (this.__lastDelayStr) {
      this.__lastDelayStr = ''
      this.element.style.transitionDelay = ''
    }

    if (this.bgWrapper) {
      if (this.lastIsActive !== this.isActive) {
        this.lastIsActive = this.isActive
        this.bgWrapper.classList.toggle('FmKaba_bgWrapperActive', this.isActive)
      }

      const slideY = this.bgSlideY.getCurrentPosition()
      const slideYStr = slideY.toFixed(1)
      const activeProgress = clamp01(1 - Math.abs(slideY) / 80)
      const scaleStr = (0.8 + activeProgress * 0.2).toFixed(3)
      const bgTransformStr = `translateY(${slideYStr}%) scale(${scaleStr})`
      if (this.__lastBgTransformStr !== bgTransformStr) {
        this.__lastBgTransformStr = bgTransformStr
        this.bgWrapper.style.transform = bgTransformStr
      }

      const shouldBgFirst = !this.lyricPlayer.getAlwaysPostpositionBackground() && this.isBgFirst
      if (shouldBgFirst) {
        if (!this.__cachedBgHeight && !this.__softHidden) {
          const measured = this.bgWrapper.clientHeight
          if (measured > 0) this.__cachedBgHeight = measured
        }
        const currentMarginTop = -(this.__cachedBgHeight ?? 0) * (1 - activeProgress)
        const marginTopStr = `${currentMarginTop.toFixed(1)}px`
        if (this.__lastBgMarginTopStr !== marginTopStr) {
          this.__lastBgMarginTopStr = marginTopStr
          this.bgWrapper.style.marginTop = marginTopStr
        }
      } else if (this.__lastBgMarginTopStr !== '') {
        this.__lastBgMarginTopStr = ''
        this.bgWrapper.style.marginTop = ''
      }

      const isHidden = slideYStr === (shouldBgFirst ? '80.0' : '-80.0') && !this.isActive
      if (this.__lastBgHidden !== isHidden) {
        this.__lastBgHidden = isHidden
        this.bgWrapper.classList.toggle('FmKaba_bgWrapperHidden', isHidden)
      }
    }
  }

  // 6. Reset cached bgWrapper height when group size changes
  groupProto.onLineSizeChange = function(this: PatchedGroupInternal, size: [number, number]) {
    this.__cachedBgHeight = 0
    origOnLineSizeChange.call(this, size)
  }
}

const patchPlayerPrototype = (playerProto: object) => {
  if (patchedPlayerProtos.has(playerProto)) return
  patchedPlayerProtos.add(playerProto)

  const pProto = playerProto as Partial<PatchedPlayerInternal>
  const origDispose = pProto.dispose
  if (typeof origDispose === 'function') {
    pProto.dispose = function(this: PatchedPlayerInternal) {
      cancelLyricPrewarm(this as unknown as LyricPlayer)
      try {
        origDispose.call(this)
      } finally {
        if (this.onPageShow) window.removeEventListener('pageshow', this.onPageShow)
        if (this.onPageHide) window.removeEventListener('pagehide', this.onPageHide)
        try { this.resizeObserver?.disconnect() } catch {}
        if (this.scrolledHandler != null) {
          clearTimeout(this.scrolledHandler)
          this.scrolledHandler = undefined
        }
        this.currentLyricGroups = []
        if (Array.isArray(this.currentLyricLines)) this.currentLyricLines = []
        if (Array.isArray(this.processedLines)) this.processedLines = []
        this.lyricGroupSize = new WeakMap()
        if (this.timelineState?.hotGroups instanceof Set) this.timelineState.hotGroups.clear()
        if (this.timelineState?.bufferedGroups instanceof Set) this.timelineState.bufferedGroups.clear()
        playerStates.delete(this)
      }
    }
  }
}

let probedOnce = false
const tryProbeInternalPrototypes = () => {
  if (probedOnce) return
  probedOnce = true
  try {
    const probe = new LyricPlayer()
    patchPlayerPrototype(Object.getPrototypeOf(probe))
    probe.setLyricLines([{
      words: [{ word: ' ', startTime: 0, endTime: 100 }],
      translatedLyric: '',
      romanLyric: '',
      startTime: 0,
      endTime: 100,
      isBG: false,
      isDuet: false,
    }], 0)
    const firstGroup = probe.currentLyricGroups[0]
    if (firstGroup) {
      patchGroupPrototype(Object.getPrototypeOf(firstGroup))
      patchLinePrototype(Object.getPrototypeOf(firstGroup.mainLine))
    }
    probe.dispose()
  } catch {
    // Fallback: prototypes will be patched on first real setLyricLines call
  }
}

/**
 * Install performance patches for a LyricPlayer instance.
 * Call once right after `new LyricPlayer()`.
 */
export const installAmllPerfPatch = (player: LyricPlayer) => {
  patchPlayerPrototype(Object.getPrototypeOf(player))
  tryProbeInternalPrototypes()
  getOrCreateState(player)
  patchBottomLineInnerHtml(player)
}

/**
 * Call immediately after `player.setLyricLines(...)` to:
 * 1) ensure internal prototypes are patched,
 * 2) enable sliding-window soft-hide mode across all song lengths,
 * 3) stamp static `.amll-duet-wrapper` classes to eliminate `:has()` CSS scans.
 */
export const prepareAmllLyricGroups = (player: LyricPlayer) => {
  const state = getOrCreateState(player)
  cancelLyricPrewarm(player)

  const groups = player.currentLyricGroups as unknown as PatchedGroupInternal[]
  if (groups.length > 0) {
    patchGroupPrototype(Object.getPrototypeOf(groups[0]))
    patchLinePrototype(Object.getPrototypeOf(groups[0].mainLine))
  }

  state.useSoftHide = true
  state.lastWindowAnchor = -1
  player.setOverscanPx(450)

  for (const group of groups) {
    const isDuet = group.mainLine.element.classList.contains('FmKaba_lyricDuetLine')
    if (isDuet) group.element.classList.add('amll-duet-wrapper')
  }
}

/**
 * Notify patch layer that container width or fontSize changed so hidden lines
 * refresh their mask & line breaks lazily on re-entry.
 */
export const bumpAmllLayoutEpoch = (player: LyricPlayer) => {
  const state = getOrCreateState(player)
  state.layoutEpoch++
}

export const cancelLyricPrewarm = (player: LyricPlayer) => {
  const state = playerStates.get(player)
  if (!state) return
  state.prewarmToken++
  if (state.prewarmTimer) {
    window.clearTimeout(state.prewarmTimer)
    state.prewarmTimer = 0
  }
  if (state.prewarmIdleId && typeof window.cancelIdleCallback === 'function') {
    window.cancelIdleCallback(state.prewarmIdleId)
    state.prewarmIdleId = 0
  }
}

const evictGroup = (p: PatchedPlayerInternal, group: PatchedGroupInternal) => {
  if (!group.mainLine.built && !group.element.parentElement) return
  p.resizeObserver.unobserve(group.element)
  group.mainLine.teardownContent()
  group.bgLine?.teardownContent()
  if (group.element.parentElement) group.element.remove()
  group.element.style.contentVisibility = ''
  group.element.style.visibility = ''
  // Intentionally preserve p.lyricGroupSize.get(group) so scroll heights remain accurate.
  resetGroupStyleCache(group)
}

/**
 * Sliding-window idle pre-warmer & far-line evictor:
 * - Pre-warms [anchor - WINDOW_LOOKBEHIND, anchor + WINDOW_LOOKAHEAD] in <2.4ms idle slices.
 * - Evicts groups outside [anchor - WINDOW_LOOKBEHIND - EVICT_MARGIN, anchor + WINDOW_LOOKAHEAD + EVICT_MARGIN]
 *   in <1.5ms idle slices to keep resident DOM & WAAPI animations bounded to ~20-25 lines.
 */
export const startLyricPrewarm = (player: LyricPlayer, initialDelayMs = 160) => {
  const state = getOrCreateState(player)
  cancelLyricPrewarm(player)

  const token = state.prewarmToken
  const p = player as unknown as PatchedPlayerInternal
  const groups = p.currentLyricGroups
  if (!groups.length) return

  const anchor = Math.max(0, Math.min(groups.length - 1, p.timelineState?.scrollToIndex ?? 0))
  state.lastWindowAnchor = anchor

  const prewarmStart = Math.max(0, anchor - WINDOW_LOOKBEHIND)
  const prewarmEnd = Math.min(groups.length - 1, anchor + WINDOW_LOOKAHEAD)
  const keepStart = Math.max(0, anchor - WINDOW_LOOKBEHIND - EVICT_MARGIN)
  const keepEnd = Math.min(groups.length - 1, anchor + WINDOW_LOOKAHEAD + EVICT_MARGIN)

  const buildQueue: PatchedGroupInternal[] = []
  for (let i = anchor; i <= prewarmEnd; i++) {
    if (!groups[i].mainLine.built) buildQueue.push(groups[i])
  }
  for (let i = anchor - 1; i >= prewarmStart; i--) {
    if (!groups[i].mainLine.built) buildQueue.push(groups[i])
  }

  const evictQueue: PatchedGroupInternal[] = []
  for (let i = 0; i < groups.length; i++) {
    if (i >= keepStart && i <= keepEnd) continue
    const g = groups[i]
    if ((g.mainLine.built || g.element.parentElement) && !g.isInSight && !g.isActive) {
      evictQueue.push(g)
    }
  }

  if (!buildQueue.length && !evictQueue.length) return

  let buildCursor = 0
  let evictCursor = 0
  let dirtyHeightsSinceLayout = 0

  const scheduleNext = () => {
    if (state.prewarmToken !== token) return
    if (buildCursor >= buildQueue.length && evictCursor >= evictQueue.length) {
      if (dirtyHeightsSinceLayout > 0) {
        dirtyHeightsSinceLayout = 0
        void player.calcLayout(false, false)
      }
      return
    }
    if (typeof window.requestIdleCallback === 'function') {
      state.prewarmTimer = window.setTimeout(() => {
        state.prewarmTimer = 0
        if (state.prewarmToken !== token) return
        state.prewarmIdleId = window.requestIdleCallback(runSlice, { timeout: 180 })
      }, 28)
    } else {
      state.prewarmTimer = window.setTimeout(() => { runSlice() }, 44)
    }
  }

  const runSlice = (deadline?: IdleDeadline) => {
    state.prewarmIdleId = 0
    state.prewarmTimer = 0
    if (state.prewarmToken !== token) return
    if (document.hidden) return

    const sliceStart = performance.now()
    let builtInSlice = 0
    const fallbackHeight = p.size[1] / 5 || 80

    // Phase A: prewarm upcoming lines first
    while (buildCursor < buildQueue.length && builtInSlice < PREWARM_MAX_PER_SLICE) {
      const elapsed = performance.now() - sliceStart
      if (elapsed >= PREWARM_SLICE_BUDGET_MS) break
      if (deadline && !deadline.didTimeout && deadline.timeRemaining() < 3 && builtInSlice > 0) break

      const group = buildQueue[buildCursor++]
      if (group.mainLine.built) continue

      const wasMounted = Boolean(group.element.parentElement)
      if (!wasMounted) {
        group.element.style.visibility = 'hidden'
        group.element.style.contentVisibility = ''
        insertGroupInOrder(group)
      } else if (group.__softHidden) {
        group.element.style.visibility = 'hidden'
        group.element.style.contentVisibility = ''
      }

      group.mainLine.show()
      group.bgLine?.show()
      group.__layoutEpoch = state.layoutEpoch

      const w = group.element.clientWidth
      const h = group.element.clientHeight
      if (h > 0) {
        const prev = p.lyricGroupSize.get(group)
        const prevH = prev?.[1] ?? fallbackHeight
        p.lyricGroupSize.set(group, [w, h])
        if (Math.abs(h - prevH) > HEIGHT_DIFF_THRESHOLD_PX) {
          dirtyHeightsSinceLayout++
        }
      }

      if (group.isInSight) {
        group.__softHidden = false
        group.element.style.contentVisibility = ''
        group.element.style.visibility = ''
        p.resizeObserver.observe(group.element)
        group.renderStyles()
      } else {
        p.resizeObserver.unobserve(group.element)
        group.mainLine.pause()
        group.bgLine?.pause()
        group.element.style.contentVisibility = 'hidden'
        group.element.style.visibility = 'hidden'
        group.__softHidden = true
      }

      builtInSlice++
    }

    // Phase B: evict far off-screen lines after prewarm slice if budget permits
    let evictedInSlice = 0
    while (
      buildCursor >= buildQueue.length &&
      evictCursor < evictQueue.length &&
      evictedInSlice < EVICT_MAX_PER_SLICE
    ) {
      const elapsed = performance.now() - sliceStart
      if (elapsed >= 1.5) break
      const group = evictQueue[evictCursor++]
      if (group.isInSight || group.isActive) continue
      evictGroup(p, group)
      evictedInSlice++
    }

    if (dirtyHeightsSinceLayout >= PREWARM_LAYOUT_BATCH_SIZE) {
      dirtyHeightsSinceLayout = 0
      void player.calcLayout(false, false)
    }

    scheduleNext()
  }

  if (initialDelayMs > 0) {
    state.prewarmTimer = window.setTimeout(scheduleNext, initialDelayMs)
  } else {
    scheduleNext()
  }
}

/**
 * O(1) per-frame check called in animationTick.
 * Triggers an incremental sliding-window prewarm/evict whenever active lyric index advances.
 */
export const syncLyricSlidingWindow = (player: LyricPlayer) => {
  const state = playerStates.get(player)
  if (!state) return
  const p = player as unknown as PatchedPlayerInternal
  const anchor = p.timelineState?.scrollToIndex ?? 0
  if (anchor === state.lastWindowAnchor) return
  startLyricPrewarm(player, 0)
}
