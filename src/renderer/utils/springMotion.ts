/**
 * Unified Spring Physics & Pointer Drag Engine
 *
 * Clean-room TypeScript implementation combining:
 * - Rate-independent analytical damped harmonic oscillator (60Hz / 120Hz DirectFlip safe)
 * - Continuous velocity handoff on mid-flight interruptions & rest-precision snapping
 * - Touch/pointer-capture drag binding with window blur & visibility recovery
 *
 * Portions derived from guanmo-ai/ui-moments (gallery/originals/interaction.mjs)
 * Copyright (c) 2026 guanmo-ai — MIT License
 */

export interface SpringConfig {
  /** Approximate spring settle duration in seconds (default: 0.32) */
  response?: number
  /** Damping ratio: <1 underdamped rebound, 1 critically damped, >1 overdamped (default: 0.85) */
  dampingFraction?: number
  /** Displacement rest snap threshold (default: 0.001) */
  precision?: number
  /** Velocity rest snap threshold (default: 0.01) */
  velocityPrecision?: number
  /** Hard safety duration cap in seconds (default: 1.5) */
  maxDuration?: number
  /** Optional custom check merged with reduced-motion & app animation settings */
  motionEnabled?: () => boolean
}

export interface SpringPreset {
  readonly response: number
  readonly dampingFraction: number
}

export const SPRING_PRESETS = {
  /** Crisp micro-interactions, switches, and interactive sliders */
  snappy: { response: 0.26, dampingFraction: 0.92 },
  /** Panels, drawers, and modals — zero overshoot */
  smooth: { response: 0.36, dampingFraction: 1.0 },
  /** Restrained physical rebound (~ui-moments spring feel) */
  tactile: { response: 0.32, dampingFraction: 0.76 },
  /** Calm weighty motion for CoverFlow / shelf transitions */
  gentle: { response: 0.44, dampingFraction: 0.88 },
  /** YesPlayMusic v3.1 CoverFlow & RecordShelf settle (520ms, bounce=0.06, zeta=0.94) */
  shelf: { response: 0.272, dampingFraction: 0.94 },
} as const satisfies Record<string, SpringPreset>

/**
 * Exact YesPlayMusic v3.1 normalized SpringCurve(bounce) evaluator (omega = 12, zeta = 1 - bounce).
 */
export const evaluateSpringCurve = (bounce: number, t: number): number => {
  if (t <= 0) return 0
  if (t >= 1) return 1
  const zeta = 1 - clampValue(bounce, 0, 0.9)
  const omega = 12.0
  if (zeta >= 1) {
    return 1 - (1 + omega * t) * Math.exp(-omega * t)
  }
  const wd = omega * Math.sqrt(1 - zeta * zeta)
  return 1 - Math.exp(-zeta * omega * t) * (Math.cos(wd * t) + ((zeta * omega) / wd) * Math.sin(wd * t))
}

export interface VectorSpring {
  readonly value: number[]
  readonly velocity: number[]
  readonly animating: boolean
  set: (next: number[]) => void
  to: (target: number[], velocity?: number[], configOverride?: Partial<SpringConfig>) => void
  stop: () => void
  destroy: () => void
}

export interface ScalarSpring {
  readonly value: number
  readonly velocity: number
  readonly animating: boolean
  set: (next: number) => void
  to: (target: number, velocity?: number, configOverride?: Partial<SpringConfig>) => void
  stop: () => void
  destroy: () => void
}

export interface DragReleaseInfo {
  released: boolean
  vx: number
  vy: number
  dx: number
  dy: number
}

export interface BindDragOptions {
  /** Primary drag axis for touch scroll disambiguation (default: 'both') */
  axis?: 'x' | 'y' | 'both'
  /** Legacy compatibility shortcut equivalent to axis: 'x' when axis is omitted */
  horizontal?: boolean
  /** Use native input interaction instead of preventing default pointer selection */
  native?: boolean
  /** Touch pixel threshold before locking drag direction (default: 7) */
  touchSlop?: number
  /** Focus handle on drag start when !native (default: true) */
  focusOnStart?: boolean
  /**
   * Wait until the pointer actually moves past `dragThreshold` before capturing the pointer,
   * calling `start`, or preventing default. Lets plain clicks/taps reach child buttons & cards
   * (default: false — sliders/scrubbers keep instant pointerdown drag).
   */
  deferCapture?: boolean
  /** Pointer travel (px) required to begin a drag (default: touchSlop = 7) */
  dragThreshold?: number
  /** Ignore pointerdown events originating inside an element matching this selector */
  ignoreSelector?: string
  /** Optional gate to reject drag initiation dynamically */
  enabled?: () => boolean
  /** Return false to cancel drag start */
  start?: (event: PointerEvent) => unknown
  move?: (event: PointerEvent, delta: { dx: number, dy: number }) => void
  end?: (event: PointerEvent | Event, info: DragReleaseInfo) => void
}

