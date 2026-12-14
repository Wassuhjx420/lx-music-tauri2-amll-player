/**
 * Lightweight album palette extraction inspired by amll-dev/applemusic-like-lyrics
 * (`bg-render/palette` — Storyteller-Studios/Impressionist MIT port), tuned for low CPU & GC.
 */

export type ColorVec3 = [number, number, number]

interface ColorCount {
  color: ColorVec3
  count: number
}

const DEFAULT_SAMPLE_SIZE = 32
const PALETTE_CACHE_LIMIT = 24
const OCTREE_MAX_DEPTH = 6

const D65_X = 0.95047
const D65_Y = 1.0
const D65_Z = 1.0883

const paletteCache = new Map<string, Float32Array>()
const paletteInFlight = new Map<string, Promise<Float32Array>>()

let scratchCanvas: HTMLCanvasElement | null = null
let scratchCtx: CanvasRenderingContext2D | null = null

export function channelToLinear(value: number): number {
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
}

/** Converts normalized sRGB `[0..1]` to perceptually uniform OkLab `[L, a, b]`. */
export function srgbToOkLab(rgb: ColorVec3): ColorVec3 {
  const linearR = channelToLinear(rgb[0])
  const linearG = channelToLinear(rgb[1])
  const linearB = channelToLinear(rgb[2])

  const l = Math.cbrt(0.4122214708 * linearR + 0.5363325363 * linearG + 0.0514459929 * linearB)
  const m = Math.cbrt(0.2119034982 * linearR + 0.6806995451 * linearG + 0.1073969566 * linearB)
  const s = Math.cbrt(0.0883024619 * linearR + 0.2817188376 * linearG + 0.6299787005 * linearB)

  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ]
}

function fxyz(t: number): number {
  return t > 0.008856 ? Math.cbrt(t) : 7.787 * t + 16 / 116
}

function rgbToLab(rgb: ColorVec3): ColorVec3 {
  const r = rgb[0] / 255
  const g = rgb[1] / 255
  const b = rgb[2] / 255
  const x = r * 0.4124 + g * 0.3576 + b * 0.1805
  const y = r * 0.2126 + g * 0.7152 + b * 0.0722
  const z = r * 0.0193 + g * 0.1192 + b * 0.9505
  const fy = fxyz(y / D65_Y)
  return [
    116 * fy - 16,
    500 * (fxyz(x / D65_X) - fy),
    200 * (fy - fxyz(z / D65_Z)),
  ]
}

function distanceSquared(a: ColorVec3, b: ColorVec3): number {
  const dx = a[0] - b[0]
  const dy = a[1] - b[1]
  const dz = a[2] - b[2]
  return dx * dx + dy * dy + dz * dz
}

function createRandom(seed: number): () => number {
  let state = seed >>> 0
  return () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

function seedFromHistogram(entries: readonly ColorCount[]): number {
  let hash = 0x811c9dc5
  for (const { color, count } of entries) {
    hash ^= color[0] & 0xffff
    hash = Math.imul(hash, 0x01000193) >>> 0
    hash ^= color[1] & 0xffff
    hash = Math.imul(hash, 0x01000193) >>> 0
    hash ^= color[2] & 0xffff
    hash = Math.imul(hash, 0x01000193) >>> 0
    hash ^= count & 0xffff
    hash = Math.imul(hash, 0x01000193) >>> 0
  }
  return hash >>> 0
}

function fillPaletteCount(colors: readonly ColorVec3[], targetCount: number): ColorVec3[] {
  if (colors.length === 0) {
    return Array.from({ length: targetCount }, () => [20, 24, 30] as ColorVec3)
  }
  const palette: ColorVec3[] = []
  for (let i = 0; i < targetCount; i++) {
    const src = colors[i % colors.length]
    palette.push([src[0], src[1], src[2]])
  }
  return palette
}

function runKMeans(entries: readonly ColorCount[], clusterCount: number, random: () => number): ColorVec3[] {
  const k = Math.min(clusterCount, entries.length)
  if (k <= 0) return []

  const shuffled = entries.map(entry => entry.color)
  for (let i = shuffled.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1))
    const tmp = shuffled[i]
    shuffled[i] = shuffled[j]
    shuffled[j] = tmp
  }
  const centers: ColorVec3[] = shuffled.slice(0, k).map(c => [c[0], c[1], c[2]])
  const assignments = new Int32Array(entries.length)

  let changed = true
  let iterations = 0
  while (changed && iterations < 120) {
    changed = false
    iterations++

    for (let i = 0; i < entries.length; i++) {
      const target = entries[i].color
      let bestIdx = 0
      let minDist = Number.POSITIVE_INFINITY
      for (let c = 0; c < k; c++) {
        const d = distanceSquared(target, centers[c])
        if (d < minDist) {
          minDist = d
          bestIdx = c
        }
      }
      assignments[i] = bestIdx
    }

    for (let c = 0; c < k; c++) {
      let sumR = 0
      let sumG = 0
      let sumB = 0
      let weight = 0
      for (let i = 0; i < entries.length; i++) {
        if (assignments[i] !== c) continue
        const { color, count } = entries[i]
        sumR += color[0] * count
        sumG += color[1] * count
        sumB += color[2] * count
        weight += count
      }

      if (weight === 0) {
        let farthest: ColorVec3 = centers[c]
        let maxMinDist = -1
        for (const { color } of entries) {
          let nearest = Number.POSITIVE_INFINITY
          for (const center of centers) {
            const d = distanceSquared(color, center)
            if (d < nearest) nearest = d
          }
          if (nearest > maxMinDist) {
            maxMinDist = nearest
            farthest = color
          }
        }
        centers[c] = [farthest[0], farthest[1], farthest[2]]
        changed = true
        continue
      }

      const nextR = sumR / weight
      const nextG = sumG / weight
      const nextB = sumB / weight
      if (
        Math.abs(nextR - centers[c][0]) > 0.25 ||
        Math.abs(nextG - centers[c][1]) > 0.25 ||
        Math.abs(nextB - centers[c][2]) > 0.25
      ) {
        centers[c][0] = nextR
        centers[c][1] = nextG
        centers[c][2] = nextB
        changed = true
      }
    }
  }

  return fillPaletteCount(
    centers.map(c => [
      Math.min(255, Math.max(0, c[0])),
      Math.min(255, Math.max(0, c[1])),
      Math.min(255, Math.max(0, c[2])),
    ]),
    clusterCount,
  )
}

