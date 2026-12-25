import { ref } from '@common/utils/vueTools'
import { invoke } from '@tauri-apps/api/core'
import { onWindowVisibilityChange } from '@renderer/utils/ipc'
import { triggerNodeGc } from '@common/utils/nodejs'

const DEEP_SLEEP_DELAY = 15_000
const POST_UNMOUNT_CACHE_CLEAR_DELAY = 150
const ROUTE_CHANGE_TRIM_THRESHOLD = 5
const TRACK_CHANGE_TRIM_THRESHOLD = 4
const FOREGROUND_TRIM_COOLDOWN = 45_000

let isPlaybackActiveGetter: (() => boolean) | null = null

export const setPlaybackActiveGetter = (getter: () => boolean) => {
  isPlaybackActiveGetter = getter
}

export const isWindowVisible = ref(!document.hidden)
export const isWindowMinimized = ref(false)
export const isDeepSleeping = ref(false)
export const isViewHibernated = ref(false)

const sleepListeners = new Set<() => void>()
const deepSleepListeners = new Set<() => void>()
const wakeListeners = new Set<() => void>()
const focusListeners = new Set<() => void>()
const foregroundTrimListeners = new Set<() => void>()
const heavyRenderPauseListeners = new Set<(durationMs: number) => void>()

const HEARTBEAT_THROTTLE_MS = 1200
const HEARTBEAT_CHECK_INTERVAL_MS = 1500

const notifyBackendFrontendVisibility = (visible: boolean) => {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return
  try {
    void invoke('window_set_frontend_visibility', { visible }).catch(() => {})
  } catch {}
}

let lastHeartbeatSentAt = Number.NEGATIVE_INFINITY
let heartbeatTimer: ReturnType<typeof setTimeout> | null = null
let heartbeatRafId: number | null = null

const sendRendererHeartbeat = (force = false) => {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return
  const now = performance.now()
  if (!force && now - lastHeartbeatSentAt < HEARTBEAT_THROTTLE_MS) return
  lastHeartbeatSentAt = now
  try {
    void invoke('window_renderer_heartbeat').catch(() => {})
  } catch {}
}

const stopHeartbeatKeepalive = () => {
  if (heartbeatTimer != null) {
    clearTimeout(heartbeatTimer)
    heartbeatTimer = null
  }
  if (heartbeatRafId != null) {
    window.cancelAnimationFrame(heartbeatRafId)
    heartbeatRafId = null
  }
}

const scheduleHeartbeatCheck = () => {
  if (heartbeatTimer != null) return
  if (!isWindowVisible.value || document.hidden) return
  heartbeatTimer = setTimeout(() => {
    heartbeatTimer = null
    if (!isWindowVisible.value || document.hidden) return
    scheduleHeartbeatCheck()
    if (heartbeatRafId != null) return
    heartbeatRafId = window.requestAnimationFrame(() => {
      heartbeatRafId = null
      if (!isWindowVisible.value || document.hidden) return
      sendRendererHeartbeat()
    })
  }, HEARTBEAT_CHECK_INTERVAL_MS)
}

let heavyRenderResumeAt = 0

export const pauseHeavyRenderTemporarily = (durationMs = 180) => {
  const resumeAt = performance.now() + durationMs
  if (resumeAt > heavyRenderResumeAt) heavyRenderResumeAt = resumeAt
  for (const listener of heavyRenderPauseListeners) {
    try { listener(durationMs) } catch {}
  }
}

export const getHeavyRenderResumeAt = () => heavyRenderResumeAt

export const onHeavyRenderPause = (listener: (durationMs: number) => void) => {
  heavyRenderPauseListeners.add(listener)
  return () => { heavyRenderPauseListeners.delete(listener) }
}

let deepSleepTimer: ReturnType<typeof setTimeout> | null = null
let postUnmountTrimTimer: ReturnType<typeof setTimeout> | null = null
let gcTimer: ReturnType<typeof setTimeout> | null = null
let wakeViewRafId: number | null = null
let wakeViewTimer: ReturnType<typeof setTimeout> | null = null
let foregroundTrimTimer: ReturnType<typeof setTimeout> | null = null
let foregroundIdleId: number | null = null
let foregroundGcTimer: ReturnType<typeof setTimeout> | null = null
let routeChangeCount = 0
let trackChangeCount = 0
let lastForegroundTrimTime = 0
let initialized = false
let hiddenByBackend = false

const triggerGc = () => {
  const gcFn = (window as unknown as { gc?: () => void }).gc
  if (typeof gcFn === 'function') {
    try { gcFn() } catch {}
  }
}