const MAX_SPRING_VELOCITY = 2400

let reducedMotionQuery: MediaQueryList | null | undefined

const clampValue = (value: number, min: number, max: number): number => (
  Math.min(max, Math.max(min, value))
)

const getReducedMotionQuery = (): MediaQueryList | null => {
  if (reducedMotionQuery !== undefined) return reducedMotionQuery
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    reducedMotionQuery = null
    return null
  }
  reducedMotionQuery = window.matchMedia('(prefers-reduced-motion: reduce)')
  return reducedMotionQuery
}

export const prefersReducedMotion = (): boolean => getReducedMotionQuery()?.matches ?? false

export const isMotionEnabled = (customCheck?: () => boolean): boolean => {
  if (prefersReducedMotion()) return false
  if (typeof document !== 'undefined' && document.documentElement.classList.contains('disableAnimation')) {
    return false
  }
  return customCheck ? customCheck() : true
}

/**
 * Subscribe to changes in OS reduced-motion preference or app `disableAnimation` state.
 */
export const onMotionPreferenceChange = (listener: (enabled: boolean) => void): (() => void) => {
  if (typeof window === 'undefined' || typeof document === 'undefined') return () => {}

  let lastState = isMotionEnabled()
  const notify = () => {
    const next = isMotionEnabled()
    if (next === lastState) return
    lastState = next
    listener(next)
  }

  const query = getReducedMotionQuery()
  query?.addEventListener('change', notify)

  const observer = typeof MutationObserver !== 'undefined'
    ? new MutationObserver(notify)
    : null
  observer?.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['class'],
  })

  return () => {
    query?.removeEventListener('change', notify)
    observer?.disconnect()
  }
}

/**
 * Reads a millisecond duration from a CSS custom property (e.g. '--motion-dur-fast').
 */
export const readMotionDurationMs = (token: string, fallbackMs: number): number => {
  if (typeof window === 'undefined' || typeof document === 'undefined') return fallbackMs
  if (!isMotionEnabled()) return 0
  const raw = window.getComputedStyle(document.documentElement).getPropertyValue(token).trim()
  if (!raw) return fallbackMs
  const numeric = Number.parseFloat(raw)
  if (!Number.isFinite(numeric)) return fallbackMs
  return raw.endsWith('s') && !raw.endsWith('ms') ? numeric * 1000 : numeric
}

/**
 * Smooth C1 hyperbolic boundary resistance beyond [min, max].
 */
export const rubberBand = (
  value: number,
  min: number,
  max: number,
  limit = 28,
  coefficient = 0.35,
): number => {
  const edge = clampValue(value, min, max)
  if (limit <= 0) return edge
  const excess = (value - edge) * coefficient
  return edge + excess / (1 + Math.abs(excess) / limit)
}

interface AxisState {
  pos: number
  vel: number
}

const evaluateHarmonicAxis = (
  displacement: number,
  v0: number,
  target: number,
  time: number,
  omegaN: number,
  zeta: number,
): AxisState => {
  if (zeta < 0.999) {
    const alpha = zeta * omegaN
    const omega = omegaN * Math.sqrt(1 - zeta * zeta)
    const decay = Math.exp(-alpha * time)
    const cos = Math.cos(omega * time)
    const sin = Math.sin(omega * time)
    const b = (v0 + alpha * displacement) / omega
    return {
      pos: target + decay * (displacement * cos + b * sin),
      vel: decay * (v0 * cos - (alpha * b + omega * displacement) * sin),
    }
  }

  if (zeta <= 1.001) {
    const alpha = omegaN
    const decay = Math.exp(-alpha * time)
    const k = v0 + alpha * displacement
    return {
      pos: target + decay * (displacement + k * time),
      vel: decay * (v0 - alpha * k * time),
    }
  }

  const mu = omegaN * Math.sqrt(zeta * zeta - 1)
  const r1 = -omegaN * zeta + mu
  const r2 = -omegaN * zeta - mu
  const c1 = (v0 - r2 * displacement) / (2 * mu)
  const c2 = displacement - c1
  const e1 = Math.exp(r1 * time)
  const e2 = Math.exp(r2 * time)
  return {
    pos: target + c1 * e1 + c2 * e2,
    vel: c1 * r1 * e1 + c2 * r2 * e2,
  }
}