interface OctreeEntry {
  color: ColorVec3
  sampleCount: number
}

class OctreeNode {
  readonly children: Array<OctreeNode | null> = [null, null, null, null, null, null, null, null]
  childCount = 0
  leafNodeCount = 0
  sampleCount = 0
  private redSum = 0
  private greenSum = 0
  private blueSum = 0

  constructor(
    private readonly owner: OctreeQuantizer,
    readonly parentNode: OctreeNode | null,
    readonly indexInParent: number,
  ) {}

  addColor(red: number, green: number, blue: number, depth: number, sampleCount: number): void {
    this.sampleCount += sampleCount
    this.redSum += red * sampleCount
    this.greenSum += green * sampleCount
    this.blueSum += blue * sampleCount

    if (depth === OCTREE_MAX_DEPTH) {
      if (this.leafNodeCount === 0) this.leafNodeCount = 1
      return
    }

    const bitShift = 7 - depth
    const childIndex =
      (((red >> bitShift) & 1) << 2) |
      (((green >> bitShift) & 1) << 1) |
      ((blue >> bitShift) & 1)

    let child = this.children[childIndex]
    if (!child) {
      child = new OctreeNode(this.owner, this, childIndex)
      this.children[childIndex] = child
      this.childCount++
      this.owner.registerNodeAtDepth(child, depth)
    }

    const prevLeaves = child.leafNodeCount
    child.addColor(red, green, blue, depth + 1, sampleCount)
    this.leafNodeCount += child.leafNodeCount - prevLeaves
  }

  collectPaletteColors(result: OctreeEntry[]): void {
    if (this.leafNodeCount === 0) return
    if (this.childCount === 0) {
      result.push({
        color: this.sampleCount === 0
          ? [0, 0, 0]
          : [this.redSum / this.sampleCount, this.greenSum / this.sampleCount, this.blueSum / this.sampleCount],
        sampleCount: this.sampleCount,
      })
      return
    }
    for (const child of this.children) child?.collectPaletteColors(result)
  }

  mergeChildren(): void {
    if (this.childCount === 0 || this.leafNodeCount <= 1) return
    const prevLeaves = this.leafNodeCount
    this.children.fill(null)
    this.childCount = 0
    this.leafNodeCount = this.sampleCount > 0 ? 1 : 0
    const delta = prevLeaves - this.leafNodeCount
    let parent = this.parentNode
    while (parent) {
      parent.leafNodeCount -= delta
      parent = parent.parentNode
    }
  }

  isAttached(): boolean {
    if (!this.parentNode) return true
    if (this.parentNode.children[this.indexInParent] !== this) return false
    let node = this.parentNode
    while (node.parentNode) {
      if (node.parentNode.children[node.indexInParent] !== node) return false
      node = node.parentNode
    }
    return true
  }
}

