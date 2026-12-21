import { onBeforeUnmount, ref, shallowRef, watch, type Ref } from '@common/utils/vueTools'
import { loadAmllCover } from '@renderer/components/layout/PlayDetail/amllIsolationBg'
import { extractDominantOkLabPalette } from '@renderer/components/layout/PlayDetail/amllPalette'
import { toThumbPicUrl } from '@renderer/components/common/musicPicLoader'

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

const TONE_CACHE_LIMIT = 2000
const STORAGE_KEY = 'ym_cover_tone_rgb_v1'
const THUMB_SIZE = 80
const PERSIST_FLUSH_DELAY = 1200
const TONE_CONCURRENCY = 4

const toneCache = new Map<string, CoverTone>()
const toneInFlight = new Map<string, Promise<CoverTone>>()
const persistedRgbMap = new Map<string, [number, number, number]>()

const toneWaitQueue: Array<() => void> = []
let toneActiveCount = 0
let persistFlushTimer: number | null = null

export const pageAmbientTone = shallowRef<CoverTone | null>(null)

export function setPageAmbientTone(tone: CoverTone | null): void {
  pageAmbientTone.value = tone
}

function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value
}

function linearToSrgbChannel(channel: number): number {
  if (channel <= 0.0031308) return 12.92 * channel
  return 1.055 * Math.pow(Math.max(channel, 0), 1 / 2.4) - 0.055
}

function okLabToSrgb(l: number, a: number, b: number): [number, number, number] {
  const lRoot = l + 0.3963377774 * a + 0.2158037573 * b
  const mRoot = l - 0.1055613458 * a - 0.0638541728 * b
  const sRoot = l - 0.0894841775 * a - 1.291485548 * b

  const lc = lRoot * lRoot * lRoot
  const mc = mRoot * mRoot * mRoot
  const sc = sRoot * sRoot * sRoot

  const rLin = 4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc
  const gLin = -1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc
  const bLin = -0.0041960863 * lc - 0.7034186147 * mc + 1.707614701 * sc

  return [
    Math.round(clamp01(linearToSrgbChannel(rLin)) * 255),
    Math.round(clamp01(linearToSrgbChannel(gLin)) * 255),
    Math.round(clamp01(linearToSrgbChannel(bLin)) * 255),
  ]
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

function buildToneFromRgb(r: number, g: number, b: number, sourceUrl: string): CoverTone {
  const [h, rawS, rawL] = rgbToHsl(r, g, b)
  const chromatic = rawS > 0.12
  const sat = chromatic ? Math.min(rawS, 0.72) : 0

  const [dr, dg, db] = hslToRgb(h, sat, chromatic ? 0.29 : 0.16)
  const [dlr, dlg, dlb] = hslToRgb(h, Math.min(sat, 0.52), chromatic ? 0.84 : 0.91)
  const [cr, cg, cb] = hslToRgb(h, sat, Math.min(0.8, Math.max(0.28, rawL)))

  const isLightCard = relativeLuminance(cr, cg, cb) > 0.42
  return {
    dominant: `rgb(${r}, ${g}, ${b})`,
    deep: `rgb(${dr}, ${dg}, ${db})`,
    deepLight: `rgb(${dlr}, ${dlg}, ${dlb})`,
    deepGradient: `linear-gradient(180deg, rgba(${dr}, ${dg}, ${db}, 0.92) 0%, rgba(${dr}, ${dg}, ${db}, 0.42) 190px, rgba(11, 11, 13, 0) 460px)`,
    deepLightGradient: `linear-gradient(180deg, rgba(${dlr}, ${dlg}, ${dlb}, 0.88) 0%, rgba(${dlr}, ${dlg}, ${dlb}, 0.34) 190px, rgba(255, 255, 255, 0) 460px)`,
    card: `rgb(${cr}, ${cg}, ${cb})`,
    cardMuted: isLightCard ? 'rgba(11, 11, 13, 0.66)' : 'rgba(255, 255, 255, 0.72)',
    onCard: isLightCard ? '#0b0b0d' : '#ffffff',
    isLightCard,
    sourceUrl,
  }
}

function pickBestPaletteColor(okLabBuffer: Float32Array): [number, number, number] {
  const count = Math.floor(okLabBuffer.length / 3)
  let bestRgb: [number, number, number] = [36, 36, 40]
  let bestScore = -1
  for (let i = 0; i < count; i++) {
    const rgb = okLabToSrgb(
      okLabBuffer[i * 3],
      okLabBuffer[i * 3 + 1],
      okLabBuffer[i * 3 + 2],
    )
    const [, sat, lum] = rgbToHsl(rgb[0], rgb[1], rgb[2])
    const midLumWeight = 1 - Math.min(0.75, Math.abs(lum - 0.46) * 1.4)
    const score = (0.08 + sat * sat * 2.4) * midLumWeight * (1 - i * 0.12)
    if (score > bestScore) {
      bestScore = score
      bestRgb = rgb
    }
  }
  return bestRgb
}

function setToneCacheEntry(url: string, tone: CoverTone): void {
  toneCache.delete(url)
  toneCache.set(url, tone)
  while (toneCache.size > TONE_CACHE_LIMIT) {
    const oldest = toneCache.keys().next().value
    if (oldest === undefined) break
    toneCache.delete(oldest)
  }
}

function setPersistedRgb(url: string, rgb: [number, number, number]): void {
  persistedRgbMap.delete(url)
  persistedRgbMap.set(url, rgb)
  while (persistedRgbMap.size > TONE_CACHE_LIMIT) {
    const oldest = persistedRgbMap.keys().next().value
    if (oldest === undefined) break
    persistedRgbMap.delete(oldest)
  }
}

function getLocalStorage(): Storage | null {
  try {
    if (typeof window === 'undefined') return null
    return window.localStorage || null
  } catch {
    return null
  }
}

function flushPersistedRgbCache(): void {
  persistFlushTimer = null
  const storage = getLocalStorage()
  if (!storage) return
  try {
    const serialized = JSON.stringify(
      Array.from(persistedRgbMap.entries()).map(([url, [r, g, b]]) => [url, r, g, b]),
    )
    storage.setItem(STORAGE_KEY, serialized)
  } catch {
    // 配额溢出等场景直接忽略，内存缓存仍生效
  }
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
    const raw = storage.getItem(STORAGE_KEY)
    if (!raw) return
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return
    for (const entry of parsed) {
      if (!Array.isArray(entry) || entry.length < 4) continue
      const [url, r, g, b] = entry
      if (typeof url !== 'string' || !url.trim()) continue
      if (typeof r !== 'number' || typeof g !== 'number' || typeof b !== 'number') continue
      if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) continue
      const cleanUrl = url.trim()
      const rgb: [number, number, number] = [clampRgb(r), clampRgb(g), clampRgb(b)]
      setPersistedRgb(cleanUrl, rgb)
      setToneCacheEntry(cleanUrl, buildToneFromRgb(rgb[0], rgb[1], rgb[2], cleanUrl))
    }
  } catch {
    // 持久化数据损坏时忽略，当作冷启动
  }
}

