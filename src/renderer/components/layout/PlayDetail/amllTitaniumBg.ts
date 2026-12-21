/**
 * Wrapper + pool for AMLL 0.7.2's TitaniumRenderer ("钛金属流沙") background.
 *
 * Mirrors `amllIsolationBg.ts`'s pooled lifecycle so closing & reopening
 * PlayDetail reuses the WebGL context (no shader recompilation) while window
 * deep sleep / mode switching disposes it completely.
 */

import { BackgroundRender, TitaniumRenderer } from '@applemusic-like-lyrics/core'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'

const SOFTWARE_WEBGL_RENDERER_RE = /swiftshader|microsoft basic render|llvmpipe|software adapter/i
let cachedSoftwareRenderer: boolean | null = null

/** Cached one-time probe: `true` when WebGL is backed by a software rasterizer. */
const isSoftwareWebGLRenderer = (): boolean => {
  if (cachedSoftwareRenderer !== null) return cachedSoftwareRenderer
  cachedSoftwareRenderer = false
  try {
    const canvas = document.createElement('canvas')
    const gl = canvas.getContext('webgl')
    if (!gl) return cachedSoftwareRenderer
    const debugExt = gl.getExtension('WEBGL_debug_renderer_info')
    const renderer = debugExt
      ? String(gl.getParameter(debugExt.UNMASKED_RENDERER_WEBGL) ?? '')
      : String(gl.getParameter(gl.RENDERER) ?? '')
    gl.getExtension('WEBGL_lose_context')?.loseContext()
    cachedSoftwareRenderer = SOFTWARE_WEBGL_RENDERER_RE.test(renderer)
  } catch {
    cachedSoftwareRenderer = false
  }
  return cachedSoftwareRenderer
}

export const isTitaniumBackgroundSupported = (): boolean => {
  try {
    return TitaniumRenderer.isSupported() && !isSoftwareWebGLRenderer()
  } catch {
    return false
  }
}

export class AmllTitaniumBackground {
  readonly canvas: HTMLCanvasElement

  private bg: BackgroundRender<TitaniumRenderer> | null = null
  private lastAlbumKey = ''
  private albumRequestId = 0
  private disposed = false

  constructor() {
    const bg = BackgroundRender.new(TitaniumRenderer)
    this.bg = bg
    this.canvas = bg.getElement()
    this.canvas.setAttribute('aria-hidden', 'true')

    // BackgroundRender sets pointerEvents='none', zIndex='-1', contain='strict'.
    // Reset zIndex so the canvas paints cleanly inside .root.
    this.canvas.style.zIndex = ''
    this.canvas.style.display = 'block'
    this.canvas.style.width = '100%'
    this.canvas.style.height = '100%'

    bg.setFPS(30)
    bg.setRenderScale(0.6)
    bg.setFlowSpeed(1)
  }

  isDisposed(): boolean {
    return this.disposed || this.bg === null
  }

  async setAlbum(image: HTMLImageElement, cacheKey?: string): Promise<void> {
    const bg = this.bg
    if (this.disposed || !bg) return
    if (cacheKey && cacheKey === this.lastAlbumKey) return
    const requestId = ++this.albumRequestId
    await bg.setAlbum(image)
    if (this.disposed || requestId !== this.albumRequestId) return
    this.lastAlbumKey = cacheKey ?? ''
  }

  setHasLyric(hasLyric: boolean): void {
    this.bg?.setHasLyric(hasLyric)
  }

  setStaticMode(isStatic: boolean): void {
    this.bg?.setStaticMode(isStatic)
  }

  setLowFreqVolume(volume: number): void {
    this.bg?.setLowFreqVolume(volume)
  }

  pause(): void {
    this.bg?.pause()
  }

  resume(): void {
    this.bg?.resume()
  }

  detach(): void {
    this.pause()
    this.setLowFreqVolume(0)
    this.canvas.remove()
  }

  dispose(): void {
    if (this.disposed) return
    this.disposed = true
    this.albumRequestId++
    this.lastAlbumKey = ''
    const bg = this.bg
    this.bg = null
    bg?.dispose()
    this.canvas.remove()
  }
}

const POOLED_TITANIUM_IDLE_DISPOSE_MS = 30_000
let pooledTitanium: AmllTitaniumBackground | null = null
let pooledTitaniumUsers = 0
let pooledTitaniumIdleTimer: ReturnType<typeof setTimeout> | null = null
let deepSleepPoolHookRegistered = false

const clearPooledTitaniumIdleTimer = () => {
  if (pooledTitaniumIdleTimer === null) return
  clearTimeout(pooledTitaniumIdleTimer)
  pooledTitaniumIdleTimer = null
}

const ensureDeepSleepPoolCleanup = () => {
  if (deepSleepPoolHookRegistered) return
  deepSleepPoolHookRegistered = true
  onWindowDeepSleep(() => {
    clearPooledTitaniumIdleTimer()
    if (pooledTitaniumUsers === 0 && pooledTitanium) {
      pooledTitanium.dispose()
      pooledTitanium = null
    }
  })
}

export const acquirePooledTitaniumBackground = (): AmllTitaniumBackground => {
  ensureDeepSleepPoolCleanup()
  clearPooledTitaniumIdleTimer()
  if (pooledTitanium && !pooledTitanium.isDisposed()) {
    pooledTitaniumUsers++
    return pooledTitanium
  }
  if (pooledTitanium) {
    pooledTitanium.dispose()
    pooledTitanium = null
  }
  const bg = new AmllTitaniumBackground()
  pooledTitanium = bg
  pooledTitaniumUsers = 1
  return bg
}

export const releasePooledTitaniumBackground = (
  bg: AmllTitaniumBackground | null,
  forceDispose: boolean,
): void => {
  if (!bg) return
  clearPooledTitaniumIdleTimer()
  if (pooledTitaniumUsers > 0) pooledTitaniumUsers--
  if (pooledTitaniumUsers === 0) {
    bg.detach()
  }
  if (forceDispose && pooledTitaniumUsers === 0) {
    if (pooledTitanium === bg) pooledTitanium = null
    bg.dispose()
    return
  }
  if (!forceDispose && pooledTitaniumUsers === 0 && pooledTitanium) {
    pooledTitaniumIdleTimer = setTimeout(() => {
      pooledTitaniumIdleTimer = null
      if (pooledTitaniumUsers === 0 && pooledTitanium) {
        pooledTitanium.dispose()
        pooledTitanium = null
      }
    }, POOLED_TITANIUM_IDLE_DISPOSE_MS)
  }
}

export const disposePooledTitaniumBackground = (): void => {
  clearPooledTitaniumIdleTimer()
  if (pooledTitaniumUsers === 0 && pooledTitanium) {
    pooledTitanium.dispose()
    pooledTitanium = null
  }
}