class OctreeQuantizer {
  private readonly root = new OctreeNode(this, null, -1)
  private readonly nodesByDepth: OctreeNode[][] = Array.from({ length: OCTREE_MAX_DEPTH }, () => [])

  registerNodeAtDepth(node: OctreeNode, depth: number): void {
    this.nodesByDepth[depth].push(node)
  }

  addColor(color: ColorVec3, count: number): void {
    if (count <= 0) return
    this.root.addColor(color[0] & 0xff, color[1] & 0xff, color[2] & 0xff, 0, count)
  }

  reduceTo(targetCount: number): void {
    let remaining = this.root.leafNodeCount - targetCount
    if (remaining <= 0) return

    for (let depth = OCTREE_MAX_DEPTH - 2; depth >= 0 && remaining > 0; depth--) {
      const nodes = this.nodesByDepth[depth]
      nodes.sort((a, b) => (a.leafNodeCount - b.leafNodeCount) || (a.sampleCount - b.sampleCount))
      for (let i = 0; i < nodes.length && remaining > 0; i++) {
        const candidate = nodes[i]
        if (candidate.childCount === 0) continue
        const reduction = candidate.leafNodeCount - 1
        if (reduction <= 0 || reduction > remaining) continue
        remaining -= reduction
        candidate.mergeChildren()
      }
    }

    while (this.root.leafNodeCount > targetCount) {
      let best: OctreeNode | null = null
      let bestReduction = Number.POSITIVE_INFINITY
      let bestSamples = Number.POSITIVE_INFINITY
      for (let depth = OCTREE_MAX_DEPTH - 2; depth >= 0; depth--) {
        for (const candidate of this.nodesByDepth[depth]) {
          if (!candidate.isAttached() || candidate.childCount === 0) continue
          const reduction = candidate.leafNodeCount - 1
          if (reduction <= 0) continue
          if (reduction < bestReduction || (reduction === bestReduction && candidate.sampleCount < bestSamples)) {
            best = candidate
            bestReduction = reduction
            bestSamples = candidate.sampleCount
          }
        }
      }
      if (!best) break
      best.mergeChildren()
    }
  }

  getPalette(targetCount: number): ColorVec3[] {
    const entries: OctreeEntry[] = []
    this.root.collectPaletteColors(entries)
    entries.sort((a, b) => b.sampleCount - a.sampleCount)
    return fillPaletteCount(entries.slice(0, targetCount).map(e => e.color), targetCount)
  }
}

function runOctree(entries: readonly ColorCount[], clusterCount: number): ColorVec3[] {
  const quantizer = new OctreeQuantizer()
  for (const entry of entries) quantizer.addColor(entry.color, entry.count)
  quantizer.reduceTo(clusterCount)
  return quantizer.getPalette(clusterCount)
}

function calculateSpatialDiversity(palette: readonly ColorVec3[]): number {
  if (palette.length === 0) return 0
  const labs = palette.map(rgbToLab)
  let meanL = 0
  let meanA = 0
  let meanB = 0
  for (const [l, a, b] of labs) {
    meanL += l
    meanA += a
    meanB += b
  }
  meanL /= labs.length
  meanA /= labs.length
  meanB /= labs.length

  let sum = 0
  for (const [l, a, b] of labs) {
    const dl = l - meanL
    const da = a - meanA
    const db = b - meanB
    sum += dl * dl + da * da + db * db
  }
  return sum / labs.length
}

function countDistinct(palette: readonly ColorVec3[]): number {
  const unique = new Set<string>()
  for (const c of palette) {
    unique.add(`${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])}`)
  }
  return unique.size
}

function selectDominantPalette(entries: readonly ColorCount[], colorCount: number): Float32Array {
  const random = createRandom(seedFromHistogram(entries))
  const kmeansPalette = runKMeans(entries, colorCount, random)
  const octreePalette = runOctree(entries, colorCount)

  const kmeansDistinct = countDistinct(kmeansPalette)
  const octreeDistinct = countDistinct(octreePalette)

  let chosen: ColorVec3[]
  if (kmeansDistinct !== octreeDistinct) {
    chosen = kmeansDistinct > octreeDistinct ? kmeansPalette : octreePalette
  } else {
    chosen = calculateSpatialDiversity(kmeansPalette) >= calculateSpatialDiversity(octreePalette)
      ? kmeansPalette
      : octreePalette
  }

  const okLabBuffer = new Float32Array(colorCount * 3)
  for (let i = 0; i < colorCount; i++) {
    const [r, g, b] = chosen[i]
    const lab = srgbToOkLab([r / 255, g / 255, b / 255])
    okLabBuffer[i * 3] = lab[0]
    okLabBuffer[i * 3 + 1] = lab[1]
    okLabBuffer[i * 3 + 2] = lab[2]
  }
  return okLabBuffer
}

