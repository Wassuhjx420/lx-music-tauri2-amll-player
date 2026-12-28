import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { toNewMusicInfo } from '@renderer/utils'
import { LruCache } from '@renderer/utils/lruCache'
import musicSdk from '@renderer/utils/musicSdk'
import { normalizeAlbumForCompare, sanitizeSearchQuery, splitArtists } from '@renderer/core/music/lyricProvider'

export const METADATA_PRIMARY_SOURCES: readonly LX.OnlineSource[] = ['wy', 'tx']
export const METADATA_SOURCE_PRIORITY: readonly LX.OnlineSource[] = ['wy', 'tx', 'kg', 'kw', 'mg']

const ONLINE_SOURCE_SET = new Set<string>(METADATA_SOURCE_PRIORITY)

export const isOnlineSource = (source?: string | null): source is LX.OnlineSource => {
  return Boolean(source && ONLINE_SOURCE_SET.has(source))
}

/**
 * 构建全局统一的元数据源优先级序列：`wy → tx → 原生源（若为次级在线源）`。
 */
export const getMetadataSourceOrder = (fallbackSource?: LX.Source | string | null): LX.OnlineSource[] => {
  const order: LX.OnlineSource[] = [...METADATA_PRIMARY_SOURCES]
  if (isOnlineSource(fallbackSource) && !order.includes(fallbackSource)) {
    order.push(fallbackSource)
  }
  return order
}

export const getCommentSourceOrder = (nativeSource?: LX.Source | string | null): LX.OnlineSource[] => {
  const order: LX.OnlineSource[] = []
  for (const src of getMetadataSourceOrder(nativeSource)) {
    if (musicSdk[src]?.comment) order.push(src)
  }
  return order
}

const normalizeText = (value?: string | null): string => {
  return (value ?? '')
    .normalize('NFKD')
    .toLowerCase()
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^\p{L}\p{N}]+/gu, '')
}

const trailingBracketRx = /\s*(?:\([^()]*\)|\[[^[\]]*\]|（[^（）]*）|【[^【】]*】)\s*$/u

const stripTrailingBrackets = (value?: string | null): string => {
  let text = (value ?? '').trim()
  let prev = ''
  while (text && text !== prev) {
    prev = text
    text = text.replace(trailingBracketRx, '').trim()
  }
  return text
}

const getTitleVariants = (value?: string | null): string[] => {
  const full = normalizeText(value)
  const stripped = normalizeText(stripTrailingBrackets(value))
  const result: string[] = []
  if (full) result.push(full)
  if (stripped && stripped !== full) result.push(stripped)
  return result
}

const parseDurationSeconds = (value?: string | number | null): number | null => {
  if (typeof value === 'number') return Number.isFinite(value) && value > 0 ? value : null
  if (!value) return null
  const parts = String(value).split(':').map(part => Number(part))
  if (!parts.length || parts.some(part => !Number.isFinite(part))) return null
  let seconds = 0
  for (const part of parts) seconds = seconds * 60 + part
  return seconds > 0 ? seconds : null
}

const getArtistOverlapScore = (querySinger?: string | null, candidateSinger?: string | null): number => {
  const qNorm = normalizeText(querySinger)
  const cNorm = normalizeText(candidateSinger)
  if (!qNorm || !cNorm) return 0
  if (qNorm === cNorm) return 24

  const qList = splitArtists(querySinger)
  const cList = splitArtists(candidateSinger)
  if (qList.length && cList.length) {
    let hits = 0
    for (const q of qList) {
      if (cList.some(c => c === q || c.includes(q) || q.includes(c))) hits++
    }
    if (hits > 0) {
      return hits === qList.length || hits === cList.length ? 24 : 18
    }
  }

  if (qNorm.includes(cNorm) || cNorm.includes(qNorm)) return 15
  return -25
}

const trackRejectQualifierRules: RegExp[] = [
  /\binstrumental\b/i,
  /\bkaraoke\b/i,
  /伴奏/,
  /纯音乐/,
  /\boff\s*vocal\b/i,
  /\bacapella\b/i,
  /\ba\s+cappella\b/i,
  /\bcover\b/i,
  /翻唱/,
  /\b8d\b/i,
  /\bringtone\b/i,
]

const trackPenaltyQualifierRules: RegExp[] = [
  /\blive\b/i,
  /现场/,
  /\bremix(?:ed|es)?\b/i,
  /\bsped\s*up\b/i,
  /\bspeed\s*up\b/i,
  /\bslowed\b/i,
  /\bdj\b/i,
  /\bacoustic\b/i,
]

