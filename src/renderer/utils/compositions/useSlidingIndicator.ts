import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
  type ComputedRef,
  type Ref,
} from '@common/utils/vueTools'

export type SlidingIndicatorMode = 'pill' | 'underline' | 'vertical' | '2d'

export interface UseSlidingIndicatorOptions {
  /** Attribute on each item element holding its key (defaults to `data-indicator-key`) */
  attr?: string
  /** Positioning mode driving which CSS transform axes & dimensions are emitted */
  mode?: SlidingIndicatorMode
  /** Module-level key memory across unmount/remount cycles (e.g. shared switcher) */
  persistKey?: string
  /** Optional explicit watch trigger (e.g. list items count) */
  watchSource?: () => unknown
  /** Horizontal inset tweak for underline bars if desired (px) */
  insetX?: number
}

export interface SlidingIndicatorResult {
  pillVisible: Ref<boolean>
  pillAnimate: Ref<boolean>
  pillStyle: ComputedRef<Record<string, string>>
  sync: (animate?: boolean) => void
}

const persistedActiveKeys = new Map<string, string>()

const resolveDomElement = (value: unknown): HTMLElement | null => {
  if (!value) return null
  if (typeof HTMLElement !== 'undefined' && value instanceof HTMLElement) return value
  const maybeComp = value as { $el?: unknown }
  if (maybeComp.$el && typeof HTMLElement !== 'undefined' && maybeComp.$el instanceof HTMLElement) {
    return maybeComp.$el
  }
  return null
}

const normalizeKey = (value: string | number | null | undefined): string => {
  if (value === null || value === undefined || value === '') return ''
  return `${typeof value}:${String(value)}`
}

interface IndicatorRect {
  left: number
  top: number
  width: number
  height: number
}

const findKeyElement = (container: HTMLElement, attr: string, encodedKey: string): HTMLElement | null => {
  if (!encodedKey) return null
  const nodes = container.querySelectorAll(`[${attr}]`)
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i]
    if (typeof HTMLElement !== 'undefined' && node instanceof HTMLElement) {
      if (node.getAttribute(attr) === encodedKey || normalizeKey(node.getAttribute(attr)) === encodedKey) {
        return node
      }
    }
  }
  return null
}

const findElementByRawOrNormalizedKey = (
  container: HTMLElement,
  attr: string,
  rawKey: string | number | null | undefined,
): HTMLElement | null => {
  if (rawKey === null || rawKey === undefined || rawKey === '') return null
  const rawStr = String(rawKey)
  const norm = normalizeKey(rawKey)
  const nodes = container.querySelectorAll(`[${attr}]`)
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i]
    if (typeof HTMLElement !== 'undefined' && node instanceof HTMLElement) {
      const attrVal = node.getAttribute(attr)
      if (attrVal === rawStr || normalizeKey(attrVal) === norm) {
        return node
      }
    }
  }
  return null
}

const measureRect = (container: HTMLElement, item: HTMLElement, insetX: number): IndicatorRect | null => {
  const cWidth = container.offsetWidth
  const cHeight = container.offsetHeight
  if (cWidth <= 0 && cHeight <= 0) return null

  const width = Math.max(0, item.offsetWidth - insetX * 2)
  const height = item.offsetHeight
  if (width <= 0 || height <= 0) return null

  // Walk offsetParent chain so transform animations on ancestors (e.g. popup/reveal slide) cannot skew metrics.
  let left = 0
  let top = 0
  let cur: HTMLElement | null = item
  let steps = 0
  while (cur && cur !== container && steps < 16) {
    left += cur.offsetLeft
    top += cur.offsetTop
    const parent: Element | null = cur.offsetParent
    cur = typeof HTMLElement !== 'undefined' && parent instanceof HTMLElement ? parent : null
    steps++
  }

  if (cur !== container) {
    const containerRect = container.getBoundingClientRect()
    const itemRect = item.getBoundingClientRect()
    if (containerRect.width <= 0 || itemRect.width <= 0 || itemRect.height <= 0) return null
    left = itemRect.left - containerRect.left + container.scrollLeft
    top = itemRect.top - containerRect.top + container.scrollTop
  }

  return {
    left: left + insetX,
    top,
    width,
    height,
  }
}

/**
 * Shared sliding indicator geometry tracker for capsule pills, underline tabs, and vertical nav rails.
 * Keeps transform compositor-only and snaps cleanly across initial mounts, font loads, and resize events.
 */