/**
 * Analytical damped-spring solver that evaluates exact displacement and velocity
 * against wall-clock elapsed time, avoiding drift across 60Hz/120Hz refresh switches
 * and eliminating subpixel oscillation via rest-precision snapping.
 */
export const createVectorSpring = (
  initial: number[],
  paint: (value: number[]) => void,
  config: SpringConfig = {},
): VectorSpring => {
  let values = initial.slice()
  let velocities = new Array<number>(values.length).fill(0)
  let frame = 0
  let runToken = 0
  let destroyed = false
  let lastManualTime = 0

  const stopFrame = () => {
    runToken++
    if (frame !== 0 && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(frame)
    }
    frame = 0
  }

  const stop = () => {
    stopFrame()
    velocities.fill(0)
    lastManualTime = 0
  }

  const set = (next: number[]) => {
    stopFrame()
    const now = typeof performance !== 'undefined' ? performance.now() : Date.now()
    const dt = lastManualTime > 0 ? (now - lastManualTime) / 1000 : 0
    if (dt > 0.002 && dt < 0.08) {
      velocities = values.map((prev, index) => {
        const nextVal = next[index] ?? prev
        return clampValue((nextVal - prev) / dt, -MAX_SPRING_VELOCITY, MAX_SPRING_VELOCITY)
      })
    } else {
      velocities.fill(0)
    }
    lastManualTime = now
    values = values.map((prev, index) => next[index] ?? prev)
    if (!destroyed) paint(values.slice())
  }

  const to = (
    target: number[],
    velocity?: number[],
    configOverride?: Partial<SpringConfig>,
  ) => {
    stopFrame()
    if (destroyed) return

    const merged = configOverride ? { ...config, ...configOverride } : config
    const normalizedTarget = values.map((prev, index) => target[index] ?? prev)

    if (!isMotionEnabled(merged.motionEnabled) || typeof requestAnimationFrame !== 'function') {
      values = normalizedTarget
      velocities.fill(0)
      lastManualTime = 0
      paint(values.slice())
      return
    }

    const from = values.slice()
    const v0 = values.map((_, index) => {
      const candidate = velocity?.[index] ?? velocities[index] ?? 0
      return clampValue(candidate, -MAX_SPRING_VELOCITY, MAX_SPRING_VELOCITY)
    })
    lastManualTime = 0

    const response = Math.max(0.05, merged.response ?? SPRING_PRESETS.tactile.response)
    const zeta = Math.max(0.1, merged.dampingFraction ?? SPRING_PRESETS.tactile.dampingFraction)
    const precision = Math.max(1e-6, merged.precision ?? 0.001)
    const velocityPrecision = Math.max(1e-5, merged.velocityPrecision ?? 0.01)
    const maxDuration = Math.max(0.1, merged.maxDuration ?? 1.5)
    const omegaN = (2 * Math.PI) / response

    const alreadyAtRest = normalizedTarget.every((end, index) => (
      Math.abs(from[index] - end) <= precision && Math.abs(v0[index]) <= velocityPrecision
    ))
    if (alreadyAtRest) {
      values = normalizedTarget
      velocities.fill(0)
      paint(values.slice())
      return
    }

    const activeRun = ++runToken
    const start = performance.now()
    const tick = (now: number) => {
      if (destroyed || activeRun !== runToken) return
      if (!isMotionEnabled(merged.motionEnabled)) {
        frame = 0
        values = normalizedTarget.slice()
        velocities.fill(0)
        paint(values.slice())
        return
      }

      const elapsed = Math.max(0, now - start) / 1000
      let settled = elapsed >= maxDuration

      if (!settled) {
        settled = true
        for (let i = 0; i < normalizedTarget.length; i++) {
          const end = normalizedTarget[i]
          const state = evaluateHarmonicAxis(from[i] - end, v0[i], end, elapsed, omegaN, zeta)
          values[i] = state.pos
          velocities[i] = state.vel
          if (
            Math.abs(state.pos - end) > precision ||
            Math.abs(state.vel) > velocityPrecision
          ) {
            settled = false
          }
        }
      }

      if (settled) {
        frame = 0
        values = normalizedTarget.slice()
        velocities.fill(0)
        paint(values.slice())
        return
      }

      paint(values.slice())
      if (destroyed || activeRun !== runToken) return
      frame = requestAnimationFrame(tick)
    }

    frame = requestAnimationFrame(tick)
  }

  const destroy = () => {
    destroyed = true
    stop()
  }

  return {
    get value() {
      return values.slice()
    },
    get velocity() {
      return velocities.slice()
    },
    get animating() {
      return frame !== 0
    },
    set,
    to,
    stop,
    destroy,
  }
}