const scoreTrackCandidate = (
  target: LX.Music.MusicInfo,
  candidate: LX.Music.MusicInfoOnline,
): number => {
  const targetTitles = getTitleVariants(target.name)
  const candTitles = getTitleVariants(candidate.name)
  const tFull = targetTitles[0]
  const cFull = candTitles[0]
  if (!tFull || !cFull) return -1

  let titleScore = -1
  if (tFull === cFull) titleScore = 72
  else if (targetTitles.some(t => candTitles.includes(t))) titleScore = 68
  else if (tFull.length >= 3 && cFull.length >= 3 && (tFull.startsWith(cFull) || cFull.startsWith(tFull))) titleScore = 60
  if (titleScore < 0) return -1

  const artistScore = getArtistOverlapScore(target.singer, candidate.singer)
  if (target.singer?.trim() && candidate.singer?.trim() && artistScore <= 0) return -1

  const tDur = parseDurationSeconds(target.interval)
  const cDur = parseDurationSeconds(candidate.interval)
  if (tDur != null && cDur != null && Math.abs(tDur - cDur) > 45) return -1

  let score = titleScore + artistScore

  const targetQualText = `${target.name ?? ''} ${target.meta?.albumName ?? ''}`.toLowerCase()
  const candQualText = `${candidate.name ?? ''} ${candidate.meta?.albumName ?? ''}`.toLowerCase()
  for (const rx of trackRejectQualifierRules) {
    if (rx.test(candQualText) && !rx.test(targetQualText)) return -1
  }
  for (const rx of trackPenaltyQualifierRules) {
    if (rx.test(candQualText) && !rx.test(targetQualText)) score -= 28
  }

  const tAlbum = normalizeAlbumForCompare(target.meta?.albumName)
  const cAlbum = normalizeAlbumForCompare(candidate.meta?.albumName)
  if (tAlbum && cAlbum) {
    if (tAlbum === cAlbum) score += 18
    else if (tAlbum.length >= 3 && cAlbum.length >= 3 && (tAlbum.includes(cAlbum) || cAlbum.includes(tAlbum))) score += 10
  }

  if (tDur != null && cDur != null) {
    score += 10 - Math.min(10, Math.abs(tDur - cDur))
  }

  return score
}

interface RawArtistSearchItem {
  id?: string | number
  name?: string
  img?: string
  songCount?: number | string
  albumCount?: number | string
  total?: number | string
}

const toNonNegNumber = (val?: number | string | null): number => {
  const n = Number(val)
  return Number.isFinite(n) && n > 0 ? n : 0
}

const scoreArtistCandidate = (targetName: string, item: RawArtistSearchItem): number => {
  const targetNorm = normalizeText(targetName)
  const targetStripped = normalizeText(stripTrailingBrackets(targetName))
  const itemName = (item.name ?? '').trim()
  const itemNorm = normalizeText(itemName)
  const itemStripped = normalizeText(stripTrailingBrackets(itemName))
  if (!targetNorm || !itemNorm) return -1

  const popularity = toNonNegNumber(item.songCount ?? item.total) + toNonNegNumber(item.albumCount) * 5
  const popBonus = Math.min(15, Math.log10(1 + popularity) * 4)

  if (itemNorm === targetNorm) return 100 + popBonus
  if (targetStripped && itemStripped && itemStripped === targetStripped) return 85 + popBonus
  if (itemNorm === targetStripped || itemStripped === targetNorm) return 80 + popBonus

  // Allow alias bracket match such as "Jay Chou (周杰伦)" containing exact token inside parens
  const parenMatches = itemName.match(/[([（【]([^()[\]（）【】]+)[)\]）】]/g)
  if (parenMatches) {
    for (const part of parenMatches) {
      const inner = normalizeText(part.slice(1, -1))
      if (inner && (inner === targetNorm || inner === targetStripped)) return 82 + popBonus
    }
  }

  // Strictly block prefix-added impostors like "情敌周杰伦"; allow tight suffix only when length ratio is high.
  if (
    targetNorm.length >= 3 &&
    itemNorm.startsWith(targetNorm) &&
    targetNorm.length / itemNorm.length >= 0.72
  ) {
    return 62 + popBonus * 0.5
  }

  return -1
}

interface RawAlbumSearchItem {
  id?: string | number
  name?: string
  author?: string
  img?: string
  total?: number | string
}

