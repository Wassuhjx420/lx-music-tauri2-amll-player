import { onBeforeUnmount, ref, shallowRef, watch, type Ref } from '@common/utils/vueTools'
import { loadAmllCover } from '@renderer/components/layout/PlayDetail/amllIsolationBg'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'

export interface CoverTone {
  dominant: string
  deep: string
  deepLight: string
  deepGradient: string
  deepLightGradient: string
  card: string
  cardMuted: string
  onCard: string
  isLightCard: boolean
  sourceUrl: string
}

export const DEFAULT_COVER_TONE: CoverTone = {
  dominant: 'rgb(36, 36, 40)',
  deep: 'rgb(28, 28, 34)',
  deepLight: 'rgb(228, 228, 234)',
  deepGradient: 'linear-gradient(180deg, rgba(36, 36, 44, 0.65) 0%, rgba(11, 11, 13, 0) 440px)',
  deepLightGradient: 'linear-gradient(180deg, rgba(220, 220, 228, 0.72) 0%, rgba(255, 255, 255, 0) 440px)',
  card: 'rgb(36, 36, 40)',
  cardMuted: 'rgba(255, 255, 255, 0.68)',
  onCard: '#ffffff',
  isLightCard: false,
  sourceUrl: '',
}

const TONE_CACHE_LIMIT = 1500
const PERSIST_CACHE_LIMIT = 800
const FAILED_CACHE_LIMIT = 500
const FAILED_CACHE_TTL_MS = 60_000
const LEGACY_STORAGE_KEYS = ['ym_cover_tone_rgb_v1', 'ym_cover_tone_rgb_v2'] as const
const STORAGE_KEY = 'ym_cover_tone_rgb_v3'
const THUMB_SIZE = 80
const SAMPLE_SIZE = 36
const PERSIST_FLUSH_DELAY = 1500
const TONE_CONCURRENCY = 4

interface InFlightTask {
  key: string
  promise: Promise<CoverTone>
  waiters: number
  started: boolean
  cancelled: boolean
  abortController: AbortController
  queueRunner: (() => void) | null
}

const toneCache = new Map<string, CoverTone>()
const toneInFlight = new Map<string, InFlightTask>()
const persistedRgbMap = new Map<string, [number, number, number]>()
const failedToneUntil = new Map<string, number>()

const toneWaitQueue: Array<() => void> = []
let toneActiveCount = 0
let persistFlushTimer: number | null = null
let persistIdleHandle: number | null = null

let sampleCanvas: HTMLCanvasElement | null = null
let sampleCtx: CanvasRenderingContext2D | null = null

export const pageAmbientTone = shallowRef<CoverTone | null>(null)

export function setPageAmbientTone(tone: CoverTone | null): void {
  pageAmbientTone.value = tone
}

function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value
}