const clearForegroundTrimTimers = () => {
  if (foregroundTrimTimer != null) {
    clearTimeout(foregroundTrimTimer)
    foregroundTrimTimer = null
  }
  if (foregroundIdleId != null && typeof window.cancelIdleCallback === 'function') {
    window.cancelIdleCallback(foregroundIdleId)
    foregroundIdleId = null
  }
  if (foregroundGcTimer != null) {
    clearTimeout(foregroundGcTimer)
    foregroundGcTimer = null
  }
}

const clearTimers = () => {
  if (deepSleepTimer != null) {
    clearTimeout(deepSleepTimer)
    deepSleepTimer = null
  }
  if (postUnmountTrimTimer != null) {
    clearTimeout(postUnmountTrimTimer)
    postUnmountTrimTimer = null
  }
  if (gcTimer != null) {
    clearTimeout(gcTimer)
    gcTimer = null
  }
}

const clearWakeViewSchedule = () => {
  if (wakeViewRafId != null) {
    window.cancelAnimationFrame(wakeViewRafId)
    wakeViewRafId = null
  }
  if (wakeViewTimer != null) {
    clearTimeout(wakeViewTimer)
    wakeViewTimer = null
  }
}

const scheduleViewWake = () => {
  if (!isViewHibernated.value) return
  clearWakeViewSchedule()
  // 先让已常驻的轻量壳层（侧边栏/标题栏/播放栏或详情页）在第 0 帧零阻塞绘制，紧接下一帧恢复当前路由内容
  wakeViewRafId = window.requestAnimationFrame(() => {
    wakeViewRafId = null
    wakeViewTimer = setTimeout(() => {
      wakeViewTimer = null
      if (isWindowVisible.value || !document.hidden) {
        if (!isWindowVisible.value) isWindowVisible.value = true
        isDeepSleeping.value = false
        isViewHibernated.value = false
      }
    }, 0)
  })
}

const executeForegroundTrim = () => {
  foregroundTrimTimer = null
  foregroundIdleId = null
  if (!isWindowVisible.value) return
  lastForegroundTrimTime = Date.now()
  routeChangeCount = 0
  trackChangeCount = 0

  for (const listener of foregroundTrimListeners) {
    try { listener() } catch (err) { console.warn('[windowLifecycle] foregroundTrim listener error', err) }
  }

  triggerNodeGc()

  if (foregroundGcTimer != null) clearTimeout(foregroundGcTimer)
  foregroundGcTimer = setTimeout(() => {
    foregroundGcTimer = null
    if (!isWindowVisible.value || !isPlaybackActiveGetter?.()) {
      triggerGc()
    }
  }, 500)
}

export const recordForegroundActivity = (type: 'route' | 'track') => {
  if (!isWindowVisible.value) return
  if (type === 'route') routeChangeCount++
  else trackChangeCount++

  if (routeChangeCount < ROUTE_CHANGE_TRIM_THRESHOLD && trackChangeCount < TRACK_CHANGE_TRIM_THRESHOLD) {
    return
  }
  if (Date.now() - lastForegroundTrimTime < FOREGROUND_TRIM_COOLDOWN) return
  if (foregroundTrimTimer != null || foregroundIdleId != null) return

  if (typeof window.requestIdleCallback === 'function') {
    foregroundIdleId = window.requestIdleCallback(() => {
      executeForegroundTrim()
    }, { timeout: 2500 })
  } else {
    foregroundTrimTimer = setTimeout(() => {
      executeForegroundTrim()
    }, 1500)
  }
}

const setBackendMemoryTargetLow = (low: boolean) => {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return
  try {
    void invoke('window_set_memory_target_low', { low }).catch(() => {})
  } catch {}
}

const triggerDeepSleep = () => {
  deepSleepTimer = null
  if (isWindowVisible.value) return
  isDeepSleeping.value = true
  isViewHibernated.value = true
  setBackendMemoryTargetLow(true)

  for (const listener of deepSleepListeners) {
    try { listener() } catch (err) { console.warn('[windowLifecycle] deepSleep listener error', err) }
  }

  triggerNodeGc()

  postUnmountTrimTimer = setTimeout(() => {
    postUnmountTrimTimer = null
    if (isWindowVisible.value) return
    try {
      // WebView2 cache managed by Tauri backend
    } catch {}
  }, POST_UNMOUNT_CACHE_CLEAR_DELAY)

  gcTimer = setTimeout(() => {
    gcTimer = null
    if (isWindowVisible.value) return
    triggerGc()
    // Second sweep after 1.2s allows V8 incremental marking from the first pass to compact old space
    gcTimer = setTimeout(() => {
      gcTimer = null
      if (isWindowVisible.value) return
      triggerGc()
    }, 1200)
  }, 350)
}