const scoreAlbumCandidate = (
  targetAlbumName: string,
  targetSinger: string,
  item: RawAlbumSearchItem,
): number => {
  const targetFull = normalizeText(targetAlbumName)
  const targetBase = normalizeAlbumForCompare(targetAlbumName)
  const candFull = normalizeText(item.name)
  const candBase = normalizeAlbumForCompare(item.name)
  if (!targetFull || !candFull) return -1

  let titleScore = -1
  if (targetFull === candFull) titleScore = 72
  else if (targetBase && candBase && targetBase === candBase) titleScore = 66
  else if (
    targetBase.length >= 3 &&
    candBase.length >= 3 &&
    (targetBase.startsWith(candBase) || candBase.startsWith(targetBase))
  ) {
    titleScore = 54
  }
  if (titleScore < 0) return -1

  const artistScore = getArtistOverlapScore(targetSinger, item.author)
  if (targetSinger.trim() && item.author?.trim() && artistScore <= 0) return -1

  let score = titleScore + artistScore
  if (toNonNegNumber(item.total) > 0) score += 4
  return score
}

// --- Caches ---
const trackResolveCache = new LruCache<string, LX.Music.MusicInfoOnline[]>(80)
const artistResolveCache = new LruCache<string, ResolvedArtistTarget | null>(60)
const albumResolveCache = new LruCache<string, ResolvedAlbumTarget | null>(60)

onForegroundMemoryTrim(() => {
  trackResolveCache.trim(24)
  artistResolveCache.trim(20)
  albumResolveCache.trim(20)
})

onWindowDeepSleep(() => {
  trackResolveCache.clear()
  artistResolveCache.clear()
  albumResolveCache.clear()
})

export interface ResolvedArtistTarget {
  source: LX.OnlineSource
  id: string
  name: string
  avatar?: string
}

export interface ResolvedAlbumTarget {
  source: LX.OnlineSource
  id: string
  name?: string
  img?: string
}

/**
 * 把任意曲目映射到指定在线源，按匹配度降序返回最多 limit 条有效候选（供评论区多版本回退）。
 * 网络/接口异常时不写入空缓存，刷新时可通过 skipCache 跳过缓存重新检索。
 */
export const resolveTrackCandidatesForSource = async(
  musicInfo: LX.Music.MusicInfo,
  targetSource: LX.OnlineSource,
  options?: { skipCache?: boolean, limit?: number },
): Promise<LX.Music.MusicInfoOnline[]> => {
  if (!musicInfo?.name) return []
  const maxCandidates = Math.max(1, options?.limit ?? 3)
  const skipCache = options?.skipCache ?? false

  const cacheKey = `${targetSource}::${musicInfo.id || `${musicInfo.source}_${normalizeText(musicInfo.name)}_${normalizeText(musicInfo.singer)}`}`
  if (!skipCache && trackResolveCache.has(cacheKey)) {
    return (trackResolveCache.get(cacheKey) ?? []).slice(0, maxCandidates)
  }

  const results: Array<{ track: LX.Music.MusicInfoOnline, score: number }> = []
  const seenIds = new Set<string>()
  const addCandidate = (track: LX.Music.MusicInfoOnline, score: number) => {
    if (!track?.id || seenIds.has(track.id)) return
    seenIds.add(track.id)
    results.push({ track, score })
  }

  if (musicInfo.source === targetSource) {
    addCandidate(musicInfo, 200)
    if (maxCandidates === 1) return [musicInfo]
  }

  const searchApi = musicSdk[targetSource]?.musicSearch
  if (!searchApi?.search) return results.map(item => item.track)

  const primarySinger = splitArtists(musicInfo.singer)[0] ?? ''
  const cleanName = sanitizeSearchQuery(musicInfo.name)
  const cleanAlbum = sanitizeSearchQuery(musicInfo.meta?.albumName ?? '')
  const queries = [
    [cleanName, primarySinger].filter(Boolean).join(' ').trim(),
    cleanAlbum && cleanAlbum.toLowerCase() !== cleanName.toLowerCase()
      ? [cleanName, cleanAlbum].filter(Boolean).join(' ').trim()
      : '',
    cleanName,
  ].filter((q, idx, arr) => Boolean(q) && arr.indexOf(q) === idx)

  let hadAnySuccess = false

  for (const query of queries) {
    try {
      const res = await searchApi.search(query, 1, 20)
      hadAnySuccess = true
      const rawList = Array.isArray(res?.list) ? res.list : []
      for (const raw of rawList) {
        const cand = toNewMusicInfo(raw) as LX.Music.MusicInfoOnline
        const score = scoreTrackCandidate(musicInfo, cand)
        if (score >= 60) addCandidate(cand, score)
      }
      if (results.length >= maxCandidates && results.some(r => r.score >= 85)) break
    } catch {}
  }

  results.sort((a, b) => b.score - a.score)
  const matchedList = results.map(item => item.track)

  // 仅当至少有一次搜索成功或找到候选时才写入缓存，避免瞬时网络失败把空结果永久锁死。
  if (hadAnySuccess || matchedList.length) {
    trackResolveCache.set(cacheKey, matchedList.slice(0, 5))
  }
  return matchedList.slice(0, maxCandidates)
}