export const createScalarSpring = (
  initial: number,
  paint: (value: number) => void,
  config: SpringConfig = {},
): ScalarSpring => {
  const vec = createVectorSpring([initial], ([next]) => {
    paint(next)
  }, config)

  return {
    get value() {
      return vec.value[0]
    },
    get velocity() {
      return vec.velocity[0]
    },
    get animating() {
      return vec.animating
    },
    set: next => {
      vec.set([next])
    },
    to: (target, velocity, configOverride) => {
      vec.to([target], velocity !== undefined ? [velocity] : undefined, configOverride)
    },
    stop: vec.stop,
    destroy: vec.destroy,
  }
}

interface PointerSample {
  x: number
  y: number
  time: number
}

/**
 * Pointer-capture drag binding with touch scroll arbitration, SVG child capture guard,
 * smoothed release velocity tracking, and blur/visibility/contextmenu recovery.
 * Returns a dispose callback for deterministic Vue `onBeforeUnmount` cleanup.
 */
export const bindDrag = (handle: HTMLElement, options: BindDragOptions): (() => void) => {
  const {
    axis = options.horizontal ? 'x' : 'both',
    native = false,
    touchSlop = 7,
    focusOnStart = true,
    deferCapture = false,
    dragThreshold,
    ignoreSelector,
    enabled,
    start,
    move,
    end,
  } = options

  const doc = handle.ownerDocument
  const view = doc.defaultView
  if (!view) return () => {}

  const rootController = new AbortController()
  let activeDrag: AbortController | undefined

  handle.addEventListener('pointerdown', (downEvent: PointerEvent) => {
    if (activeDrag != null || downEvent.button !== 0 || !downEvent.isPrimary || downEvent.ctrlKey) return
    if (ignoreSelector && (downEvent.target as Element | null)?.closest(ignoreSelector)) return
    if (enabled && !enabled()) return

    const dragController = new AbortController()
    const listenerOpts = { signal: dragController.signal, capture: true }
    const origin = downEvent
    const threshold = Math.max(1, dragThreshold ?? touchSlop)
    const pendingDrag = deferCapture || (origin.pointerType === 'touch' && !native && axis !== 'both')
    let started = false
    const samples: PointerSample[] = [{
      x: origin.clientX,
      y: origin.clientY,
      time: origin.timeStamp,
    }]
    activeDrag = dragController

    const begin = (): boolean => {
      if (start?.(origin) === false) return false
      started = true
      handle.dataset.pointerActive = ''
      if (!native) {
        if (focusOnStart) handle.focus({ preventScroll: true })
        try {
          handle.setPointerCapture(origin.pointerId)
        } catch {
          // Synthetic or detached elements may reject pointer capture safely
        }
      }
      return true
    }

    // Deferred-capture drags release over the handle (pointer capture swallows the pointerup
    // target), so suppressing the following synthetic click prevents accidental child activation.
    const blockNextClick = () => {
      let timer: ReturnType<typeof setTimeout> | undefined
      const cleanup = () => {
        if (timer !== undefined) {
          clearTimeout(timer)
          timer = undefined
        }
        view.removeEventListener('click', onClick, true)
      }
      const onClick = (clickEvent: Event) => {
        clickEvent.stopPropagation()
        clickEvent.stopImmediatePropagation()
        clickEvent.preventDefault()
        cleanup()
      }
      view.addEventListener('click', onClick, true)
      timer = setTimeout(cleanup, 120)
    }

    const finish = (event: PointerEvent | Event, released = false) => {
      if (activeDrag !== dragController) return
      activeDrag = undefined
      dragController.abort()
      if (!started) return
      if (deferCapture) blockNextClick()

      delete handle.dataset.pointerActive
      if (!native) {
        try {
          if (handle.hasPointerCapture(origin.pointerId)) {
            handle.releasePointerCapture(origin.pointerId)
          }
        } catch {
          // Ignore if already released by browser
        }
      }

      const last = samples[samples.length - 1]
      const first = samples[0]
      const age = released ? Math.max(0, event.timeStamp - last.time) : Infinity
      const seconds = Math.max(0.008, (last.time - first.time) / 1000)
      const weight = Number.isFinite(age) ? Math.max(0, 1 - age / 100) : 0

      end?.(event, {
        released,
        vx: ((last.x - first.x) * weight) / seconds,
        vy: ((last.y - first.y) * weight) / seconds,
        dx: last.x - origin.clientX,
        dy: last.y - origin.clientY,
      })
    }

    if (!pendingDrag) {
      if (!begin()) {
        finish(origin, false)
        return
      }
      if (!native && origin.pointerType === 'mouse') {
        origin.preventDefault()
      }
    }

    view.addEventListener('pointermove', (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== origin.pointerId) return
      if (moveEvent.pointerType === 'mouse' && (moveEvent.buttons & 1) === 0) {
        finish(moveEvent, false)
        return
      }

      const dx = moveEvent.clientX - origin.clientX
      const dy = moveEvent.clientY - origin.clientY

      if (!started) {
        const absX = Math.abs(dx)
        const absY = Math.abs(dy)
        if (axis === 'x') {
          if (absY >= threshold && absY >= absX) {
            finish(moveEvent, false)
            return
          }
          if (absX < threshold || absX <= absY) return
        } else if (axis === 'y') {
          if (absX >= threshold && absX >= absY) {
            finish(moveEvent, false)
            return
          }
          if (absY < threshold || absY <= absX) return
        } else if (Math.hypot(dx, dy) < threshold) {
          return
        }
        if (!begin()) {
          finish(moveEvent, false)
          return
        }
      }

      const point: PointerSample = {
        x: moveEvent.clientX,
        y: moveEvent.clientY,
        time: moveEvent.timeStamp,
      }
      samples.push(point)
      while (samples.length > 2 && point.time - samples[1].time >= 100) {
        samples.shift()
      }
      move?.(moveEvent, { dx, dy })
    }, listenerOpts)

    for (const type of ['pointerup', 'pointercancel', 'lostpointercapture'] as const) {
      view.addEventListener(type, (event: Event) => {
        const pointerEvent = event as PointerEvent
        if (pointerEvent.pointerId !== origin.pointerId) return
        // Child SVGs can briefly receive/lose capture before transfer; ignore non-handle loss
        if (type === 'lostpointercapture' && pointerEvent.composedPath()[0] !== handle) return
        finish(pointerEvent, type === 'pointerup')
      }, listenerOpts)
    }

    for (const type of ['contextmenu', 'blur', 'pagehide'] as const) {
      view.addEventListener(type, event => {
        finish(event, false)
      }, { signal: dragController.signal, capture: type === 'contextmenu' })
    }

    doc.addEventListener('visibilitychange', event => {
      finish(event, false)
    }, listenerOpts)
  }, { signal: rootController.signal })

  return () => {
    activeDrag?.abort()
    activeDrag = undefined
    delete handle.dataset.pointerActive
    rootController.abort()
  }
}

/**
 * Safe Web Animations API helper that obeys reduced-motion & `disableAnimation`.
 */
export const animateElement = (
  element: Element | null | undefined,
  keyframes: Keyframe[] | PropertyIndexedKeyframes,
  options: KeyframeAnimationOptions,
  customCheck?: () => boolean,
): Animation | null => {
  if (!element || typeof element.animate !== 'function' || !isMotionEnabled(customCheck)) {
    return null
  }
  try {
    return element.animate(keyframes, options)
  } catch {
    return null
  }
}

export const vibrateOnTouch = (event?: PointerEvent | null, durationMs = 10): void => {
  if (event?.pointerType !== 'touch' || typeof navigator === 'undefined') return
  navigator.vibrate?.(durationMs)
}