function getScratchContext(width: number, height: number): CanvasRenderingContext2D | null {
  if (!scratchCanvas) {
    scratchCanvas = document.createElement('canvas')
  }
  if (scratchCanvas.width !== width) scratchCanvas.width = width
  if (scratchCanvas.height !== height) scratchCanvas.height = height
  if (!scratchCtx) {
    scratchCtx = scratchCanvas.getContext('2d', { willReadFrequently: true })
  }
  if (scratchCtx) {
    scratchCtx.imageSmoothingEnabled = true
    scratchCtx.imageSmoothingQuality = 'low'
  }
  return scratchCtx
}

async function sampleImageData(image: HTMLImageElement, sampleSize: number): Promise<ImageData | null> {
  const srcW = image.naturalWidth
  const srcH = image.naturalHeight
  if (srcW <= 0 || srcH <= 0) return null

  const scale = Math.min(1, sampleSize / Math.max(srcW, srcH))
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
      const ctx = getScratchContext(width, height)
      if (!ctx) return null
      ctx.clearRect(0, 0, width, height)
      ctx.drawImage(bitmap, 0, 0, width, height)
      return ctx.getImageData(0, 0, width, height)
    } catch {
      // Fallback to synchronous drawImage when createImageBitmap resize fails.
    } finally {
      bitmap?.close()
    }
  }

  const ctx = getScratchContext(width, height)
  if (!ctx) return null
  ctx.clearRect(0, 0, width, height)
  ctx.drawImage(image, 0, 0, width, height)
  return ctx.getImageData(0, 0, width, height)
}

function buildQuantizedHistogram(imageData: ImageData): ColorCount[] {
  const data = imageData.data
  const counts = new Map<number, number>()
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3] < 16) continue
    // Quantize to 6-bit per channel before clustering so histogram stays compact (~100-350 bins).
    const r = data[i] & 0xfc
    const g = data[i + 1] & 0xfc
    const b = data[i + 2] & 0xfc
    const key = (r << 16) | (g << 8) | b
    counts.set(key, (counts.get(key) ?? 0) + 1)
  }

  const result: ColorCount[] = []
  for (const [key, count] of counts) {
    result.push({
      color: [(key >> 16) & 0xff, (key >> 8) & 0xff, key & 0xff],
      count,
    })
  }
  return result
}

function getCachedPalette(key: string): Float32Array | null {
  const hit = paletteCache.get(key)
  if (!hit) return null
  paletteCache.delete(key)
  paletteCache.set(key, hit)
  return hit
}

function setCachedPalette(key: string, palette: Float32Array): void {
  paletteCache.set(key, palette)
  while (paletteCache.size > PALETTE_CACHE_LIMIT) {
    const oldest = paletteCache.keys().next().value
    if (oldest === undefined) break
    paletteCache.delete(oldest)
  }
}

export async function extractDominantOkLabPalette(
  image: HTMLImageElement,
  colorCount = 4,
  cacheKeyOverride?: string,
): Promise<Float32Array> {
  const imageKey = image.currentSrc !== '' ? image.currentSrc : image.src
  const cacheKey = cacheKeyOverride !== undefined && cacheKeyOverride !== '' ? cacheKeyOverride : imageKey
  if (cacheKey) {
    const cached = getCachedPalette(cacheKey)
    if (cached) return new Float32Array(cached)
    const inflight = paletteInFlight.get(cacheKey)
    if (inflight) return new Float32Array(await inflight)
  }

  const task = (async() => {
    const imageData = await sampleImageData(image, DEFAULT_SAMPLE_SIZE)
    if (!imageData) {
      return selectDominantPalette([], colorCount)
    }
    const entries = buildQuantizedHistogram(imageData)
    const result = selectDominantPalette(entries, colorCount)
    if (cacheKey && entries.length > 0) setCachedPalette(cacheKey, result)
    return result
  })()

  if (cacheKey) {
    paletteInFlight.set(cacheKey, task)
    try {
      return new Float32Array(await task)
    } finally {
      paletteInFlight.delete(cacheKey)
    }
  }
  return await task
}

export function clearPaletteScratch(): void {
  scratchCtx = null
  if (scratchCanvas) {
    scratchCanvas.width = 0
    scratchCanvas.height = 0
    scratchCanvas = null
  }
}