/**
 * 把任意曲目（含本地曲目、次级源曲目）映射到指定在线源，返回最高分单条结果。
 */
export const resolveTrackForSource = async(
  musicInfo: LX.Music.MusicInfo,
  targetSource: LX.OnlineSource,
  options?: { skipCache?: boolean },
): Promise<LX.Music.MusicInfoOnline | null> => {
  const candidates = await resolveTrackCandidatesForSource(musicInfo, targetSource, {
    skipCache: options?.skipCache,
    limit: 1,
  })
  return candidates[0] ?? null
}

interface SourceSearchOutcome<T> {
  target: T | null
  succeeded: boolean
}

const searchBestArtistInSourceDetailed = async(
  source: LX.OnlineSource,
  name: string,
): Promise<SourceSearchOutcome<ResolvedArtistTarget>> => {
  const trimmed = name.trim()
  if (!trimmed) return { target: null, succeeded: false }
  const singerSdk = musicSdk[source]?.singer
  if (!singerSdk?.search) return { target: null, succeeded: false }

  try {
    const res = await singerSdk.search(trimmed, 1, 20)
    const list = (Array.isArray(res?.list) ? res.list : []) as RawArtistSearchItem[]
    let bestItem: RawArtistSearchItem | null = null
    let bestScore = -1
    for (const item of list) {
      if (!item?.id || String(item.id) === '0') continue
      const score = scoreArtistCandidate(trimmed, item)
      if (score > bestScore) {
        bestScore = score
        bestItem = item
      }
    }
    if (!bestItem || bestScore < 60) return { target: null, succeeded: true }
    return {
      target: {
        source,
        id: String(bestItem.id),
        name: (bestItem.name ?? trimmed).trim() || trimmed,
        avatar: typeof bestItem.img === 'string' && bestItem.img.trim() ? bestItem.img.trim() : undefined,
      },
      succeeded: true,
    }
  } catch {
    return { target: null, succeeded: false }
  }
}

/**
 * 在单一在线源中精确解析歌手 ID。
 */
export const searchBestArtistInSource = async(
  source: LX.OnlineSource,
  name: string,
): Promise<ResolvedArtistTarget | null> => {
  return (await searchBestArtistInSourceDetailed(source, name)).target
}

/**
 * 全局统一歌手源解析（`wy → tx → 原生源`）。
 * 无论入口来自哪个音乐源或本地文件，同一歌手始终稳定解析到统一的最高优先源。
 */
export const resolveArtistAcrossSources = async(
  name: string,
  options?: {
    hintSource?: LX.Source | string | null
    hintId?: string | null
    skipCache?: boolean
  },
): Promise<ResolvedArtistTarget | null> => {
  const trimmed = name.trim()
  const hintSource = options?.hintSource ?? null
  const hintId = (options?.hintId ?? '').trim()

  // 仅携带 id 且无名字时，无法跨源按名搜索，直接沿用原源 id
  if (!trimmed) {
    if (isOnlineSource(hintSource) && hintId) {
      return { source: hintSource, id: hintId, name: '' }
    }
    return null
  }

  // 入口已是主线最高源 wy 且携带精确 id，零额外搜索直出
  if (hintSource === 'wy' && hintId) {
    return { source: 'wy', id: hintId, name: trimmed }
  }

  const cacheKey = `artist::${normalizeText(trimmed)}::${hintSource ?? ''}::${hintId}`
  if (!options?.skipCache && artistResolveCache.has(cacheKey)) {
    return artistResolveCache.get(cacheKey) ?? null
  }

  const order = getMetadataSourceOrder(hintSource)
  let hadAnySuccess = false
  for (const source of order) {
    // 若已走到 hintSource 且已有明确 id，无需重复搜索
    if (source === hintSource && hintId) {
      const target: ResolvedArtistTarget = { source, id: hintId, name: trimmed }
      artistResolveCache.set(cacheKey, target)
      return target
    }
    const { target: found, succeeded } = await searchBestArtistInSourceDetailed(source, trimmed)
    if (succeeded) hadAnySuccess = true
    if (found) {
      artistResolveCache.set(cacheKey, found)
      return found
    }
  }

  if (hadAnySuccess) artistResolveCache.set(cacheKey, null)
  return null
}