const setVisibility = (visible: boolean, minimized = false) => {
  isWindowMinimized.value = minimized
  notifyBackendFrontendVisibility(visible)
  if (isWindowVisible.value === visible) {
    if (!visible && (minimized || hiddenByBackend) && deepSleepTimer == null && !isDeepSleeping.value) {
      deepSleepTimer = setTimeout(triggerDeepSleep, DEEP_SLEEP_DELAY)
    }
    return
  }
  isWindowVisible.value = visible

  if (!visible) {
    stopHeartbeatKeepalive()
    clearWakeViewSchedule()
    clearForegroundTrimTimers()
    for (const listener of sleepListeners) {
      try { listener() } catch (err) { console.warn('[windowLifecycle] sleep listener error', err) }
    }
    clearTimers()
    // Only truly minimized/hidden-to-tray windows may enter deep sleep. A window
    // that merely lost focus or is covered by other desktop windows must never
    // unload the router view or destroy WebGL/HLS resources.
    if (minimized || hiddenByBackend) {
      deepSleepTimer = setTimeout(triggerDeepSleep, DEEP_SLEEP_DELAY)
    }
  } else {
    hiddenByBackend = false
    clearTimers()
    isDeepSleeping.value = false
    setBackendMemoryTargetLow(false)
    sendRendererHeartbeat(true)
    scheduleHeartbeatCheck()
    for (const listener of wakeListeners) {
      try { listener() } catch (err) { console.warn('[windowLifecycle] wake listener error', err) }
    }
    scheduleViewWake()
  }
}

export const initWindowLifecycle = () => {
  if (initialized) return () => {}
  initialized = true

  const handleDocumentVisibility = () => {
    if (document.hidden) setVisibility(false, isWindowMinimized.value)
    else setVisibility(true, false)
  }
  const handleWindowWakeSignal = () => {
    if (!document.hidden) {
      setVisibility(true, false)
      scheduleViewWake()
    }
  }
  const handleWindowFocus = () => {
    handleWindowWakeSignal()
    sendRendererHeartbeat(true)
    for (const listener of focusListeners) {
      try { listener() } catch (err) { console.warn('[windowLifecycle] focus listener error', err) }
    }
  }
  document.addEventListener('visibilitychange', handleDocumentVisibility)
  window.addEventListener('focus', handleWindowFocus)
  window.addEventListener('pageshow', handleWindowWakeSignal)

  const offIpc = onWindowVisibilityChange(({ params }) => {
    hiddenByBackend = !params.visible
    setVisibility(params.visible, params.minimized)
  })

  if (isWindowVisible.value && !document.hidden) {
    notifyBackendFrontendVisibility(true)
    sendRendererHeartbeat(true)
    scheduleHeartbeatCheck()
  }

  return () => {
    initialized = false
    stopHeartbeatKeepalive()
    clearTimers()
    clearWakeViewSchedule()
    clearForegroundTrimTimers()
    document.removeEventListener('visibilitychange', handleDocumentVisibility)
    window.removeEventListener('focus', handleWindowFocus)
    window.removeEventListener('pageshow', handleWindowWakeSignal)
    offIpc()
  }
}

export const onWindowSleep = (listener: () => void) => {
  sleepListeners.add(listener)
  return () => { sleepListeners.delete(listener) }
}

export const onWindowDeepSleep = (listener: () => void) => {
  deepSleepListeners.add(listener)
  return () => { deepSleepListeners.delete(listener) }
}

export const onWindowWake = (listener: () => void) => {
  wakeListeners.add(listener)
  return () => { wakeListeners.delete(listener) }
}

export const onWindowFocus = (listener: () => void) => {
  focusListeners.add(listener)
  return () => { focusListeners.delete(listener) }
}

export const onForegroundMemoryTrim = (listener: () => void) => {
  foregroundTrimListeners.add(listener)
  return () => { foregroundTrimListeners.delete(listener) }
}

let idleCacheTrimHandle: number | null = null
let idleCacheTrimIsIdle = false

export const requestIdleCacheTrim = () => {
  if (idleCacheTrimHandle != null) return
  const runTrim = () => {
    idleCacheTrimHandle = null
    idleCacheTrimIsIdle = false
    try {
      // WebView2 cache managed by Tauri backend
    } catch {}
    if (!isWindowVisible.value || !isPlaybackActiveGetter?.()) {
      triggerGc()
    }
  }
  if (typeof window.requestIdleCallback === 'function') {
    idleCacheTrimIsIdle = true
    idleCacheTrimHandle = window.requestIdleCallback(runTrim, { timeout: 1200 })
  } else {
    idleCacheTrimIsIdle = false
    idleCacheTrimHandle = window.setTimeout(runTrim, 250)
  }
}

export const cancelIdleCacheTrim = () => {
  if (idleCacheTrimHandle == null) return
  if (idleCacheTrimIsIdle && typeof window.cancelIdleCallback === 'function') {
    window.cancelIdleCallback(idleCacheTrimHandle)
  } else {
    window.clearTimeout(idleCacheTrimHandle)
  }
  idleCacheTrimHandle = null
  idleCacheTrimIsIdle = false
}
