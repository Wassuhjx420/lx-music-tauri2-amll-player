import { type ObjectDirective } from 'vue'

/**
 * Options controlling the soft scroll edge fade mask.
 * Ported from YesPlayMusic's `ScrollEdgeFade` (lib/ui/scroll_edge_fade.dart).
 */
export interface ScrollEdgeFadeOptions {
  /** Scroll axis to fade along (default: 'vertical'). */
  axis?: 'vertical' | 'horizontal'
  /** Maximum size (px) of the fade gradient at each edge. */
  size?: number
  /** Whether the top/leading edge fades when content is scrolled past it. */
  start?: boolean
  /** Whether the bottom/trailing edge fades when more content lies beyond it. */
  end?: boolean
}

export type ScrollEdgeFadeBinding = boolean | ScrollEdgeFadeOptions | undefined

export interface ScrollEdgeFadeController {
  update: (binding?: ScrollEdgeFadeBinding) => void
  destroy: () => void
}

interface NormalizedOptions {
  enabled: boolean
  axis: 'vertical' | 'horizontal'
  size: number
  start: boolean
  end: boolean
}

const DEFAULT_SIZE = 24

const normalizeOptions = (binding: ScrollEdgeFadeBinding): NormalizedOptions => {
  if (binding === false) {
    return { enabled: false, axis: 'vertical', size: DEFAULT_SIZE, start: true, end: true }
  }
  if (binding !== undefined && typeof binding === 'object') {
    return {
      enabled: true,
      axis: binding.axis ?? 'vertical',
      size: binding.size ?? DEFAULT_SIZE,
      start: binding.start ?? true,
      end: binding.end ?? true,
    }
  }
  // `true` / `undefined` → default full fade
  return { enabled: true, axis: 'vertical', size: DEFAULT_SIZE, start: true, end: true }
}

const isSameOptions = (a: NormalizedOptions, b: NormalizedOptions): boolean => {
  return a.enabled === b.enabled && a.axis === b.axis && a.size === b.size && a.start === b.start && a.end === b.end
}

const sameStrength = (a: number, b: number): boolean => {
  return a === b || (a > 0 && a < 1 && b > 0 && b < 1 && Math.abs(a - b) < 0.005)
}

const controllers = new WeakMap<HTMLElement, ScrollEdgeFadeController>()