function clampRgb(value: number): number {
  const rounded = Math.round(value)
  return rounded < 0 ? 0 : rounded > 255 ? 255 : rounded
}

function cacheTone(url: string, tone: CoverTone, rgb: [number, number, number]): void {
  setToneCacheEntry(url, tone)
  setPersistedRgb(url, rgb)
  schedulePersistFlush()
}

hydratePersistedRgbCache()

export function getCachedCoverTone(url: string | null | undefined): CoverTone | null {
  const cleanUrl = (url ?? '').trim()
  if (!cleanUrl) return null
  return toneCache.get(cleanUrl) ?? null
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

async function enqueueToneTask(
  priority: 'high' | 'normal',
  runner: () => Promise<CoverTone>,
): Promise<CoverTone> {
  return await new Promise<CoverTone>(resolve => {
    const start = () => {
      runner().then(resolve, () => {
        resolve(DEFAULT_COVER_TONE)
      }).finally(releaseToneSlot)
    }
    if (priority === 'high') {
      toneWaitQueue.unshift(start)
    } else {
      toneWaitQueue.push(start)
    }
    drainToneQueue()
  })
}

async function extractCoverTone(
  trimmed: string,
  signal?: AbortSignal,
): Promise<CoverTone> {
  if (signal?.aborted) return DEFAULT_COVER_TONE
  let image: HTMLImageElement | null = null
  let blobUrl: string | null = null
  try {
    const fetchUrl = toThumbPicUrl(trimmed, THUMB_SIZE)
    let loaded: Awaited<ReturnType<typeof loadAmllCover>>
    try {
      loaded = await loadAmllCover(fetchUrl, signal)
    } catch (err) {
      if (fetchUrl === trimmed || signal?.aborted) throw err
      loaded = await loadAmllCover(trimmed, signal)
    }
    image = loaded.image
    blobUrl = loaded.blobUrl
    const okLab = await extractDominantOkLabPalette(image, 4, `tone:${trimmed}`)
    const [r, g, b] = pickBestPaletteColor(okLab)
    const tone = buildToneFromRgb(r, g, b, trimmed)
    cacheTone(trimmed, tone, [r, g, b])
    return tone
  } catch {
    return DEFAULT_COVER_TONE
  } finally {
    if (image) {
      image.src = ''
      image.removeAttribute('src')
    }
    if (blobUrl) URL.revokeObjectURL(blobUrl)
  }
}

export async function resolveCoverTone(
  sourceUrl: string,
  signal?: AbortSignal,
  options?: { priority?: 'high' | 'normal' },
): Promise<CoverTone> {
  const trimmed = sourceUrl.trim()
  if (!trimmed) return DEFAULT_COVER_TONE
  if (signal?.aborted) return DEFAULT_COVER_TONE

  const cached = toneCache.get(trimmed)
  if (cached) {
    toneCache.delete(trimmed)
    toneCache.set(trimmed, cached)
    return cached
  }

  const inflight = toneInFlight.get(trimmed)
  if (inflight) return inflight

  const priority = options?.priority === 'high' ? 'high' : 'normal'

  const task = enqueueToneTask(priority, async() => await extractCoverTone(trimmed, signal))

  toneInFlight.set(trimmed, task)
  try {
    return await task
  } finally {
    toneInFlight.delete(trimmed)
  }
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

    const cached = toneCache.get(cleanUrl)
    if (cached) {
      tone.value = cached
      syncAmbient(cached)
      return
    }

    const controller = new AbortController()
    abortController = controller
    const nextTone = await resolveCoverTone(cleanUrl, controller.signal)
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
