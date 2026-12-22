import { httpFetch } from '@renderer/utils/request'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import {
  findBestAutomaticLyricResult,
  getLyricQueryFromMusicInfo,
  indexAppleCatalogSongs,
  isAppleMusicConfigured,
  isSingleOrEpAlbum,
  normalizeAlbumForCompare,
  requestAppleMusicCatalog,
  searchLyricProvider,
  splitArtists,
  type LyricSearchResult,
} from './lyricProvider'

type PlayableMusicInfo = LX.Music.MusicInfo | LX.Download.ListItem

export interface AppleMusicArtwork {
  staticUrl: string | null
  motionUrl: string | null
}

interface AppleCatalogArtwork {
  url: string | null
  width: number | null
  height: number | null
}

interface AppleCatalogSong {
  pageUrl: string | null
  artwork: AppleCatalogArtwork | null
  albumId: string | null
}

interface AppleCatalogAlbum {
  id: string
  name: string
  artistName: string
  artwork: AppleCatalogArtwork | null
}

interface HttpResponse {
  statusCode?: number
  body?: unknown
}

const maxCacheEntries = 12
const foregroundKeepEntries = 6
const deepSleepKeepEntries = 2
const artworkCache = new Map<string, AppleMusicArtwork | null>()
const pendingArtworkRequests = new Map<string, Promise<AppleMusicArtwork | null>>()
const albumArtworkCache = new Map<string, AppleMusicArtwork | null>()
const pendingAlbumRequests = new Map<string, Promise<AppleMusicArtwork | null>>()

const trimArtworkCache = (limit: number) => {
  while (artworkCache.size > limit) {
    const oldestKey = artworkCache.keys().next().value
    if (oldestKey === undefined) break
    artworkCache.delete(oldestKey)
  }
  while (albumArtworkCache.size > limit) {
    const oldestKey = albumArtworkCache.keys().next().value
    if (oldestKey === undefined) break
    albumArtworkCache.delete(oldestKey)
  }
}

onForegroundMemoryTrim(() => {
  trimArtworkCache(foregroundKeepEntries)
})

onWindowDeepSleep(() => {
  trimArtworkCache(deepSleepKeepEntries)
})

const isRecord = (value: unknown): value is Record<string, unknown> => {
  return Boolean(value) && typeof value == 'object' && !Array.isArray(value)
}

const toNumber = (value: unknown) => {
  return typeof value == 'number' && Number.isFinite(value) && value > 0 ? value : null
}