function clampRgb(value: number): number {
  const rounded = Math.round(value)
  return rounded < 0 ? 0 : rounded > 255 ? 255 : rounded
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255
  const gn = g / 255
  const bn = b / 255
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  const d = max - min

  if (d === 0) return [0, 0, l]
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  let h = 0
  switch (max) {
    case rn:
      h = ((gn - bn) / d + (gn < bn ? 6 : 0)) / 6
      break
    case gn:
      h = ((bn - rn) / d + 2) / 6
      break
    default:
      h = ((rn - gn) / d + 4) / 6
      break
  }
  return [h * 360, s, l]
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const hn = (((h % 360) + 360) % 360) / 360
  if (s === 0) {
    const v = Math.round(clamp01(l) * 255)
    return [v, v, v]
  }
  const hue2rgb = (p: number, q: number, t: number): number => {
    let tn = t
    if (tn < 0) tn += 1
    if (tn > 1) tn -= 1
    if (tn < 1 / 6) return p + (q - p) * 6 * tn
    if (tn < 1 / 2) return q
    if (tn < 2 / 3) return p + (q - p) * (2 / 3 - tn) * 6
    return p
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s
  const p = 2 * l - q
  return [
    Math.round(clamp01(hue2rgb(p, q, hn + 1 / 3)) * 255),
    Math.round(clamp01(hue2rgb(p, q, hn)) * 255),
    Math.round(clamp01(hue2rgb(p, q, hn - 1 / 3)) * 255),
  ]
}

function relativeLuminance(r: number, g: number, b: number): number {
  const toLin = (v: number): number => {
    const n = v / 255
    return n <= 0.03928 ? n / 12.92 : Math.pow((n + 0.055) / 1.055, 2.4)
  }
  return 0.2126 * toLin(r) + 0.7152 * toLin(g) + 0.0722 * toLin(b)
}

function hueDistance(a: number, b: number): number {
  const diff = Math.abs(a - b) % 360
  return diff > 180 ? 360 - diff : diff
}

/**
 * 归一化常见音源 CDN 的封面链接（统一协议、去除尺寸裁剪参数），
 * 避免同一张封面在歌单墙/唱片架/详情页之间因缩略图参数不同而重复拉取取色。
 */
export function normalizeCoverToneKey(url: string | null | undefined): string {
  const trimmed = (url ?? '').trim()
  if (!trimmed) return ''
  if (!/^https?:\/\//i.test(trimmed)) return trimmed

  // 网易云：统一 https 并去掉 param=WxH 尺寸参数
  if (/^https?:\/\/p\d+\.music\.126\.net\//i.test(trimmed)) {
    const httpsUrl = trimmed.replace(/^http:\/\//i, 'https://')
    const [base, query = ''] = httpsUrl.split('?')
    if (!query) return base
    const kept = query
      .split('&')
      .filter(part => part && !/^param=\d+y\d+$/i.test(part))
    return kept.length ? `${base}?${kept.join('&')}` : base
  }

  // QQ 音乐：统一 https 并将 RxxxXxxxM000 归一化
  if (/^https?:\/\/y\.gtimg\.cn\/music\/photo_new\/T00[12]R\d+x\d+M000/i.test(trimmed)) {
    return trimmed
      .replace(/^http:\/\//i, 'https://')
      .replace(/R\d+x\d+M000/i, 'R0x0M000')
  }

  // 酷狗：统一 https 并将 stdmusic/<size>/ 归一化
  if (/^https?:\/\/imge\.kugou\.com\/stdmusic\/(?:\{size\}|\d+)\//i.test(trimmed)) {
    return trimmed
      .replace(/^http:\/\//i, 'https://')
      .replace(/(imge\.kugou\.com\/stdmusic\/)(?:\{size\}|\d+)\//i, '$10/')
  }

  // 酷我：统一 https
  if (/^https?:\/\/img\d+\.kuwo\.cn\//i.test(trimmed)) {
    return trimmed.replace(/^http:\/\//i, 'https://')
  }

  return trimmed
}

function buildToneFromRgb(r: number, g: number, b: number, sourceUrl: string): CoverTone {
  const [h, rawS, rawL] = rgbToHsl(r, g, b)
  const chromatic = rawS > 0.12
  const sat = chromatic ? Math.min(rawS, 0.72) : 0

  const [dr, dg, db] = hslToRgb(h, sat, chromatic ? 0.30 : 0.18)
  const [dlr, dlg, dlb] = hslToRgb(h, Math.min(sat, 0.56), chromatic ? 0.80 : 0.90)

  let cardL: number
  if (chromatic) {
    cardL = Math.min(0.78, Math.max(0.24, rawL))
  } else if (rawL < 0.28) {
    // 极暗/纯黑封面映射到克制的炭黑区间，避免被强行拉灰
    cardL = 0.15 + (rawL / 0.28) * 0.09
  } else if (rawL > 0.78) {
    // 纯白/极浅封面保持干净浅灰白，避免脏灰
    cardL = 0.84 + ((rawL - 0.78) / 0.22) * 0.06
  } else {
    cardL = rawL
  }

  const [cr, cg, cb] = hslToRgb(h, sat, cardL)

  // 0.34 阈值兼顾亮黄/浅橙/亮青等高明度色块的可读性
  const isLightCard = relativeLuminance(cr, cg, cb) > 0.34
  return {
    dominant: `rgb(${r}, ${g}, ${b})`,
    deep: `rgb(${dr}, ${dg}, ${db})`,
    deepLight: `rgb(${dlr}, ${dlg}, ${dlb})`,
    deepGradient: `linear-gradient(180deg, rgba(${dr}, ${dg}, ${db}, 0.98) 0%, rgba(${dr}, ${dg}, ${db}, 0.55) 288px, rgba(11, 11, 13, 0) 640px)`,
    deepLightGradient: `linear-gradient(180deg, rgba(${dlr}, ${dlg}, ${dlb}, 0.92) 0%, rgba(${dlr}, ${dlg}, ${dlb}, 0.46) 288px, rgba(255, 255, 255, 0) 640px)`,
    card: `rgb(${cr}, ${cg}, ${cb})`,
    cardMuted: isLightCard ? 'rgba(11, 11, 13, 0.66)' : 'rgba(255, 255, 255, 0.72)',
    onCard: isLightCard ? '#0b0b0d' : '#ffffff',
    isLightCard,
    sourceUrl,
  }
}

function getSampleContext(width: number, height: number): CanvasRenderingContext2D | null {
  if (!sampleCanvas) {
    sampleCanvas = document.createElement('canvas')
  }
  if (sampleCanvas.width !== width) sampleCanvas.width = width
  if (sampleCanvas.height !== height) sampleCanvas.height = height
  if (!sampleCtx) {
    sampleCtx = sampleCanvas.getContext('2d', { willReadFrequently: true })
  }
  if (sampleCtx) {
    sampleCtx.imageSmoothingEnabled = true
    sampleCtx.imageSmoothingQuality = 'low'
  }
  return sampleCtx
}

onWindowDeepSleep(() => {
  if (sampleCanvas) {
    sampleCanvas.width = 0
    sampleCanvas.height = 0
    sampleCanvas = null
    sampleCtx = null
  }
})

async function sampleCoverPixels(image: HTMLImageElement): Promise<ImageData | null> {
  const srcW = image.naturalWidth
  const srcH = image.naturalHeight
  if (srcW <= 0 || srcH <= 0) return null

  const scale = Math.min(1, SAMPLE_SIZE / Math.max(srcW, srcH))
  const width = Math.max(1, Math.round(srcW * scale))
  const height = Math.max(1, Math.round(srcH * scale))

  if (typeof createImageBitmap === 'function') {
    let bitmap: ImageBitmap | null = null
    try {
      bitmap = await createImageBitmap(image, {
        resizeWidth: width,
        resizeHeight: height,
        resizeQuality: 'low',
      })
      const ctx = getSampleContext(width, height)
      if (!ctx) return null
      ctx.clearRect(0, 0, width, height)
      ctx.drawImage(bitmap, 0, 0, width, height)
      return ctx.getImageData(0, 0, width, height)
    } catch {
      // fallback to direct drawImage
    } finally {
      bitmap?.close()
    }
  }

  const ctx = getSampleContext(width, height)
  if (!ctx) return null
  ctx.clearRect(0, 0, width, height)
  ctx.drawImage(image, 0, 0, width, height)
  return ctx.getImageData(0, 0, width, height)
}

/**
 * 对齐 YesPlayMusic (`cover_color.dart`) 的 RGB Chroma 主色提取：
 * 1. 每通道 4-bit 量化为 4096 桶，零对象分配；
 * 2. 用 RGB 色度 chroma = max - min（而非会在近白/近黑处失真放大的 HSL 饱和度）打分：
 *    score = count * (0.01 + chroma²)，对极暗/极亮桶降权至 0.15；
 * 3. 若高色度像素不足 4%，视为黑白/素色封面并返回整体均值；
 * 4. 否则围绕胜出桶色相 ±18° 聚合所有足够鲜明且明度适中的桶，输出稳定自然的代表色。
 */
function extractRepresentativeRgb(imageData: ImageData): [number, number, number] {
  const data = imageData.data
  const count = new Int32Array(4096)
  const sumR = new Int32Array(4096)
  const sumG = new Int32Array(4096)
  const sumB = new Int32Array(4096)

  let total = 0
  let ar = 0
  let ag = 0
  let ab = 0

  for (let i = 0; i + 3 < data.length; i += 4) {
    if (data[i + 3] < 128) continue
    const r = data[i]
    const g = data[i + 1]
    const b = data[i + 2]
    const k = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4)
    count[k]++
    sumR[k] += r
    sumG[k] += g
    sumB[k] += b
    total++
    ar += r
    ag += g
    ab += b
  }

  if (total === 0) return [36, 36, 40]
  const avgRgb: [number, number, number] = [
    clampRgb(ar / total),
    clampRgb(ag / total),
    clampRgb(ab / total),
  ]

  let best = -1
  let bestScore = 0
  let chromaticPixels = 0

  for (let k = 0; k < 4096; k++) {
    const n = count[k]
    if (n === 0) continue
    const r = sumR[k] / n / 255
    const g = sumG[k] / n / 255
    const b = sumB[k] / n / 255
    const mx = Math.max(r, g, b)
    const mn = Math.min(r, g, b)
    const chroma = mx - mn
    const l = (mx + mn) / 2
    if (chroma > 0.16) chromaticPixels += n
    let w = 0.01 + chroma * chroma
    if (l < 0.12 || l > 0.92) w *= 0.15
    const score = n * w
    if (score > bestScore) {
      bestScore = score
      best = k
    }
  }

  if (best < 0 || chromaticPixels < total * 0.04) return avgRgb

  const seedR = sumR[best] / count[best]
  const seedG = sumG[best] / count[best]
  const seedB = sumB[best] / count[best]
  const [seedHue] = rgbToHsl(seedR, seedG, seedB)

  let blendN = 0
  let blendR = 0
  let blendG = 0
  let blendB = 0

  for (let k = 0; k < 4096; k++) {
    const c = count[k]
    if (c === 0) continue
    const br = sumR[k] / c
    const bg = sumG[k] / c
    const bb = sumB[k] / c
    const [h, s, l] = rgbToHsl(br, bg, bb)
    if (s < 0.2 || l < 0.12 || l > 0.92) continue
    if (hueDistance(h, seedHue) > 18) continue
    blendN += c
    blendR += sumR[k]
    blendG += sumG[k]
    blendB += sumB[k]
  }

  if (blendN === 0) return [clampRgb(seedR), clampRgb(seedG), clampRgb(seedB)]
  return [
    clampRgb(blendR / blendN),
    clampRgb(blendG / blendN),
    clampRgb(blendB / blendN),
  ]
}

function setToneCacheEntry(key: string, tone: CoverTone): void {
  toneCache.delete(key)
  toneCache.set(key, tone)
  while (toneCache.size > TONE_CACHE_LIMIT) {
    const oldest = toneCache.keys().next().value
    if (oldest === undefined) break
    toneCache.delete(oldest)
  }
}

function setPersistedRgb(key: string, rgb: [number, number, number]): void {
  persistedRgbMap.delete(key)
  persistedRgbMap.set(key, rgb)
  while (persistedRgbMap.size > PERSIST_CACHE_LIMIT) {
    const oldest = persistedRgbMap.keys().next().value
    if (oldest === undefined) break
    persistedRgbMap.delete(oldest)
  }
}

function markFailedTone(key: string): void {
  failedToneUntil.delete(key)
  failedToneUntil.set(key, Date.now() + FAILED_CACHE_TTL_MS)
  while (failedToneUntil.size > FAILED_CACHE_LIMIT) {
    const oldest = failedToneUntil.keys().next().value
    if (oldest === undefined) break
    failedToneUntil.delete(oldest)
  }
}

function isRecentlyFailed(key: string): boolean {
  const until = failedToneUntil.get(key)
  if (until === undefined) return false
  if (Date.now() < until) return true
  failedToneUntil.delete(key)
  return false
}

function getLocalStorage(): Storage | null {
  try {
    if (typeof window === 'undefined') return null
    return window.localStorage || null
  } catch {
    return null
  }
}

function writePersistedRgbCache(): void {
  persistIdleHandle = null
  const storage = getLocalStorage()
  if (!storage) return
  try {
    const serialized = JSON.stringify(
      Array.from(persistedRgbMap.entries()).map(([key, [r, g, b]]) => [key, r, g, b]),
    )
    storage.setItem(STORAGE_KEY, serialized)
  } catch {
    // 配额溢出等场景直接忽略，内存缓存仍生效
  }
}

function flushPersistedRgbCache(): void {
  persistFlushTimer = null
  if (typeof window !== 'undefined' && typeof window.requestIdleCallback === 'function') {
    if (persistIdleHandle != null) return
    persistIdleHandle = window.requestIdleCallback(writePersistedRgbCache, { timeout: 2500 })
    return
  }
  writePersistedRgbCache()
}

function schedulePersistFlush(): void {
  if (!getLocalStorage() || typeof window.setTimeout !== 'function') return
  if (persistFlushTimer != null) return
  persistFlushTimer = window.setTimeout(flushPersistedRgbCache, PERSIST_FLUSH_DELAY)
}

function hydratePersistedRgbCache(): void {
  const storage = getLocalStorage()
  if (!storage) return
  try {
    // 清理旧版缓存，避免冗余占用 localStorage 或残留旧算法色值
    for (const oldKey of LEGACY_STORAGE_KEYS) storage.removeItem(oldKey)
    const raw = storage.getItem(STORAGE_KEY)
    if (!raw) return
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return
    for (const entry of parsed) {
      if (!Array.isArray(entry) || entry.length < 4) continue
      const [rawKey, r, g, b] = entry
      if (typeof rawKey !== 'string' || !rawKey.trim()) continue
      if (typeof r !== 'number' || typeof g !== 'number' || typeof b !== 'number') continue
      if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) continue
      const key = normalizeCoverToneKey(rawKey)
      if (!key) continue
      const rgb: [number, number, number] = [clampRgb(r), clampRgb(g), clampRgb(b)]
      setPersistedRgb(key, rgb)
      setToneCacheEntry(key, buildToneFromRgb(rgb[0], rgb[1], rgb[2], key))
    }
  } catch {
    // 持久化数据损坏时忽略，当作冷启动
  }
}

function cacheTone(key: string, tone: CoverTone, rgb: [number, number, number]): void {
  failedToneUntil.delete(key)
  setToneCacheEntry(key, tone)
  setPersistedRgb(key, rgb)
  schedulePersistFlush()
}

hydratePersistedRgbCache()

export function getCachedCoverTone(url: string | null | undefined): CoverTone | null {
  const key = normalizeCoverToneKey(url)
  if (!key) return null
  return toneCache.get(key) ?? null
}

function drainToneQueue(): void {
  while (toneActiveCount < TONE_CONCURRENCY) {
    const start = toneWaitQueue.shift()
    if (!start) break
    toneActiveCount++
    start()
  }
}

function releaseToneSlot(): void {
  toneActiveCount--
  drainToneQueue()
}

async function extractCoverTone(
  rawUrl: string,
  cacheKey: string,
  signal: AbortSignal,
): Promise<CoverTone> {
  if (signal.aborted) return DEFAULT_COVER_TONE
  let image: HTMLImageElement | null = null
  let blobUrl: string | null = null
  try {
    const fetchUrl = toThumbPicUrl(rawUrl, THUMB_SIZE)
    let loaded: Awaited<ReturnType<typeof loadAmllCover>>
    try {
      loaded = await loadAmllCover(fetchUrl, signal)
    } catch (err) {
      if (fetchUrl === rawUrl || signal.aborted) throw err
      loaded = await loadAmllCover(rawUrl, signal)
    }
    if (signal.aborted) return DEFAULT_COVER_TONE
    image = loaded.image
    blobUrl = loaded.blobUrl
    const imageData = await sampleCoverPixels(image)
    if (!imageData || signal.aborted) return DEFAULT_COVER_TONE
    const [r, g, b] = extractRepresentativeRgb(imageData)
    const tone = buildToneFromRgb(r, g, b, cacheKey)
    cacheTone(cacheKey, tone, [r, g, b])
    return tone
  } catch {
    if (!signal.aborted) markFailedTone(cacheKey)
    return DEFAULT_COVER_TONE
  } finally {
    if (image) {
      image.src = ''
      image.removeAttribute('src')
    }
    if (blobUrl) URL.revokeObjectURL(blobUrl)
  }
}

function acquireSharedTask(
  rawUrl: string,
  key: string,
  priority: 'high' | 'normal',
): InFlightTask {
  const existing = toneInFlight.get(key)
  if (existing && !existing.cancelled) {
    existing.waiters++
    // 若后来有高优先级调用方加入，且任务还在排队，提升至队首
    if (priority === 'high' && !existing.started && existing.queueRunner) {
      const idx = toneWaitQueue.indexOf(existing.queueRunner)
      if (idx > 0) {
        toneWaitQueue.splice(idx, 1)
        toneWaitQueue.unshift(existing.queueRunner)
      }
    }
    return existing
  }

  const abortController = new AbortController()
  let resolveTask!: (tone: CoverTone) => void
  const promise = new Promise<CoverTone>(resolve => {
    resolveTask = resolve
  })

  const task: InFlightTask = {
    key,
    promise,
    waiters: 1,
    started: false,
    cancelled: false,
    abortController,
    queueRunner: null,
  }

  const start = () => {
    task.queueRunner = null
    if (task.cancelled || task.waiters <= 0) {
      task.cancelled = true
      if (toneInFlight.get(key) === task) toneInFlight.delete(key)
      resolveTask(DEFAULT_COVER_TONE)
      releaseToneSlot()
      return
    }
    task.started = true
    extractCoverTone(rawUrl, key, abortController.signal)
      .then(resolveTask, () => {
        resolveTask(DEFAULT_COVER_TONE)
      })
      .finally(() => {
        if (toneInFlight.get(key) === task) toneInFlight.delete(key)
        releaseToneSlot()
      })
  }

  task.queueRunner = start
  toneInFlight.set(key, task)
  if (priority === 'high') {
    toneWaitQueue.unshift(start)
  } else {
    toneWaitQueue.push(start)
  }
  drainToneQueue()
  return task
}

function releaseWaiter(task: InFlightTask): void {
  task.waiters = Math.max(0, task.waiters - 1)
  if (task.waiters > 0) return
  // 只有所有等待方都取消时，才中止底层任务
  task.cancelled = true
  task.abortController.abort()
  if (toneInFlight.get(task.key) === task) toneInFlight.delete(task.key)
  if (!task.started && task.queueRunner) {
    const idx = toneWaitQueue.indexOf(task.queueRunner)
    if (idx >= 0) toneWaitQueue.splice(idx, 1)
    task.queueRunner = null
  }
}

export async function resolveCoverTone(
  sourceUrl: string,
  signal?: AbortSignal,
  options?: { priority?: 'high' | 'normal' },
): Promise<CoverTone> {
  const trimmed = sourceUrl.trim()
  if (!trimmed || signal?.aborted) return DEFAULT_COVER_TONE

  const key = normalizeCoverToneKey(trimmed)
  if (!key) return DEFAULT_COVER_TONE

  const cached = toneCache.get(key)
  if (cached) {
    toneCache.delete(key)
    toneCache.set(key, cached)
    return cached
  }

  if (isRecentlyFailed(key)) return DEFAULT_COVER_TONE

  const priority = options?.priority === 'high' ? 'high' : 'normal'
  const task = acquireSharedTask(trimmed, key, priority)

  if (!signal) {
    try {
      return await task.promise
    } finally {
      task.waiters = Math.max(0, task.waiters - 1)
    }
  }

  return await new Promise<CoverTone>(resolve => {
    let settled = false
    const cleanup = () => {
      signal.removeEventListener('abort', onAbort)
    }
    const onAbort = () => {
      if (settled) return
      settled = true
      cleanup()
      releaseWaiter(task)
      resolve(DEFAULT_COVER_TONE)
    }
    signal.addEventListener('abort', onAbort, { once: true })
    void task.promise.then(tone => {
      if (settled) return
      settled = true
      cleanup()
      task.waiters = Math.max(0, task.waiters - 1)
      resolve(tone)
    })
  })
}

export function useCoverTone(
  coverUrl: Ref<string> | (() => string),
  options: { syncAmbient?: boolean } = {},
) {
  const tone = ref<CoverTone>(DEFAULT_COVER_TONE)
  let abortController: AbortController | null = null
  let isActive = true

  const getUrl = (): string => (typeof coverUrl === 'function' ? coverUrl() : coverUrl.value)

  const syncAmbient = (nextTone: CoverTone | null) => {
    if (!options.syncAmbient) return
    if (isActive) {
      setPageAmbientTone(nextTone)
    }
  }

  const load = async(url: string) => {
    abortController?.abort()
    const cleanUrl = (url || '').trim()
    if (!cleanUrl) {
      tone.value = DEFAULT_COVER_TONE
      syncAmbient(null)
      return
    }

    const cached = getCachedCoverTone(cleanUrl)
    if (cached) {
      tone.value = cached
      syncAmbient(cached)
      return
    }

    const controller = new AbortController()
    abortController = controller
    const nextTone = await resolveCoverTone(cleanUrl, controller.signal, { priority: 'high' })
    if (controller.signal.aborted || !isActive) return
    tone.value = nextTone
    syncAmbient(nextTone)
  }

  const stopWatch = watch(
    getUrl,
    (nextUrl) => {
      void load(nextUrl)
    },
    { immediate: true },
  )

  onBeforeUnmount(() => {
    isActive = false
    stopWatch()
    abortController?.abort()
    if (options.syncAmbient) setPageAmbientTone(null)
  })

  return {
    tone,
  }
}