export function useSlidingIndicator(
  containerRef: Ref<unknown>,
  activeKey: () => string | number | null | undefined,
  options: UseSlidingIndicatorOptions = {},
): SlidingIndicatorResult {
  const attr = options.attr ?? 'data-indicator-key'
  const mode = options.mode ?? 'pill'
  const persistKey = options.persistKey
  const insetX = options.insetX ?? 0

  const pillLeft = ref(0)
  const pillTop = ref(0)
  const pillWidth = ref(0)
  const pillHeight = ref(0)
  const pillVisible = ref(false)
  const pillAnimate = ref(false)

  let resizeObserver: ResizeObserver | null = null
  let resizeRafId: number | null = null
  let retryRafId: number | null = null
  let retryFramesLeft = 0
  let animRaf1: number | null = null
  let animRaf2: number | null = null
  let wasHidden = false
  let lastContainerW = 0
  let lastContainerH = 0
  let lastSyncedNorm = ''

  const cancelAnimRafs = () => {
    if (animRaf1 != null) {
      cancelAnimationFrame(animRaf1)
      animRaf1 = null
    }
    if (animRaf2 != null) {
      cancelAnimationFrame(animRaf2)
      animRaf2 = null
    }
  }

  const applyRect = (rect: IndicatorRect) => {
    if (Math.abs(pillLeft.value - rect.left) >= 0.25) pillLeft.value = rect.left
    if (Math.abs(pillTop.value - rect.top) >= 0.25) pillTop.value = rect.top
    if (Math.abs(pillWidth.value - rect.width) >= 0.25) pillWidth.value = rect.width
    if (Math.abs(pillHeight.value - rect.height) >= 0.25) pillHeight.value = rect.height
  }

  const glideFromTo = (container: HTMLElement, fromRect: IndicatorRect, toRect: IndicatorRect) => {
    cancelAnimRafs()
    pillAnimate.value = false
    applyRect(fromRect)
    pillVisible.value = true
    container.getBoundingClientRect()

    // Defer enabling CSS transition until the browser commits `fromRect`, then apply `toRect`.
    animRaf1 = requestAnimationFrame(() => {
      animRaf1 = null
      pillAnimate.value = true
      animRaf2 = requestAnimationFrame(() => {
        animRaf2 = null
        applyRect(toRect)
      })
    })
  }

  // Returns false when the DOM is not laid out yet so callers can retry on nextTick.
  const measureAndApply = (animate: boolean): boolean => {
    const container = resolveDomElement(containerRef.value)
    const currentRaw = activeKey()
    const currentNorm = normalizeKey(currentRaw)

    if (!container || !currentNorm) {
      cancelAnimRafs()
      pillVisible.value = false
      pillAnimate.value = false
      if (persistKey && !currentNorm) persistedActiveKeys.delete(persistKey)
      return true
    }

    const activeEl = findElementByRawOrNormalizedKey(container, attr, currentRaw)
    if (!activeEl) {
      cancelAnimRafs()
      pillVisible.value = false
      pillAnimate.value = false
      wasHidden = true
      return false
    }

    const nextRect = measureRect(container, activeEl, insetX)
    if (!nextRect) {
      wasHidden = true
      pillVisible.value = false
      pillAnimate.value = false
      return false
    }

    lastContainerW = container.offsetWidth
    lastContainerH = container.offsetHeight
    lastSyncedNorm = currentNorm

    const prevPersistedNorm = persistKey ? persistedActiveKeys.get(persistKey) : undefined
    if (persistKey) persistedActiveKeys.set(persistKey, currentNorm)

    // Handle remount or reveal-from-hidden transition when persistKey records a different previous item
    if (persistKey && (!pillVisible.value || wasHidden) && prevPersistedNorm && prevPersistedNorm !== currentNorm) {
      wasHidden = false
      const prevEl = findKeyElement(container, attr, prevPersistedNorm)
      const prevRect = prevEl ? measureRect(container, prevEl, insetX) : null
      if (prevRect) {
        glideFromTo(container, prevRect, nextRect)
        return true
      }
    }

    wasHidden = false

    if (!animate || !pillVisible.value) {
      cancelAnimRafs()
      pillAnimate.value = false
      applyRect(nextRect)
      pillVisible.value = true
      container.getBoundingClientRect()
      return true
    }

    cancelAnimRafs()
    pillAnimate.value = true
    animRaf1 = requestAnimationFrame(() => {
      animRaf1 = null
      applyRect(nextRect)
    })
    return true
  }

  const sync = (animate = false) => {
    void nextTick(() => {
      measureAndApply(animate)
    })
  }

  const syncNow = (animate = false): boolean => measureAndApply(animate)

  const handleResize = () => {
    if (resizeRafId != null) return
    resizeRafId = requestAnimationFrame(() => {
      resizeRafId = null
      const container = resolveDomElement(containerRef.value)
      if (!container) return
      const w = container.offsetWidth
      const h = container.offsetHeight
      const inFlight = animRaf1 != null || animRaf2 != null
      // Avoid cancelling an active cross-mount glide when ResizeObserver merely reports initial observation at unchanged size.
      if (inFlight && w === lastContainerW && h === lastContainerH && !wasHidden) {
        return
      }
      sync(inFlight)
    })
  }

  const cancelRetries = () => {
    if (retryRafId != null) {
      cancelAnimationFrame(retryRafId)
      retryRafId = null
    }
    retryFramesLeft = 0
  }

  // Retry a few animation frames while the container is still mid-enter-transition (zero rect).
  const scheduleRetry = (frames: number) => {
    cancelRetries()
    retryFramesLeft = frames
    const step = () => {
      retryRafId = null
      if (retryFramesLeft <= 0) return
      retryFramesLeft--
      const el = resolveDomElement(containerRef.value)
      if (!el) {
        retryFramesLeft = 0
        return
      }
      if (syncNow(false)) {
        retryFramesLeft = 0
        return
      }
      if (retryFramesLeft > 0) retryRafId = requestAnimationFrame(step)
    }
    retryRafId = requestAnimationFrame(step)
  }

  const attachResizeObserver = (el: HTMLElement | null) => {
    resizeObserver?.disconnect()
    resizeObserver = null
    if (!el) return
    if (typeof ResizeObserver === 'undefined') return
    resizeObserver = new ResizeObserver(handleResize)
    resizeObserver.observe(el)
  }

  watch(activeKey, () => {
    sync(true)
  })

  if (options.watchSource) {
    watch(options.watchSource, () => {
      const currentNorm = normalizeKey(activeKey())
      const changed = Boolean(lastSyncedNorm && currentNorm && currentNorm !== lastSyncedNorm)
      sync(changed || animRaf1 != null || animRaf2 != null)
    })
  }

  // Container may be created later (e.g. behind a v-if), so re-attach observer & measure whenever it appears.
  watch(
    containerRef,
    (value) => {
      const el = resolveDomElement(value)
      attachResizeObserver(el)
      if (!el) {
        cancelRetries()
        cancelAnimRafs()
        pillVisible.value = false
        pillAnimate.value = false
        return
      }
      cancelRetries()
      if (!syncNow(false)) scheduleRetry(3)
    },
    { flush: 'post' },
  )

  onMounted(() => {
    if (!syncNow(false)) sync(false)
    window.addEventListener('resize', handleResize, { passive: true })
    attachResizeObserver(resolveDomElement(containerRef.value))
    void document.fonts?.ready?.then(() => {
      sync(false)
    })
  })

  onBeforeUnmount(() => {
    window.removeEventListener('resize', handleResize)
    resizeObserver?.disconnect()
    resizeObserver = null
    if (resizeRafId != null) {
      cancelAnimationFrame(resizeRafId)
      resizeRafId = null
    }
    cancelRetries()
    cancelAnimRafs()
  })

  const pillStyle = computed<Record<string, string>>((): Record<string, string> => {
    if (mode === 'vertical') {
      return {
        transform: `translate3d(0, ${pillTop.value}px, 0)`,
        height: `${pillHeight.value}px`,
      }
    }
    if (mode === '2d') {
      return {
        transform: `translate3d(${pillLeft.value}px, ${pillTop.value}px, 0)`,
        width: `${pillWidth.value}px`,
        height: `${pillHeight.value}px`,
      }
    }
    return {
      transform: `translate3d(${pillLeft.value}px, 0, 0)`,
      width: `${pillWidth.value}px`,
    }
  })

  return {
    pillVisible,
    pillAnimate,
    pillStyle,
    sync,
  }
}