const createController = (el: HTMLElement): ScrollEdgeFadeController => {
  let options: NormalizedOptions = normalizeOptions(false)
  let rafId: number | null = null
  let attached = false
  let resizeObserver: ResizeObserver | null = null
  let rootObserver: MutationObserver | null = null
  let childObserver: MutationObserver | null = null
  let observedChild: Element | null = null
  let prevStart = -1
  let prevEnd = -1
  let prevHeight = -1

  const resetDedup = () => {
    prevStart = -1
    prevEnd = -1
    prevHeight = -1
  }

  const clearMask = () => {
    el.style.webkitMaskImage = ''
    el.style.maskImage = ''
  }

  const apply = () => {
    const isHoriz = options.axis === 'horizontal'
    const length = isHoriz ? el.clientWidth : el.clientHeight
    const scrollPos = isHoriz ? el.scrollLeft : el.scrollTop
    const scrollTotal = isHoriz ? el.scrollWidth : el.scrollHeight
    const extentBefore = Math.max(0, scrollPos)
    const extentAfter = Math.max(0, scrollTotal - length - scrollPos)
    const size = options.size
    const startStrength = options.start && size > 0 ? Math.min(1, Math.max(0, extentBefore / size)) : 0
    const endStrength = options.end && size > 0 ? Math.min(1, Math.max(0, extentAfter / size)) : 0

    if (sameStrength(prevStart, startStrength) && sameStrength(prevEnd, endStrength) && prevHeight === length) return

    prevStart = startStrength
    prevEnd = endStrength
    prevHeight = length

    if (startStrength <= 0 && endStrength <= 0) {
      clearMask()
      return
    }
    if (length <= 0) {
      clearMask()
      return
    }

    const maxFade = Math.min(size, length / 2)
    const startStop = ((maxFade / length) * 100).toFixed(3)
    const endStop = ((1 - maxFade / length) * 100).toFixed(3)
    const startAlpha = (1 - startStrength).toFixed(3)
    const endAlpha = (1 - endStrength).toFixed(3)
    const direction = isHoriz ? 'to right' : 'to bottom'
    const gradient = `linear-gradient(${direction}, rgba(0, 0, 0, ${startAlpha}) 0%, #000 ${startStop}%, #000 ${endStop}%, rgba(0, 0, 0, ${endAlpha}) 100%)`
    el.style.webkitMaskImage = gradient
    el.style.maskImage = gradient
  }

  const schedule = () => {
    if (rafId != null) return
    rafId = window.requestAnimationFrame(() => {
      rafId = null
      if (!attached || !options.enabled) return
      apply()
    })
  }

  const syncChildObservers = () => {
    const child = el.firstElementChild
    if (child === observedChild) return
    if (observedChild) {
      resizeObserver?.unobserve(observedChild)
      childObserver?.disconnect()
    }
    observedChild = child
    if (!child) return
    resizeObserver?.observe(child)
    childObserver?.observe(child, { attributes: true, attributeFilter: ['style'] })
  }

  const attach = () => {
    if (attached) return
    attached = true
    el.addEventListener('scroll', schedule, { passive: true })
    if (typeof ResizeObserver !== 'undefined') {
      resizeObserver = new ResizeObserver(schedule)
      resizeObserver.observe(el)
    }
    if (typeof MutationObserver !== 'undefined') {
      rootObserver = new MutationObserver(() => {
        syncChildObservers()
        schedule()
      })
      rootObserver.observe(el, { childList: true })
      childObserver = new MutationObserver(schedule)
    }
    syncChildObservers()
    schedule()
  }

  const detach = () => {
    if (rafId != null) {
      window.cancelAnimationFrame(rafId)
      rafId = null
    }
    if (!attached) return
    attached = false
    el.removeEventListener('scroll', schedule)
    resizeObserver?.disconnect()
    resizeObserver = null
    rootObserver?.disconnect()
    rootObserver = null
    childObserver?.disconnect()
    childObserver = null
    observedChild = null
  }

  const update = (binding?: ScrollEdgeFadeBinding) => {
    const next = normalizeOptions(binding)
    const changed = !isSameOptions(options, next)
    options = next

    if (!options.enabled) {
      detach()
      clearMask()
      resetDedup()
      return
    }

    if (changed) resetDedup()

    if (!attached) {
      attach()
      return
    }
    if (changed) schedule()
  }

  const destroy = () => {
    detach()
    clearMask()
    resetDedup()
  }

  return { update, destroy }
}

/**
 * Attach (or update) the scroll edge fade controller on `el`.
 * Returns the controller so callers can destroy it manually.
 */
export const attachScrollEdgeFade = (el: HTMLElement, binding?: ScrollEdgeFadeBinding): ScrollEdgeFadeController => {
  let controller = controllers.get(el)
  if (!controller) {
    controller = createController(el)
    controllers.set(el, controller)
  }
  controller.update(binding)
  return controller
}

/**
 * Global directive `v-scroll-edge-fade`:
 * - `v-scroll-edge-fade` / `v-scroll-edge-fade="true"` → fade both edges (24px)
 * - `v-scroll-edge-fade="false"` → disabled
 * - `v-scroll-edge-fade="{ size, start, end }"` → custom options
 */
export const scrollEdgeFadeDirective: ObjectDirective<HTMLElement, ScrollEdgeFadeBinding> = {
  mounted(el, binding) {
    attachScrollEdgeFade(el, binding.value)
  },
  updated(el, binding) {
    attachScrollEdgeFade(el, binding.value)
  },
  beforeUnmount(el) {
    const controller = controllers.get(el)
    if (!controller) return
    controller.destroy()
    controllers.delete(el)
  },
}