const normalizeMatchText = (value?: string | null) => {
  return (value ?? '')
    .toLowerCase()
    .replace(/[\s\-_.,'"`~!@#$%^&*()+=[\]{}\\|;:<>/?]+/g, '')
}

const unwrapMusicInfo = (musicInfo: PlayableMusicInfo): LX.Music.MusicInfo => {
  return 'progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo
}

const getCacheKey = (musicInfo: LX.Music.MusicInfo) => {
  return `${musicInfo.source}:${musicInfo.id}`
}

const getCatalogArtwork = (attributes: Record<string, unknown>): AppleCatalogArtwork | null => {
  const artworkValue = attributes.artwork
  return isRecord(artworkValue) && typeof artworkValue.url == 'string'
    ? {
        url: artworkValue.url,
        width: toNumber(artworkValue.width),
        height: toNumber(artworkValue.height),
      }
    : null
}

const getAppleCatalogSong = (result: LyricSearchResult): AppleCatalogSong | null => {
  const handle = result.handle
  if (!isRecord(handle)) return null
  const attributes = handle.attributes
  if (!isRecord(attributes)) return null

  return {
    pageUrl: typeof attributes.url == 'string' ? attributes.url : null,
    artwork: getCatalogArtwork(attributes),
    albumId: getAppleAlbumId(handle),
  }
}

const getAppleCatalogAlbum = (value: unknown): AppleCatalogAlbum | null => {
  if (!isRecord(value) || typeof value.id != 'string' || !isRecord(value.attributes)) return null
  const attributes = value.attributes
  const name = typeof attributes.name == 'string' ? attributes.name : ''
  if (!name) return null
  return {
    id: value.id,
    name,
    artistName: typeof attributes.artistName == 'string' ? attributes.artistName : '',
    artwork: getCatalogArtwork(attributes),
  }
}

const getRecordDataItems = (value: unknown) => {
  if (!isRecord(value)) return []
  if (Array.isArray(value.data)) return value.data.filter(isRecord)
  return isRecord(value.data) ? [value.data] : []
}

const getRecordDataItem = (value: unknown) => {
  return getRecordDataItems(value)[0] ?? null
}

const getAppleAlbumId = (song: Record<string, unknown>) => {
  const relationships = song.relationships
  if (!isRecord(relationships)) return null
  const albums = relationships.albums
  if (!isRecord(albums) || !Array.isArray(albums.data)) return null
  const [album] = albums.data
  return isRecord(album) && typeof album.id == 'string' ? album.id : null
}

const toAppleMusicPageUrl = (value: string | null) => {
  if (!value) return null
  try {
    const url = new URL(value)
    return url.protocol == 'https:' && /(^|\.)music\.apple\.com$/i.test(url.hostname) ? url.href : null
  } catch {
    return null
  }
}

const toHighResolutionArtworkUrl = (artwork: AppleCatalogArtwork | null) => {
  if (!artwork?.url) return null
  const longestSide = Math.max(artwork.width ?? 0, artwork.height ?? 0)
  const size = Math.min(800, Math.max(600, longestSide || 800))
  return artwork.url
    .replace(/\{w\}/g, String(size))
    .replace(/\{h\}/g, String(size))
}

const normalizeEscapedUrl = (value: string) => {
  return value
    .replace(/\\u0026/gi, '&')
    .replace(/\\u002f/gi, '/')
    .replace(/\\\//g, '/')
    .replace(/&amp;/gi, '&')
    .replace(/\\u([\dA-Fa-f]{4})/g, (_match, code: string) => String.fromCharCode(Number.parseInt(code, 16)))
}

const isAppleAssetUrl = (value: string) => {
  try {
    const url = new URL(value)
    const hostname = url.hostname.toLowerCase()
    return url.protocol == 'https:' && (
      hostname.endsWith('.apple.com') ||
      hostname.endsWith('.mzstatic.com') ||
      hostname.endsWith('.appleusercontent.com')
    )
  } catch {
    return false
  }
}

const toAppleAssetUrl = (value: unknown): string | null => {
  if (typeof value == 'string') return isAppleAssetUrl(value) ? value : null
  if (!isRecord(value)) return null

  for (const key of ['video', 'url', 'src']) {
    const url = toAppleAssetUrl(value[key])
    if (url) return url
  }
  return null
}

const getEditorialMotionUrl = (attributes: unknown) => {
  if (!isRecord(attributes) || !isRecord(attributes.editorialVideo)) return null
  const editorialVideo = attributes.editorialVideo

  // Apple Music uses the square stream for normal album artwork. The detail
  // variants are retained as fallbacks for catalog responses without it.
  for (const key of [
    'motionSquareVideo1x1',
    'motionDetailSquare',
    'motionTallVideo3x4',
    'motionDetailTall',
  ]) {
    const url = toAppleAssetUrl(editorialVideo[key])
    if (url) return url
  }
  return null
}

const getAppleSongAlbumId = async(songId: string) => {
  const response = await requestAppleMusicCatalog(`/songs/${encodeURIComponent(songId)}`, {
    include: 'albums',
    extend: 'editorialVideo,extendedAssetUrls',
  })
  const song = getRecordDataItem(response)
  return song ? getAppleAlbumId(song) : null
}

const getAppleAlbumArtwork = async(albumId: string): Promise<AppleMusicArtwork | null> => {
  if (albumArtworkCache.has(albumId)) return albumArtworkCache.get(albumId) ?? null
  let req = pendingAlbumRequests.get(albumId)
  if (!req) {
    req = (async() => {
      const response = await requestAppleMusicCatalog(`/albums/${encodeURIComponent(albumId)}`, {
        include: 'tracks,artists,record-labels',
        'include[songs]': 'artists',
        extend: 'editorialVideo,extendedAssetUrls',
      })
      const album = getRecordDataItem(response)
      if (!album || !isRecord(album.attributes)) return null
      const albumRelationships = album.relationships
      if (isRecord(albumRelationships) && isRecord(albumRelationships.tracks)) {
        const tracks = albumRelationships.tracks.data
        if (Array.isArray(tracks) && tracks.length) indexAppleCatalogSongs(tracks)
      }
      const result: AppleMusicArtwork = {
        staticUrl: toHighResolutionArtworkUrl(getCatalogArtwork(album.attributes)),
        motionUrl: getEditorialMotionUrl(album.attributes),
      }
      albumArtworkCache.set(albumId, result)
      while (albumArtworkCache.size > maxCacheEntries) {
        const oldestKey = albumArtworkCache.keys().next().value
        if (oldestKey === undefined) break
        albumArtworkCache.delete(oldestKey)
      }
      return result
    })().finally(() => {
      pendingAlbumRequests.delete(albumId)
    })
    pendingAlbumRequests.set(albumId, req)
  }
  return req
}

const getAppleAlbumSearchResults = (response: unknown) => {
  if (!isRecord(response) || !isRecord(response.results) || !isRecord(response.results.albums)) return []
  return getRecordDataItems(response.results.albums)
    .map(getAppleCatalogAlbum)
    .filter((album): album is AppleCatalogAlbum => album != null)
}

const getAlbumMatchScore = (query: ReturnType<typeof getLyricQueryFromMusicInfo>, album: AppleCatalogAlbum) => {
  const queryAlbum = normalizeAlbumForCompare(query.album)
  const resultAlbum = normalizeAlbumForCompare(album.name)
  if (!queryAlbum || !resultAlbum) return -1

  let score = -1
  if (queryAlbum == resultAlbum) score = 120
  else if (queryAlbum.includes(resultAlbum) || resultAlbum.includes(queryAlbum)) score = 76
  if (score < 0) return score

  if (isSingleOrEpAlbum(album.name) && !isSingleOrEpAlbum(query.album)) score -= 25

  const queryArtist = normalizeMatchText(query.appleSinger ?? query.singer)
  const resultArtist = normalizeMatchText(album.artistName)
  if (queryArtist && resultArtist) {
    if (queryArtist == resultArtist) {
      score += 32
    } else if (queryArtist.includes(resultArtist) || resultArtist.includes(queryArtist)) {
      score += 20
    } else {
      const queryArtists = splitArtists(query.appleSinger ?? query.singer)
      const resultArtists = splitArtists(album.artistName)
      const hasArtistMatch = queryArtists.some(q =>
        resultArtists.some(r => r == q || r.includes(q) || q.includes(r)),
      )
      if (!hasArtistMatch) return -1
      score += 20
    }
  }
  return score
}

const findBestAppleAlbum = (query: ReturnType<typeof getLyricQueryFromMusicInfo>, albums: AppleCatalogAlbum[]) => {
  let best: AppleCatalogAlbum | null = null
  let bestScore = -1
  for (const album of albums) {
    const score = getAlbumMatchScore(query, album)
    if (score > bestScore) {
      best = album
      bestScore = score
    }
  }
  return bestScore >= 76 ? best : null
}

const resolveAlbumArtwork = async(musicInfo: LX.Music.MusicInfo): Promise<AppleMusicArtwork | null> => {
  const query = getLyricQueryFromMusicInfo(musicInfo)
  if (!query.album.trim()) return null

  const terms = [
    [query.album, query.appleSinger ?? query.singer].filter(Boolean).join(' '),
    query.album,
  ].filter((term, index, values) => Boolean(term) && values.indexOf(term) == index)

  let matchedAlbum: AppleCatalogAlbum | null = null
  for (const term of terms) {
    const response = await requestAppleMusicCatalog('/search', {
      term,
      types: 'albums',
      limit: 25,
      extend: 'editorialVideo,extendedAssetUrls',
    })
    matchedAlbum = findBestAppleAlbum(query, getAppleAlbumSearchResults(response))
    if (matchedAlbum) break
  }
  if (!matchedAlbum) return null

  const details = await getAppleAlbumArtwork(matchedAlbum.id)
  if (details?.staticUrl != null || details?.motionUrl != null) return details
  return {
    staticUrl: toHighResolutionArtworkUrl(matchedAlbum.artwork),
    motionUrl: null,
  }
}

const urlStopChars = /["'<> \t\r\n]/

const findMotionArtworkUrl = (page: string) => {
  if (!page) return null
  const lowerPage = page.toLowerCase()
  if (!lowerPage.includes('.m3u8')) return null

  const candidates = new Map<string, number>()
  let searchFrom = 0
  while (searchFrom < lowerPage.length) {
    const extIdx = lowerPage.indexOf('.m3u8', searchFrom)
    if (extIdx === -1) break
    searchFrom = extIdx + 5

    let start = extIdx
    const minStart = Math.max(0, extIdx - 1024)
    while (start > minStart && !urlStopChars.test(page[start - 1])) {
      start--
    }
    const rawPrefix = lowerPage.slice(start, extIdx)
    let schemeOffset = rawPrefix.indexOf('https://')
    if (schemeOffset < 0) schemeOffset = rawPrefix.indexOf('http://')
    if (schemeOffset < 0) continue

    const urlStart = start + schemeOffset
    let urlEnd = searchFrom
    const maxEnd = Math.min(page.length, extIdx + 512)
    while (urlEnd < maxEnd && !urlStopChars.test(page[urlEnd])) {
      urlEnd++
    }

    const url = normalizeEscapedUrl(page.slice(urlStart, urlEnd))
    if (!isAppleAssetUrl(url)) continue

    const context = lowerPage.slice(Math.max(0, urlStart - 260), Math.min(lowerPage.length, urlEnd + 260))
    let score = 0
    if (/\b(square|1x1|1:1)\b/.test(context)) score += 12
    if (/\b(tall|portrait|3x4|3:4)\b/.test(context)) score -= 8
    if (/\b(animated|animation|motion|artwork|cover)\b/.test(context)) score += 3
    candidates.set(url, Math.max(candidates.get(url) ?? Number.NEGATIVE_INFINITY, score))
  }

  let selected: string | null = null
  let selectedScore = Number.NEGATIVE_INFINITY
  for (const [url, score] of candidates) {
    if (score > selectedScore) {
      selected = url
      selectedScore = score
    }
  }
  return selected
}

const fetchAppleMusicPage = async(url: string) => {
  const response = await (httpFetch(url, {
    headers: {
      Accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8',
      Referer: 'https://music.apple.com/',
      'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36',
    },
    follow_max: 5,
    timeout: 15_000,
  }) as unknown as { promise: Promise<HttpResponse> }).promise

  if (!response || (response.statusCode != null && (response.statusCode < 200 || response.statusCode >= 300))) {
    throw new Error('Apple Music artwork page request failed')
  }
  return typeof response.body == 'string' ? response.body : ''
}

const cacheArtwork = (key: string, artwork: AppleMusicArtwork | null) => {
  artworkCache.delete(key)
  artworkCache.set(key, artwork)
  if (artworkCache.size <= maxCacheEntries) return
  const oldestKey = artworkCache.keys().next().value
  if (oldestKey) artworkCache.delete(oldestKey)
}

const resolveSongArtwork = async(musicInfo: LX.Music.MusicInfo): Promise<AppleMusicArtwork | null> => {
  const query = getLyricQueryFromMusicInfo(musicInfo)
  const results = await searchLyricProvider('apple', query)
  const result = findBestAutomaticLyricResult(query, results)
  if (!result) return null

  const song = getAppleCatalogSong(result)
  if (!song) return null

  const staticUrl = toHighResolutionArtworkUrl(song.artwork)
  const pageUrl = toAppleMusicPageUrl(song.pageUrl)

  let motionUrl: string | null = null
  let albumArtwork: AppleMusicArtwork | null = null
  try {
    const albumId = song.albumId ?? await getAppleSongAlbumId(result.id)
    if (albumId) albumArtwork = await getAppleAlbumArtwork(albumId)
    motionUrl = albumArtwork?.motionUrl ?? null
  } catch (error) {
    console.warn('[AppleArtwork] Catalog motion artwork request failed', error)
  }

  if (!motionUrl && pageUrl) {
    try {
      motionUrl = findMotionArtworkUrl(await fetchAppleMusicPage(pageUrl))
    } catch (error) {
      console.warn('[AppleArtwork] Page motion artwork request failed', error)
    }
  }

  if (!staticUrl && !motionUrl) return null
  return {
    staticUrl: albumArtwork?.staticUrl ?? staticUrl,
    motionUrl,
  }
}

const resolveArtwork = async(musicInfo: LX.Music.MusicInfo): Promise<AppleMusicArtwork | null> => {
  // A song search can legitimately select a single, a deluxe edition, or a
  // compilation. Resolve the displayed album first so motion artwork stays
  // tied to the cover the user is looking at.
  let albumArtwork: AppleMusicArtwork | null = null
  try {
    albumArtwork = await resolveAlbumArtwork(musicInfo)
  } catch (error) {
    console.warn('[AppleArtwork] Album artwork lookup failed', error)
  }
  if (albumArtwork?.motionUrl) return albumArtwork

  let songArtwork: AppleMusicArtwork | null = null
  try {
    songArtwork = await resolveSongArtwork(musicInfo)
  } catch (error) {
    console.warn('[AppleArtwork] Song artwork lookup failed', error)
  }

  if (!albumArtwork && !songArtwork) return null
  return {
    staticUrl: albumArtwork?.staticUrl ?? songArtwork?.staticUrl ?? null,
    motionUrl: albumArtwork?.motionUrl ?? songArtwork?.motionUrl ?? null,
  }
}

export const resolveAppleMusicArtwork = async(musicInfo: PlayableMusicInfo): Promise<AppleMusicArtwork | null> => {
  if (!isAppleMusicConfigured()) return null

  const currentMusicInfo = unwrapMusicInfo(musicInfo)
  const key = getCacheKey(currentMusicInfo)
  if (artworkCache.has(key)) {
    const cached = artworkCache.get(key) ?? null
    artworkCache.delete(key)
    artworkCache.set(key, cached)
    return cached
  }

  let request = pendingArtworkRequests.get(key)
  if (!request) {
    request = resolveArtwork(currentMusicInfo)
      .then(artwork => {
        cacheArtwork(key, artwork)
        return artwork
      })
      .catch(error => {
        console.warn('[AppleArtwork] Catalog lookup failed', error)
        return null
      })
      .finally(() => {
        pendingArtworkRequests.delete(key)
      })
    pendingArtworkRequests.set(key, request)
  }
  return request
}