const searchBestAlbumInSourceDetailed = async(
  source: LX.OnlineSource,
  albumName: string,
  singer = '',
): Promise<SourceSearchOutcome<ResolvedAlbumTarget>> => {
  const trimmedAlbum = albumName.trim()
  if (!trimmedAlbum) return { target: null, succeeded: false }
  const albumSdk = musicSdk[source]?.album
  if (!albumSdk?.search) return { target: null, succeeded: false }

  const primarySinger = splitArtists(singer)[0] ?? ''
  const cleanAlbum = sanitizeSearchQuery(trimmedAlbum)
  const queries = [
    [cleanAlbum, primarySinger].filter(Boolean).join(' ').trim(),
    cleanAlbum,
  ].filter((q, idx, arr) => Boolean(q) && arr.indexOf(q) === idx)

  let bestItem: RawAlbumSearchItem | null = null
  let bestScore = -1
  let succeeded = false

  for (const query of queries) {
    try {
      const res = await albumSdk.search(query, 1, 20)
      succeeded = true
      const list = (Array.isArray(res?.list) ? res.list : []) as RawAlbumSearchItem[]
      for (const item of list) {
        if (!item?.id || String(item.id) === '0') continue
        const score = scoreAlbumCandidate(trimmedAlbum, singer, item)
        if (score > bestScore) {
          bestScore = score
          bestItem = item
        }
      }
      if (bestScore >= 90) break
    } catch {}
  }

  if (!bestItem || bestScore < 65) return { target: null, succeeded }
  return {
    target: {
      source,
      id: String(bestItem.id),
      name: bestItem.name,
      img: typeof bestItem.img === 'string' && bestItem.img.trim() ? bestItem.img.trim() : undefined,
    },
    succeeded,
  }
}

/**
 * 在单一在线源中精确解析专辑 ID。
 */
export const searchBestAlbumInSource = async(
  source: LX.OnlineSource,
  albumName: string,
  singer = '',
): Promise<ResolvedAlbumTarget | null> => {
  return (await searchBestAlbumInSourceDetailed(source, albumName, singer)).target
}

/**
 * 全局统一专辑源解析（`wy → tx → 原生源`）。
 * 支持本地歌曲和无 albumId 歌曲直接凭 `albumName + singer` 路由到高质量专辑页。
 */
export const resolveAlbumAcrossSources = async(params: {
  albumName?: string | null
  singer?: string | null
  hintSource?: LX.Source | string | null
  hintId?: string | null
  skipCache?: boolean
  excludeSources?: LX.OnlineSource[]
}): Promise<ResolvedAlbumTarget | null> => {
  const albumName = (params.albumName ?? '').trim()
  const singer = (params.singer ?? '').trim()
  const hintSource = params.hintSource ?? null
  const hintId = (params.hintId ?? '').trim()
  const exclude = new Set<LX.OnlineSource>(params.excludeSources ?? [])

  // 入口已是主线最高源 wy 且携带精确 id（且未被排除），零额外搜索直出
  if (hintSource === 'wy' && hintId && !exclude.has('wy')) {
    return { source: 'wy', id: hintId, name: albumName || undefined }
  }

  // 无专辑名时只能直接沿用已知线上源 id
  if (!albumName) {
    if (isOnlineSource(hintSource) && hintId && !exclude.has(hintSource)) {
      return { source: hintSource, id: hintId }
    }
    return null
  }

  const excludeKey = exclude.size ? [...exclude].sort().join(',') : ''
  const cacheKey = `album::${normalizeAlbumForCompare(albumName)}::${normalizeText(singer)}::${hintSource ?? ''}::${hintId}::${excludeKey}`
  if (!params.skipCache && albumResolveCache.has(cacheKey)) {
    return albumResolveCache.get(cacheKey) ?? null
  }

  const order = getMetadataSourceOrder(hintSource).filter(src => !exclude.has(src))
  let hadAnySuccess = false
  for (const source of order) {
    if (source === hintSource && hintId) {
      const target: ResolvedAlbumTarget = { source, id: hintId, name: albumName }
      albumResolveCache.set(cacheKey, target)
      return target
    }
    const { target: found, succeeded } = await searchBestAlbumInSourceDetailed(source, albumName, singer)
    if (succeeded) hadAnySuccess = true
    if (found) {
      albumResolveCache.set(cacheKey, found)
      return found
    }
  }

  if (hadAnySuccess) albumResolveCache.set(cacheKey, null)
  return null
}
