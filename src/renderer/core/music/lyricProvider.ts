import { appSetting } from '@renderer/store/setting'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { toNewMusicInfo, toOldMusicInfo } from '@renderer/utils'
import musicSdk from '@renderer/utils/musicSdk'
import { httpFetch } from '@renderer/utils/request'
import { getLyricArtistMapping } from '@renderer/utils/lyricSettings'
import { isBoilerplatePureMusic } from './lyricMetadata'

const APPLE_API_BASE = 'https://amp-api.music.apple.com/v1/catalog'
const AMLL_API_BASE = 'https://api.amll.dev'
const timedLrcRx = /\[\d{1,3}:\d{1,2}(?:[.,]\d{1,3})?]/
const wordTimingRx = /<-?\d+,-?\d+(?:,-?\d+)?>/g
const wordTimingTestRx = /<-?\d+,-?\d+(?:,-?\d+)?>/
export const ttmlWordTimingRx = /<span\b[^>]*\b(?:begin|end|dur)\s*=/iu
export const ttmlLineTimingRx = /<(?:p|span|div)\b[^>]*\bbegin\s*=/iu

export const lyricProviderPriority: LX.Music.LyricProviderId[] = [
  'local',
  'amll',
  'apple',
  'tx',
  'wy',
  'kg',
  'kw',
  'mg',
  'legacy',
]

export const searchableProviderIds = ['amll', 'apple', 'tx', 'wy', 'kg', 'kw', 'mg'] as const
export type SearchableProviderId = typeof searchableProviderIds[number]
type MusicProviderId = Exclude<SearchableProviderId, 'apple' | 'amll'>

export interface LyricSearchQuery {
  name: string
  singer: string
  appleSinger?: string
  album: string
  duration: number | null
  musicInfo?: LX.Music.MusicInfo
}

export interface LyricSearchResult {
  provider: SearchableProviderId
  id: string
  name: string
  singer: string
  album: string
  duration: number | null
  /** Provider-native result retained for later lyric requests. */
  handle: unknown
  musicInfo?: LX.Music.MusicInfoOnline
}

export interface LyricProviderFetchOptions {
  automatic?: boolean
  timeoutMs?: number
  bypassAmllBreaker?: boolean
}

export interface LyricProvider {
  id: SearchableProviderId
  label: string
  search: (query: LyricSearchQuery, options?: LyricProviderFetchOptions) => Promise<LyricSearchResult[]>
  getLyric: (result: LyricSearchResult, options?: LyricProviderFetchOptions) => Promise<LX.Music.LyricInfo>
}

export interface LyricSearchGroup {
  provider: SearchableProviderId
  label: string
  results: LyricSearchResult[]
  error: string | null
}

const providerLabels: Record<SearchableProviderId, string> = {
  amll: 'AMLL TTML DB',
  apple: 'Apple Music',
  tx: 'QQ Music',
  wy: 'NetEase Cloud Music',
  kg: 'Kugou Music',
  kw: 'Kuwo Music',
  mg: 'Migu Music',
}

const normalizeText = (value?: string | null) => {
  return (value ?? '')
    .normalize('NFKD')
    .toLowerCase()
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^\p{L}\p{N}]+/gu, '')
}

const albumVersionTagRx = /(?:\(|\[|（|【)\s*(?:deluxe(?:\s+edition|\s+version)?|explicit|clean|expanded(?:\s+edition)?|complete(?:\s+edition)?|bonus\s+track(?:\s+version)?|special\s+edition|remaster(?:ed)?(?:\s+\d{4})?|anniversary\s+edition|\d+\s*(?:st|nd|rd|th)\s+anniversary\s+edition|collector'?s\s+edition|platinum\s+edition|super\s+deluxe|standard\s+edition)\s*(?:\)|\]|）|】)/giu

export const normalizeAlbumForCompare = (album?: string | null) => {
  let text = (album ?? '').trim()
  let previous = ''
  while (text && text != previous) {
    previous = text
    text = text.replace(albumVersionTagRx, ' ').replace(/\s+/g, ' ').trim()
  }
  return normalizeText(text)
}

export const isSingleOrEpAlbum = (album?: string | null) => {
  const text = (album ?? '').trim()
  if (!text) return false
  return /\s*[-–—]\s*(?:single|ep)\s*$/i.test(text) ||
    /(?:\(|\[)\s*(?:single|ep)\s*(?:\)|\])\s*$/i.test(text)
}

export const isCompilationAlbum = (album?: string | null) => {
  const text = (album ?? '').toLowerCase()
  if (!text) return false
  return /\bgreatest\s+hits\b/.test(text) ||
    /\bbest\s+of\b/.test(text) ||
    /\bnow\s+that'?s\s+what\s+i\s+call\b/.test(text) ||
    /\bessential\b/.test(text) ||
    /\banthology\b/.test(text) ||
    /\bcollection\b/.test(text) ||
    /\bcompilation\b/.test(text) ||
    /\bvarious\s+artists\b/.test(text) ||
    text.includes('精选') ||
    text.includes('合辑') ||
    text.includes('合集')
}

interface VersionQualifierRule {
  rx: RegExp
  penalty: number
  reject?: boolean
}

const versionQualifierRules: VersionQualifierRule[] = [
  // Strong exclusions: accompaniment, covers, novelty versions.
  { rx: /\binstrumental\b/i, penalty: 0, reject: true },
  { rx: /\bkaraoke\b/i, penalty: 0, reject: true },
  { rx: /伴奏/, penalty: 0, reject: true },
  { rx: /纯音乐/, penalty: 0, reject: true },
  { rx: /\boff\s*vocal\b/i, penalty: 0, reject: true },
  { rx: /\bacapella\b/i, penalty: 0, reject: true },
  { rx: /\ba\s+cappella\b/i, penalty: 0, reject: true },
  { rx: /\btribute\b/i, penalty: 0, reject: true },
  { rx: /\bcover\b/i, penalty: 0, reject: true },
  { rx: /翻唱/, penalty: 0, reject: true },
  { rx: /\b8d\b/i, penalty: 0, reject: true },
  { rx: /\bringtone\b/i, penalty: 0, reject: true },
  { rx: /\blullaby\b/i, penalty: 0, reject: true },
  { rx: /\bpiano\s+version\b/i, penalty: 0, reject: true },
  { rx: /\bmusic\s+box\b/i, penalty: 0, reject: true },
  // Derivative versions: penalize when the query did not ask for them.
  { rx: /\blive\b/i, penalty: -28 },
  { rx: /现场/, penalty: -28 },
  { rx: /\bremix(?:ed|es)?\b/i, penalty: -28 },
  { rx: /\bsped\s*up\b/i, penalty: -28 },
  { rx: /\bspeed\s*up\b/i, penalty: -28 },
  { rx: /\bslowed\b/i, penalty: -28 },
  { rx: /\breverb\b/i, penalty: -28 },
  { rx: /\bnightcore\b/i, penalty: -28 },
  { rx: /\bacoustic\b/i, penalty: -28 },
  { rx: /\bunplugged\b/i, penalty: -28 },
  { rx: /\bradio\s+edit\b/i, penalty: -28 },
  { rx: /\bdemo\b/i, penalty: -28 },
  { rx: /\bmashup\b/i, penalty: -28 },
  { rx: /\bdj\b/i, penalty: -28 },
  { rx: /\bclub\s+mix\b/i, penalty: -28 },
  { rx: /\bextended\s+mix\b/i, penalty: -28 },
  { rx: /\bclean\b/i, penalty: -28 },
  { rx: /\bedited\b/i, penalty: -28 },
]

const normalizeQualifierText = (value?: string | null) => {
  return (value ?? '')
    .normalize('NFKC')
    .toLowerCase()
}

const queryRequestsCleanOrEdited = (query: LyricSearchQuery) => {
  const text = normalizeQualifierText(`${query.name} ${query.album}`)
  return /\bclean\b/i.test(text) || /\bedited\b/i.test(text)
}

const normalizeAmllSearchText = (value?: string | null) => {
  return (value ?? '')
    .replace(/[’‘]/g, "'")
    .replace(/[“”]/g, '"')
    .replace(/？/g, '?')
    .replace(/！/g, '!')
    .replace(/\u3000/g, ' ')
}

const trailingTitleContextRx = /\s*(?:\([^()]*\)|\[[^[\]]*\]|（[^（）]*）|【[^【】]*】)\s*$/u

const getTitleVariants = (value?: string | null) => {
  const original = (value ?? '').trim()
  let withoutTrailingContext = original
  let previous = ''
  while (withoutTrailingContext && withoutTrailingContext != previous) {
    previous = withoutTrailingContext
    withoutTrailingContext = withoutTrailingContext.replace(trailingTitleContextRx, '').trim()
  }

  const variants = [
    normalizeText(original),
    normalizeText(withoutTrailingContext),
  ]
  return variants.filter((variant, index) => Boolean(variant) && variants.indexOf(variant) == index)
}

const getTitleMatchScore = (queryName: string, resultName: string) => {
  const queryVariants = getTitleVariants(queryName)
  const resultVariants = getTitleVariants(resultName)
  const queryFull = queryVariants[0]
  const resultFull = resultVariants[0]
  if (!queryFull || !resultFull) return -1

  if (queryFull == resultFull) return 72
  if (queryVariants.some(query => resultVariants.includes(query))) return 68

  // Apple commonly adds a release or soundtrack qualifier after the song
  // title. Treat a shared leading title as a strong, but not exact, match.
  if (queryFull.length >= 3 && resultFull.length >= 3) {
    if (queryFull.startsWith(resultFull) || resultFull.startsWith(queryFull)) return 60
  }
  return -1
}

export const sanitizeSearchQuery = (text: string): string => {
  return text
    .replace(/[/,、&|;]|(?:\s+(?:feat\.?|ft\.?|with)\s+)/gi, ' ')
    .replace(/\s+/g, ' ')
    .trim()
}

export const splitArtists = (singer?: string | null): string[] => {
  if (!singer) return []
  return String(singer)
    .split(/[/,、&|;]|(?:\s+(?:feat\.?|ft\.?|with)\s+)/i)
    .map(normalizeText)
    .filter(Boolean)
}

const getArtistMatchScore = (querySinger: string, resultSinger: string, candidateArtistList: string[] = []): number => {
  const queryNormalized = normalizeText(querySinger)
  const resultNormalized = normalizeText(resultSinger)
  if (!queryNormalized || !resultNormalized) return 0
  if (queryNormalized == resultNormalized) return 24

  const queryArtists = splitArtists(querySinger)
  const resultArtists = [
    ...candidateArtistList.map(normalizeText),
    ...splitArtists(resultSinger),
  ].filter(Boolean)

  let matchCount = 0
  for (const q of queryArtists) {
    if (resultArtists.some(r => r == q || r.includes(q) || q.includes(r))) {
      matchCount++
    }
  }

  if (matchCount > 0) {
    if (matchCount == queryArtists.length || matchCount == resultArtists.length) {
      return 24
    }
    return 18
  }

  if (queryNormalized.includes(resultNormalized) || resultNormalized.includes(queryNormalized)) {
    return 15
  }

  return -25
}

const parseDuration = (value?: string | number | null): number | null => {
  if (typeof value == 'number') return Number.isFinite(value) && value > 0 ? value : null
  if (!value) return null
  const parts = value.split(':').map(part => Number(part))
  if (!parts.length || parts.some(part => !Number.isFinite(part))) return null
  let seconds = 0
  for (const part of parts) seconds = seconds * 60 + part
  return seconds > 0 ? seconds : null
}

export const hasWordSyncedLyric = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null) => {
  return Boolean(lyricInfo?.lxlyric?.match(wordTimingTestRx)) || Boolean(lyricInfo?.ttml?.match(ttmlWordTimingRx))
}

export const hasLineSyncedLyric = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null) => {
  if (lyricInfo?.ttml?.match(ttmlLineTimingRx)) return true
  const lrc = lyricInfo?.lyric
  const lxlrc = lyricInfo?.lxlyric
  if (lxlrc?.match(timedLrcRx) && !isBoilerplatePureMusic(lxlrc)) return true
  if (lrc?.match(timedLrcRx) && !isBoilerplatePureMusic(lrc)) return true
  return false
}

export const hasAnyLyric = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null) => {
  if (lyricInfo?.ttml?.trim()) return true
  const lrc = lyricInfo?.lyric?.trim()
  const lxlrc = lyricInfo?.lxlyric?.trim()
  if (lxlrc && !isBoilerplatePureMusic(lxlrc)) return true
  if (lrc && !isBoilerplatePureMusic(lrc)) return true
  return false
}

const hasPlayableLyric = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null) => {
  return hasAnyLyric(lyricInfo)
}

const buildSearchQueryText = (query: LyricSearchQuery, singer = query.singer) => {
  const name = sanitizeSearchQuery(query.name)
  const artist = sanitizeSearchQuery(singer || '')
  return [name, artist].filter(Boolean).join(' ').trim()
}

const toSearchResult = (provider: MusicProviderId, musicInfo: LX.Music.MusicInfoOnline): LyricSearchResult => ({
  provider,
  id: musicInfo.id,
  name: musicInfo.name,
  singer: musicInfo.singer,
  album: musicInfo.meta.albumName ?? '',
  duration: parseDuration(musicInfo.interval),
  handle: musicInfo,
  musicInfo,
})

interface AmllSongItem {
  id?: number | string
  filename?: string
  musicNames?: string[]
  artistNames?: string[]
  albumNames?: string[]
  lyrics?: string
  format?: string
}

const isRecord = (value: unknown): value is Record<string, unknown> => {
  return Boolean(value) && typeof value == 'object' && !Array.isArray(value)
}

const getStringList = (value: unknown) => {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item == 'string' && Boolean(item.trim())).map(item => item.trim()) : []
}

const AMLL_BREAKER_THRESHOLD = 2
const AMLL_BREAKER_COOLDOWN_MS = 45_000
let amllConsecutiveFailures = 0
let amllBreakerOpenUntil = 0

const isAmllBreakerOpen = () => Date.now() < amllBreakerOpenUntil

const recordAmllFailure = () => {
  amllConsecutiveFailures++
  if (amllConsecutiveFailures >= AMLL_BREAKER_THRESHOLD) {
    amllBreakerOpenUntil = Date.now() + AMLL_BREAKER_COOLDOWN_MS
  }
}

const resetAmllBreaker = () => {
  amllConsecutiveFailures = 0
  amllBreakerOpenUntil = 0
}

const requestAmll = async(
  path: string,
  params: Record<string, string | number> = {},
  timeoutMs = 5_000,
  automatic = false,
  bypassBreaker = false,
) => {
  if (automatic && !bypassBreaker && isAmllBreakerOpen()) {
    throw new Error('AMLL TTML DB temporarily skipped after repeated failures')
  }
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) search.set(key, String(value))
  const query = search.size ? `?${search.toString()}` : ''
  const request = httpFetch(`${AMLL_API_BASE}${path}${query}`, {
    headers: {
      Accept: 'application/json',
    },
    timeout: timeoutMs,
  }) as unknown as { promise: Promise<{ statusCode?: number, body?: unknown }> }
  let response: { statusCode?: number, body?: unknown }
  try {
    response = await request.promise
  } catch (error) {
    if (automatic && !bypassBreaker) recordAmllFailure()
    throw error
  }
  const body = response?.body
  if (response?.statusCode != null && response.statusCode >= 400) {
    if (automatic && !bypassBreaker && (response.statusCode >= 500 || response.statusCode === 429)) {
      recordAmllFailure()
    }
    const message = isRecord(body) && typeof body.message == 'string' ? body.message : 'AMLL TTML DB request failed'
    throw new Error(`${message}${response.statusCode ? ` (${response.statusCode})` : ''}`)
  }
  if (!isRecord(body) || body.status != 200 || !isRecord(body.data)) {
    if (automatic && !bypassBreaker) recordAmllFailure()
    throw new Error('AMLL TTML DB returned an invalid response')
  }
  resetAmllBreaker()
  return body.data
}

const toAmllParam = (value: unknown) => {
  if (value == null) return null
  const text = String(value).trim()
  return text && text != 'undefined' && text != 'null' ? text : null
}

const getAmllPlatformParams = (query: LyricSearchQuery): Record<string, string> | null => {
  const musicInfo = query.musicInfo
  if (musicInfo?.source == 'tx') {
    const qqMusicId = toAmllParam(musicInfo.meta.id)
    if (qqMusicId) return { qqMusicId }
  }
  if (musicInfo?.source == 'wy') {
    const ncmMusicId = toAmllParam(musicInfo.meta.songId)
    if (ncmMusicId) return { ncmMusicId }
  }
  return null
}

const toAmllSearchResult = (item: AmllSongItem, isDirectMatch = false): LyricSearchResult | null => {
  if (item.id == null) return null
  const musicNames = getStringList(item.musicNames)
  const artistNames = getStringList(item.artistNames)
  const albumNames = getStringList(item.albumNames)
  return {
    provider: 'amll',
    id: String(item.id),
    name: musicNames[0] || '',
    singer: artistNames.join(' / ') || '',
    album: albumNames[0] || '',
    duration: null,
    handle: {
      id: item.id,
      lyrics: item.lyrics,
      isDirectMatch,
      musicNames,
      artistNames,
      albumNames,
    },
  }
}

const amllProvider: LyricProvider = {
  id: 'amll',
  label: providerLabels.amll,
  async search(query, options) {
    const automatic = options?.automatic ?? false
    const bypassBreaker = options?.bypassAmllBreaker ?? false
    const timeoutMs = options?.timeoutMs ?? (automatic ? 2_000 : 5_000)

    const platformParams = getAmllPlatformParams(query)
    const fetchPlatformResult = async(): Promise<LyricSearchResult[] | null> => {
      if (!platformParams) return null
      try {
        const data = await requestAmll('/v1/lyrics/get', {
          ...platformParams,
          format: 'ttml',
        }, timeoutMs, automatic, bypassBreaker)
        if (isRecord(data) && data.id != null) {
          const result = toAmllSearchResult(data as AmllSongItem, true)
          if (result) return [result]
        }
      } catch {
        // Fall back to metadata search when a source ID is stale or unmapped.
      }
      return null
    }

    const rawTitle = normalizeAmllSearchText(query.name).trim()
    let cleanTitle = rawTitle
    let previous = ''
    while (cleanTitle && cleanTitle != previous) {
      previous = cleanTitle
      cleanTitle = cleanTitle.replace(trailingTitleContextRx, '').trim()
    }
    const titleWithoutTrailingEnd = cleanTitle.replace(/[?!]+\s*$/u, '').trim()

    const primarySinger = query.singer
      ? normalizeAmllSearchText(query.singer.split(/[/,、&|;]|(?:\s+(?:feat\.?|ft\.?|with)\s+)/i)[0]?.trim() || '')
      : ''

    const querySearch = async(params: Record<string, string>) => {
      try {
        const data = await requestAmll('/v1/lyrics/search', {
          ...params,
          page: 1,
          pageSize: 25,
        }, timeoutMs, automatic, bypassBreaker)
        if (!isRecord(data) || !Array.isArray(data.items)) return []
        return data.items
          .filter(isRecord)
          .map(item => toAmllSearchResult(item as AmllSongItem))
          .filter((item): item is LyricSearchResult => item != null)
      } catch {
        return []
      }
    }

    const filterByArtist = (list: LyricSearchResult[]) => {
      if (!primarySinger) return list
      return list.filter(item => {
        const handle = item.handle as (AmllSongItem & { artistNames?: string[] }) | undefined
        return getArtistMatchScore(query.singer, item.singer, handle?.artistNames ?? []) > 0
      })
    }

    if (automatic && platformParams && cleanTitle && primarySinger) {
      // Auto mode: fire platform lookup and metadata search together so a
      // missing source ID never serializes two full network round trips.
      const [platformResults, searchResults] = await Promise.all([
        fetchPlatformResult(),
        querySearch({ musicName: cleanTitle, artistName: primarySinger }),
      ])
      if (platformResults) return platformResults
      let results = filterByArtist(searchResults)
      if (!results.length && titleWithoutTrailingEnd && titleWithoutTrailingEnd != cleanTitle) {
        results = filterByArtist(await querySearch({ musicName: titleWithoutTrailingEnd, artistName: primarySinger }))
      }
      if (!results.length && rawTitle && rawTitle != cleanTitle && rawTitle != titleWithoutTrailingEnd) {
        results = filterByArtist(await querySearch({ musicName: rawTitle, artistName: primarySinger }))
      }
      return results
    }

    const platformResults = await fetchPlatformResult()
    if (platformResults) return platformResults

    const searchTitles = [cleanTitle, titleWithoutTrailingEnd, rawTitle]
      .filter((title, index, values) => Boolean(title) && values.indexOf(title) == index)
    let results: LyricSearchResult[] = []
    for (const title of searchTitles) {
      results = await querySearch(primarySinger
        ? { musicName: title, artistName: primarySinger }
        : { musicName: title })
      if (results.length) break
    }

    return filterByArtist(results)
  },
  async getLyric(result, options) {
    const cachedItem = result.handle as AmllSongItem | undefined
    if (cachedItem && typeof cachedItem.lyrics == 'string' && cachedItem.lyrics.trim()) {
      return {
        lyric: '',
        ttml: cachedItem.lyrics,
        provider: 'amll',
      }
    }
    const automatic = options?.automatic ?? false
    const bypassBreaker = options?.bypassAmllBreaker ?? false
    const timeoutMs = options?.timeoutMs ?? (automatic ? 2_000 : 5_000)
    const data = await requestAmll('/v1/lyrics/get', {
      id: result.id,
      format: 'ttml',
    }, timeoutMs, automatic, bypassBreaker)
    if (!isRecord(data) || typeof data.lyrics != 'string' || !data.lyrics.trim()) {
      throw new Error(`${providerLabels.amll} returned no playable lyric`)
    }
    return {
      lyric: '',
      ttml: data.lyrics,
      provider: 'amll',
    }
  },
}

const findTtml = (value: unknown, seen = new Set<object>()): string | null => {
  if (typeof value == 'string') return /<tt(?:\s|>)/i.test(value) ? value : null
  if (Array.isArray(value)) {
    for (const item of value) {
      const ttml = findTtml(item, seen)
      if (ttml) return ttml
    }
    return null
  }
  if (value && typeof value == 'object') {
    if (seen.has(value)) return null
    seen.add(value)
    const record = value as Record<string, unknown>
    for (const key of ['ttml', 'ttmlLocalizations', 'syllable-lyrics', 'content']) {
      const ttml = findTtml(record[key], seen)
      if (ttml) return ttml
    }
    for (const item of Object.values(record)) {
      const ttml = findTtml(item, seen)
      if (ttml) return ttml
    }
  }
  return null
}

const DEFAULT_APPLE_DEV_TOKEN = 'Bearer eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiIsImtpZCI6IldlYlBsYXlLaWQifQ.eyJpc3MiOiJBTVBXZWJQbGF5IiwiaWF0IjoxNzkwODk0NTM2LCJleHAiOjE3OTY5NDI1MzYsInJvb3RfaHR0cHNfb3JpZ2luIjpbImFwcGxlLmNvbSJdfQ.VPhwMsGxew0uPgpC1HvhCyQmaWNI5AmJsCxSRT3NFlbF79Gtfdg2O1r-QZv6Gbj7lzYtCSxsmcVDbWA9ujHsHA'

const hasInvalidHeaderChars = (value: string) => /[^\x20-\x7e]/.test(value)

const isJwtExpired = (token: string): boolean => {
  try {
    if (hasInvalidHeaderChars(token)) return true
    const raw = token.replace(/^Bearer\s+/i, '').trim()
    const parts = raw.split('.')
    if (parts.length < 2) return true
    const payload = JSON.parse(atob(parts[1]))
    if (typeof payload.exp === 'number' && Date.now() / 1000 >= payload.exp - 60) {
      return true
    }
    return false
  } catch {
    return true
  }
}

const getAppleCredentials = () => {
  let authorization = appSetting['lyric.apple.authorization'].trim()
  if (!authorization || isJwtExpired(authorization)) {
    authorization = DEFAULT_APPLE_DEV_TOKEN
  }
  const mediaUserToken = appSetting['lyric.apple.mediaUserToken'].trim()
  const storefront = appSetting['lyric.apple.storefront'].trim() || 'cn'
  if (!authorization || !mediaUserToken) throw new Error('Apple Music credentials are not configured')
  if (hasInvalidHeaderChars(mediaUserToken)) {
    throw new Error('Media-User-Token 包含无效字符，请检查是否粘贴了多余内容')
  }
  return { authorization, mediaUserToken, storefront }
}

const requestApple = async(path: string, params: Record<string, string | number> = {}, allowNotFound = false, timeoutMs = 4_000) => {
  const { authorization, mediaUserToken, storefront } = getAppleCredentials()
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) search.set(key, String(value))
  const query = search.size ? `?${search.toString()}` : ''
  const request = httpFetch(`${APPLE_API_BASE}/${encodeURIComponent(storefront)}${path}${query}`, {
    headers: {
      Authorization: authorization,
      'Media-User-Token': mediaUserToken,
      Origin: 'https://music.apple.com',
      Referer: 'https://music.apple.com/',
      Accept: 'application/json',
      'Accept-Language': 'zh-Hans-CN,zh-Hans;q=0.9,zh;q=0.8,en-US;q=0.7,en;q=0.6',
      'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36',
    },
    timeout: timeoutMs,
  }) as unknown as { promise: Promise<{ statusCode?: number, body?: unknown }> }
  const response = await request.promise

  if (allowNotFound && (response?.statusCode === 404 || response?.statusCode === 401 || response?.statusCode === 403)) return null

  if (!response || (response.statusCode != null && (response.statusCode < 200 || response.statusCode >= 300))) {
    if (response?.statusCode === 404) {
      throw new Error('Apple Music 该曲目暂无可用歌词 (404)')
    }
    if (response?.statusCode === 401 || response?.statusCode === 403) {
      throw new Error(`Apple Music 凭据失效或无权限 (${response.statusCode})`)
    }
    throw new Error(`Apple Music request failed${response?.statusCode ? ` (${response.statusCode})` : ''}`)
  }
  if (typeof response.body == 'string') {
    try {
      return JSON.parse(response.body) as Record<string, any>
    } catch {
      throw new Error('Apple Music returned an invalid response')
    }
  }
  if (!response.body || typeof response.body != 'object') throw new Error('Apple Music returned an invalid response')
  return response.body as Record<string, any>
}

// Apple catalog data is also used by the player detail artwork resolver. Keep
// the request path and credential handling in one place so both callers use
// the same storefront and request headers.
export const requestAppleMusicCatalog = async(path: string, params: Record<string, string | number> = {}, allowNotFound = false) => {
  return requestApple(path, params, allowNotFound)
}

const createSdkProvider = (id: MusicProviderId): LyricProvider => ({
  id,
  label: providerLabels[id],
  async search(query) {
    const sdk = musicSdk as any
    const current = query.musicInfo
    const term = buildSearchQueryText(query)
    let list: any[] = []
    try {
      const result = await sdk[id].musicSearch.search(term, 1, 15)
      list = result?.list ?? []
    } catch {
      const primarySinger = splitArtists(query.singer)[0]
      if (primarySinger) {
        try {
          const result = await sdk[id].musicSearch.search(`${query.name} ${primarySinger}`.trim(), 1, 15)
          list = result?.list ?? []
        } catch {}
      }
    }
    const results = list.map((item: any) => toSearchResult(id, toNewMusicInfo(item) as LX.Music.MusicInfoOnline))
    if (current?.source == id && !results.some(r => r.id === current.id)) {
      results.unshift(toSearchResult(id, current))
    }
    return results
  },
  async getLyric(result) {
    if (!result.musicInfo) throw new Error('Missing music source result')
    const sdk = musicSdk as any
    const request = sdk[id].getLyric(toOldMusicInfo(result.musicInfo)) as { promise: Promise<LX.Music.LyricInfo> }
    const lyricInfo = await request.promise
    if (!hasPlayableLyric(lyricInfo)) throw new Error(`${providerLabels[id]} returned no playable lyric`)
    return {
      ...lyricInfo,
      provider: id,
    }
  },
})

export const extractLocalizationTtml = (value: unknown): string | null => {
  if (!value) return null
  if (typeof value == 'string') return /<tt(?:\s|>)/i.test(value) ? value : null
  if (typeof value == 'object' && value != null) {
    if (Array.isArray(value)) {
      for (const item of value) {
        const found = extractLocalizationTtml(item)
        if (found) return found
      }
      return null
    }
    const record = value as Record<string, unknown>
    const preferredKeys = ['zh-Hans-CN', 'zh-Hans', 'zh-CN', 'zh', 'zh-Hant', 'zh-TW', 'zh-HK']
    for (const key of preferredKeys) {
      if (record[key]) {
        const ttml = findTtml(record[key])
        if (ttml) return ttml
      }
    }
    for (const [k, v] of Object.entries(record)) {
      if (/zh/i.test(k)) {
        const ttml = findTtml(v)
        if (ttml) return ttml
      }
    }
    for (const item of Object.values(record)) {
      const ttml = findTtml(item)
      if (ttml) return ttml
    }
  }
  return null
}

const parseTtmlTime = (timeStr?: string | null): number => {
  if (!timeStr) return 0
  const clean = timeStr.trim()
  if (!clean) return 0
  if (clean.endsWith('s')) {
    const s = Number(clean.slice(0, -1))
    return Number.isFinite(s) ? Math.round(s * 1000) : 0
  }
  const parts = clean.split(':')
  const secPart = parts.pop() ?? '0'
  const [secVal = '0', fracVal = ''] = secPart.split(/[.,]/)
  const seconds = Number(secVal) || 0
  const minutes = Number(parts.pop() ?? 0) || 0
  const hours = Number(parts.pop() ?? 0) || 0
  const fraction = Number((fracVal + '000').slice(0, 3)) || 0
  if (![hours, minutes, seconds, fraction].every(Number.isFinite)) return 0
  return hours * 3600000 + minutes * 60000 + seconds * 1000 + fraction
}

const formatLrcTime = (timeMs: number): string => {
  const m = Math.floor(timeMs / 60000)
  const s = Math.floor((timeMs % 60000) / 1000)
  const cs = Math.floor((timeMs % 1000) / 10)
  const pad = (n: number, w = 2) => String(n).padStart(w, '0')
  return `[${pad(m)}:${pad(s)}.${pad(cs)}]`
}

const TTML_SECONDARY_ROLES = new Set(['x-translation', 'x-roman'])

const extractPrimaryTtmlText = (node: Node): string => {
  const parts: string[] = []
  const walk = (n: Node): void => {
    if (n.nodeType === 1) {
      const role = (n as Element).getAttribute('ttm:role') ?? (n as Element).getAttribute('role')
      if (role && TTML_SECONDARY_ROLES.has(role)) return
    } else if (n.nodeType === 3) {
      parts.push(n.nodeValue ?? '')
      return
    }
    n.childNodes.forEach(child => {
      walk(child)
    })
  }
  walk(node)
  return parts.join('').replace(/\s+/g, ' ').trim()
}

export const convertTtmlToLrc = (ttml: string): string => {
  try {
    const doc = new DOMParser().parseFromString(ttml, 'application/xml')
    if (doc.querySelector('parsererror')) return ''
    const pList = Array.from(doc.getElementsByTagName('p'))
    const lines: Array<{ time: number, text: string }> = []
    for (const p of pList) {
      const begin = p.getAttribute('begin')
      if (!begin) continue
      const text = extractPrimaryTtmlText(p)
      if (!text) continue
      const time = parseTtmlTime(begin)
      lines.push({ time, text })
    }
    if (!lines.length) return ''
    lines.sort((a, b) => a.time - b.time)
    return lines.map(line => `${formatLrcTime(line.time)}${line.text}`).join('\n')
  } catch {
    return ''
  }
}

export const extractTlyricFromEmbeddedTtml = (ttml: string): string => {
  try {
    const doc = new DOMParser().parseFromString(ttml, 'application/xml')
    if (doc.querySelector('parsererror')) return ''

    // Prioritize Chinese translation block if multiple translations exist
    const translationElements = Array.from(doc.getElementsByTagName('translation'))
    let targetTranslation: Element | null = null
    if (translationElements.length) {
      targetTranslation = translationElements.find(el => {
        const lang = el.getAttribute('xml:lang') ?? el.getAttribute('lang') ?? ''
        return /zh-Hans/i.test(lang)
      }) ?? translationElements.find(el => {
        const lang = el.getAttribute('xml:lang') ?? el.getAttribute('lang') ?? ''
        return /zh/i.test(lang)
      }) ?? translationElements[0]
    }

    const textElements = Array.from(targetTranslation ? targetTranslation.getElementsByTagName('text') : doc.getElementsByTagName('text'))
    if (!textElements.length) return ''

    const transMap = new Map<string, string>()
    for (const el of textElements) {
      const forId = el.getAttribute('for')
      const text = el.textContent?.trim()
      if (forId && text) transMap.set(forId, text)
    }
    if (!transMap.size) return ''

    const pElements = Array.from(doc.getElementsByTagName('p'))
    const tlyricLines: string[] = []
    const ITUNES_NS = 'http://music.apple.com/lyric-ttml-internal'

    for (let i = 0; i < pElements.length; i++) {
      const p = pElements[i]
      const key = p.getAttribute('itunes:key') ?? p.getAttributeNS(ITUNES_NS, 'key') ?? p.getAttribute('key') ?? `line_${i + 1}`
      const begin = p.getAttribute('begin')
      const transText = transMap.get(key) ?? transMap.get(`L${i + 1}`) ?? transMap.get(`line_${i + 1}`)
      if (begin && transText) {
        const timeMs = parseTtmlTime(begin)
        tlyricLines.push(`${formatLrcTime(timeMs)}${transText}`)
      }
    }
    return tlyricLines.join('\n')
  } catch {
    return ''
  }
}

export const extractTranslationsFromLocalTtml = (localTtml: string): {
  map: Map<string, string>
  timeMap: Map<number, string>
  list: string[]
} => {
  const map = new Map<string, string>()
  const timeMap = new Map<number, string>()
  const list: string[] = []

  try {
    const doc = new DOMParser().parseFromString(localTtml, 'application/xml')
    if (doc.querySelector('parsererror')) return { map, timeMap, list }

    const textElements = Array.from(doc.getElementsByTagName('text'))
    for (const el of textElements) {
      const forId = el.getAttribute('for')
      const text = el.textContent?.trim()
      if (forId && text) map.set(forId, text)
      if (text) list.push(text)
    }

    const pElements = Array.from(doc.getElementsByTagName('p'))
    for (const p of pElements) {
      const key = p.getAttribute('itunes:key') ?? p.getAttributeNS('http://music.apple.com/lyric-ttml-internal', 'key')
      const text = p.textContent?.trim()
      const begin = p.getAttribute('begin')
      if (begin && text) {
        timeMap.set(parseTtmlTime(begin), text)
      }
      if (key && text && !map.has(key)) map.set(key, text)
      if (text && map.size === 0) list.push(text)
    }
  } catch (err) {
    console.warn('[lyric] Failed to parse local TTML:', err)
  }

  return { map, timeMap, list }
}

export const buildMergedTtmlAndTlyric = (mainTtml: string, localTtml: string): {
  mergedTtml: string
  tlyric: string
} => {
  try {
    const mainDoc = new DOMParser().parseFromString(mainTtml, 'application/xml')
    if (mainDoc.querySelector('parsererror')) {
      return { mergedTtml: mainTtml, tlyric: convertTtmlToLrc(localTtml) }
    }

    const { map: transMap, timeMap, list: transList } = extractTranslationsFromLocalTtml(localTtml)
    const pElements = Array.from(mainDoc.getElementsByTagName('p'))
    const tlyricLines: string[] = []

    const findTranslation = (key: string, begin: string | null, index: number): string | null => {
      if (transMap.has(key)) return transMap.get(key)!
      if (begin) {
        const timeMs = parseTtmlTime(begin)
        if (timeMap.has(timeMs)) return timeMap.get(timeMs)!
        let bestDist = 600
        let bestText: string | null = null
        for (const [t, text] of timeMap.entries()) {
          const dist = Math.abs(t - timeMs)
          if (dist < bestDist) {
            bestDist = dist
            bestText = text
          }
        }
        if (bestText) return bestText
      }
      return transList[index] ?? null
    }

    for (let i = 0; i < pElements.length; i++) {
      const p = pElements[i]
      const key = p.getAttribute('itunes:key') ?? p.getAttributeNS('http://music.apple.com/lyric-ttml-internal', 'key') ?? `line_${i + 1}`
      const begin = p.getAttribute('begin')
      const transText = findTranslation(key, begin, i)
      if (begin && transText) {
        const timeMs = parseTtmlTime(begin)
        tlyricLines.push(`${formatLrcTime(timeMs)}${transText}`)
      }
    }

    // Merge <translations> into mainDoc <iTunesMetadata>
    // AMLL TTMLParser uses head.getElementsByTagName('iTunesMetadata') and
    // getElementsByTagName('translations') / getElementsByTagName('translation') / getElementsByTagName('text')
    // without XML namespace prefixes on element names.
    let iTunesMeta: Element | undefined = mainDoc.getElementsByTagName('iTunesMetadata')[0]
    if (!iTunesMeta) {
      let metadata: Element | undefined = mainDoc.getElementsByTagName('metadata')[0]
      if (!metadata) {
        let head: Element | undefined = mainDoc.getElementsByTagName('head')[0]
        if (!head) {
          head = mainDoc.createElement('head')
          mainDoc.documentElement.insertBefore(head, mainDoc.documentElement.firstChild)
        }
        metadata = mainDoc.createElement('metadata')
        head.appendChild(metadata)
      }
      iTunesMeta = mainDoc.createElement('iTunesMetadata')
      metadata.appendChild(iTunesMeta)
    }

    let translationsContainer: Element | undefined = iTunesMeta.getElementsByTagName('translations')[0]
    if (!translationsContainer) {
      translationsContainer = mainDoc.createElement('translations')
      iTunesMeta.appendChild(translationsContainer)
    }

    const translationEl = mainDoc.createElement('translation')
    translationEl.setAttribute('xml:lang', 'zh-Hans')

    const ITUNES_NS = 'http://music.apple.com/lyric-ttml-internal'
    for (let i = 0; i < pElements.length; i++) {
      const p = pElements[i]
      let key = p.getAttribute('itunes:key') ?? p.getAttributeNS(ITUNES_NS, 'key')
      if (!key) {
        key = `line_${i + 1}`
        p.setAttribute('itunes:key', key)
      }
      const begin = p.getAttribute('begin')
      const transText = findTranslation(key, begin, i)
      if (transText) {
        const textEl = mainDoc.createElement('text')
        textEl.setAttribute('for', key)
        textEl.textContent = transText
        translationEl.appendChild(textEl)
      }
    }
    translationsContainer.appendChild(translationEl)

    const mergedTtml = new XMLSerializer().serializeToString(mainDoc)
    const tlyric = tlyricLines.join('\n')
    return { mergedTtml, tlyric }
  } catch (err) {
    console.warn('[lyric] Failed to merge TTML localizations:', err)
    return { mergedTtml: mainTtml, tlyric: convertTtmlToLrc(localTtml) }
  }
}

export const injectTlyricIntoTtml = (mainTtml: string, tlyric: string): string => {
  try {
    const doc = new DOMParser().parseFromString(mainTtml, 'application/xml')
    if (doc.querySelector('parsererror')) return mainTtml

    // If it already has translations, don't overwrite
    if (doc.getElementsByTagName('translation').length > 0) return mainTtml

    const pElements = Array.from(doc.getElementsByTagName('p'))
    if (!pElements.length) return mainTtml

    const tlyricLines: Array<{ time: number, text: string }> = []
    for (const rawLine of tlyric.split(/\r\n|\n|\r/)) {
      const line = rawLine.trim()
      if (!line) continue
      const match = line.match(/^\[(\d{1,3}:\d{1,2}(?:[.,]\d{1,3})?)\](.*)$/)
      if (match) {
        const time = parseTtmlTime(match[1])
        const text = match[2].trim()
        if (text) tlyricLines.push({ time, text })
      }
    }
    if (!tlyricLines.length) return mainTtml

    const ITUNES_NAMESPACE = 'http://music.apple.com/lyric-ttml-internal'
    if (!doc.documentElement.getAttribute('xmlns:itunes')) {
      doc.documentElement.setAttribute('xmlns:itunes', ITUNES_NAMESPACE)
    }

    let head = doc.getElementsByTagName('head')[0]
    if (!head) {
      head = doc.createElement('head')
      doc.documentElement.insertBefore(head, doc.documentElement.firstChild)
    }
    let metadata: any = doc.getElementsByTagName('metadata')[0]
    if (!metadata) {
      metadata = doc.createElement('metadata')
      head.appendChild(metadata)
    }
    let iTunesMeta: any = doc.getElementsByTagName('iTunesMetadata')[0]
    if (!iTunesMeta) {
      iTunesMeta = doc.createElement('iTunesMetadata')
      metadata.appendChild(iTunesMeta)
    }
    let translationsContainer: any = doc.getElementsByTagName('translations')[0]
    if (!translationsContainer) {
      translationsContainer = doc.createElement('translations')
      iTunesMeta.appendChild(translationsContainer)
    }

    const translationEl = doc.createElement('translation')
    translationEl.setAttribute('xml:lang', 'zh-Hans')

    const usedIndices = new Set<number>()

    for (let i = 0; i < pElements.length; i++) {
      const p = pElements[i]
      let key = p.getAttributeNS(ITUNES_NAMESPACE, 'key') ?? p.getAttribute('itunes:key') ?? p.getAttribute('key') ?? ''
      if (!key.trim()) {
        key = `L${i + 1}`
        p.setAttribute('itunes:key', key)
      }
      const begin = p.getAttribute('begin')
      const pTime = begin ? parseTtmlTime(begin) : null

      let bestText: string | null = null
      if (pTime != null) {
        let bestDist = 2000
        let bestIdx = -1
        for (let j = 0; j < tlyricLines.length; j++) {
          if (usedIndices.has(j)) continue
          const dist = Math.abs(tlyricLines[j].time - pTime)
          if (dist < bestDist) {
            bestDist = dist
            bestIdx = j
          }
        }
        if (bestIdx >= 0) {
          bestText = tlyricLines[bestIdx].text
          usedIndices.add(bestIdx)
        }
      }

      if (bestText) {
        const textEl = doc.createElement('text')
        textEl.setAttribute('for', key)
        textEl.textContent = bestText
        translationEl.appendChild(textEl)
      }
    }

    if (translationEl.childNodes.length > 0) {
      translationsContainer.appendChild(translationEl)
      return new XMLSerializer().serializeToString(doc)
    }
    return mainTtml
  } catch {
    return mainTtml
  }
}

export const getTranslationFromLyric = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null): string | null => {
  if (!lyricInfo) return null
  if (lyricInfo.tlyric?.trim()) return lyricInfo.tlyric.trim()
  if (lyricInfo.ttml && /<translation[\s>]/i.test(lyricInfo.ttml)) {
    return extractTlyricFromEmbeddedTtml(lyricInfo.ttml) || null
  }
  return null
}

const MAX_APPLE_SONG_CATALOG_CACHE = 600
const appleSongCatalogCache = new Map<string, LyricSearchResult>()
const appleSongCatalogBuckets = new Map<string, Set<string>>()

const removeAppleSongCatalogEntry = (id: string) => {
  const existing = appleSongCatalogCache.get(id)
  appleSongCatalogCache.delete(id)
  if (!existing) return
  for (const key of getTitleVariants(existing.name)) {
    const bucket = appleSongCatalogBuckets.get(key)
    if (!bucket) continue
    bucket.delete(id)
    if (!bucket.size) appleSongCatalogBuckets.delete(key)
  }
}

const trimAppleSongCatalogCache = () => {
  while (appleSongCatalogCache.size > MAX_APPLE_SONG_CATALOG_CACHE) {
    const oldestId = appleSongCatalogCache.keys().next().value
    if (oldestId === undefined) break
    removeAppleSongCatalogEntry(oldestId)
  }
}

const clearAppleSongCatalogCache = () => {
  appleSongCatalogCache.clear()
  appleSongCatalogBuckets.clear()
}

export const indexAppleCatalogSongs = (items: unknown[]) => {
  if (!Array.isArray(items) || !items.length) return
  for (const item of items) {
    if (!isRecord(item)) continue
    const rawId = item.id
    if (typeof rawId != 'string' && typeof rawId != 'number') continue
    const id = String(rawId)
    if (!id || id == 'undefined' || id == 'null') continue
    const attributes = item.attributes
    if (!isRecord(attributes)) continue
    const name = typeof attributes.name == 'string' ? attributes.name : ''
    if (!name.trim()) continue
    const durationInMillis = attributes.durationInMillis
    const result: LyricSearchResult = {
      provider: 'apple',
      id,
      name,
      singer: typeof attributes.artistName == 'string' ? attributes.artistName : '',
      album: typeof attributes.albumName == 'string' ? attributes.albumName : '',
      duration: typeof durationInMillis == 'number' && Number.isFinite(durationInMillis) ? durationInMillis / 1000 : null,
      handle: item,
    }
    removeAppleSongCatalogEntry(id)
    appleSongCatalogCache.set(id, result)
    for (const key of getTitleVariants(name)) {
      let bucket = appleSongCatalogBuckets.get(key)
      if (!bucket) {
        bucket = new Set()
        appleSongCatalogBuckets.set(key, bucket)
      }
      bucket.add(id)
    }
  }
  trimAppleSongCatalogCache()
}

export const lookupCachedAppleSong = (query: LyricSearchQuery): LyricSearchResult | null => {
  if (!appleSongCatalogCache.size) return null
  const candidates: LyricSearchResult[] = []
  const seen = new Set<string>()
  for (const titleKey of getTitleVariants(query.name)) {
    const bucket = appleSongCatalogBuckets.get(titleKey)
    if (!bucket) continue
    for (const id of bucket) {
      if (seen.has(id)) continue
      seen.add(id)
      const cached = appleSongCatalogCache.get(id)
      if (cached) candidates.push(cached)
    }
  }
  if (!candidates.length) return null
  const sorted = getSortedLyricCandidates(query, candidates)
  if (!sorted.length) return null
  const best = sorted[0]
  if (getMatchScore(query, best) < 92) return null
  if (appleSongCatalogCache.delete(best.id)) appleSongCatalogCache.set(best.id, best)
  return best
}

const appleProvider: LyricProvider = {
  id: 'apple',
  label: providerLabels.apple,
  async search(query, options) {
    if (!isAppleMusicConfigured()) return []
    const automatic = options?.automatic ?? false
    const timeoutMs = options?.timeoutMs ?? (automatic ? 2_000 : 4_000)
    const limit = automatic ? 15 : 25
    const singer = query.appleSinger ?? query.singer
    const term = buildSearchQueryText(query, singer)
    let body = await requestApple('/search', {
      term,
      types: 'songs',
      limit,
    }, false, timeoutMs)
    let data: any[] = body?.results?.songs?.data ?? []
    indexAppleCatalogSongs(data)
    if (!data.length && singer) {
      const primarySinger = splitArtists(singer)[0]
      if (primarySinger && primarySinger !== singer) {
        body = await requestApple('/search', {
          term: `${sanitizeSearchQuery(query.name)} ${primarySinger}`.trim(),
          types: 'songs',
          limit,
        }, false, timeoutMs)
        data = body?.results?.songs?.data ?? []
        indexAppleCatalogSongs(data)
      }
    }

    const queryAlbumNorm = normalizeAlbumForCompare(query.album)
    const hasAlbumHit = (items: any[]) => {
      if (!queryAlbumNorm) return true
      return items.some(item => {
        const resultAlbumNorm = normalizeAlbumForCompare(item?.attributes?.albumName)
        return Boolean(resultAlbumNorm) && (
          resultAlbumNorm == queryAlbumNorm ||
          resultAlbumNorm.includes(queryAlbumNorm) ||
          queryAlbumNorm.includes(resultAlbumNorm)
        )
      })
    }

    if (!automatic && queryAlbumNorm && !hasAlbumHit(data)) {
      try {
        const albumTerm = `${sanitizeSearchQuery(query.name)} ${sanitizeSearchQuery(query.album)}`.trim()
        const albumBody = await requestApple('/search', {
          term: albumTerm,
          types: 'songs',
          limit,
        }, false, timeoutMs)
        const extra: any[] = albumBody?.results?.songs?.data ?? []
        indexAppleCatalogSongs(extra)
        const seenIds = new Set(data.map(item => String(item?.id)))
        for (const item of extra) {
          const id = String(item?.id)
          if (!id || id === 'undefined' || seenIds.has(id)) continue
          seenIds.add(id)
          data.push(item)
        }
      } catch {
        // Supplemental album query is best-effort; keep primary results.
      }
    }

    return data.map((item: any): LyricSearchResult => {
      const attributes = item.attributes ?? {}
      return {
        provider: 'apple',
        id: String(item.id),
        name: attributes.name ?? '',
        singer: attributes.artistName ?? '',
        album: attributes.albumName ?? '',
        duration: typeof attributes.durationInMillis == 'number' ? attributes.durationInMillis / 1000 : null,
        handle: item,
      }
    })
  },
  async getLyric(result, options) {
    const automatic = options?.automatic ?? false
    const timeoutMs = options?.timeoutMs ?? (automatic ? 2_000 : 4_000)
    const songId = encodeURIComponent(result.id)

    // Fetch syllable-lyrics (word timing) and lyrics (line timing) together.
    // Only retry once without localization when the endpoint is 404 (null);
    // English-only tracks should not serialize 4 fallback requests.
    const fetchAppleLyricEndpoint = async(endpoint: 'syllable-lyrics' | 'lyrics') => {
      try {
        let body = await requestApple(`/songs/${songId}/${endpoint}`, {
          extend: 'ttmlLocalizations',
          l: 'zh-Hans-CN',
        }, true, timeoutMs)
        if (body == null) {
          body = await requestApple(`/songs/${songId}/${endpoint}`, {}, true, timeoutMs)
        }
        if (!body) return null
        const attributes = body.data?.[0]?.attributes ?? {}
        const mainTtml = findTtml(attributes.ttml) ?? findTtml(attributes['syllable-lyrics'])
        const localizationTtml = extractLocalizationTtml(attributes.ttmlLocalizations)
        if (mainTtml) return { ttml: mainTtml, localTtml: localizationTtml }
        const fallbackTtml = findTtml(attributes.ttmlLocalizations)
        if (fallbackTtml) return { ttml: fallbackTtml, localTtml: null }
      } catch {}
      return null
    }

    const buildAppleLyricInfo = (
      mainTtml: string,
      localTtml: string | null,
    ): LX.Music.LyricInfo => {
      let finalTtml = mainTtml
      let tlyric: string | null = null
      if (localTtml) {
        const merged = buildMergedTtmlAndTlyric(mainTtml, localTtml)
        finalTtml = merged.mergedTtml
        tlyric = merged.tlyric || null
      } else if (/<translation[\s>]/i.test(finalTtml)) {
        tlyric = extractTlyricFromEmbeddedTtml(finalTtml) || null
      }
      return {
        lyric: '',
        tlyric,
        ttml: finalTtml,
        provider: 'apple',
      }
    }

    const applyLyricsTranslation = (
      localTtml: string | null,
      lyricsResult: { ttml: string | null, localTtml: string | null } | null,
    ): string | null => {
      if (localTtml) return localTtml
      if (lyricsResult?.localTtml) return lyricsResult.localTtml
      if (lyricsResult?.ttml && /<translations[\s>]|<translation[\s>]/i.test(lyricsResult.ttml)) {
        return lyricsResult.ttml
      }
      return null
    }

    const syllablePromise = fetchAppleLyricEndpoint('syllable-lyrics')
    const lyricsPromise = fetchAppleLyricEndpoint('lyrics').catch(() => null)

    const syllableResult = await syllablePromise
    if (syllableResult?.ttml) {
      const hasEmbeddedTranslation = Boolean(syllableResult.localTtml) || /<translations[\s>]|<translation[\s>]/i.test(syllableResult.ttml)
      let localTtml = syllableResult.localTtml ?? null
      if (!hasEmbeddedTranslation && appSetting['lyric.autoMatchTranslation']) {
        // Give /lyrics a short 180ms head start to lend a translation, but
        // never let a slow or 404 line endpoint delay word-synced lyrics.
        let timer: ReturnType<typeof setTimeout> | null = null
        try {
          const raced = await Promise.race([
            lyricsPromise.then(result => ({ timedOut: false as const, result })),
            new Promise<{ timedOut: true, result: null }>(resolve => {
              timer = setTimeout(() => {
                resolve({ timedOut: true, result: null })
              }, 180)
            }),
          ])
          if (!raced.timedOut) {
            localTtml = applyLyricsTranslation(localTtml, raced.result)
          }
        } finally {
          if (timer) clearTimeout(timer)
        }
      }
      return buildAppleLyricInfo(syllableResult.ttml, localTtml)
    }

    const lyricsResult = await lyricsPromise
    if (lyricsResult?.ttml) {
      return buildAppleLyricInfo(lyricsResult.ttml, lyricsResult.localTtml ?? null)
    }

    throw new Error('Apple Music 该曲目暂无可用歌词')
  },
}

const providers: Record<SearchableProviderId, LyricProvider> = {
  amll: amllProvider,
  apple: appleProvider,
  tx: createSdkProvider('tx'),
  wy: createSdkProvider('wy'),
  kg: createSdkProvider('kg'),
  kw: createSdkProvider('kw'),
  mg: createSdkProvider('mg'),
}

export const isAppleMusicConfigured = () => {
  const authorization = appSetting['lyric.apple.authorization'].trim() || DEFAULT_APPLE_DEV_TOKEN
  return Boolean(authorization && appSetting['lyric.apple.mediaUserToken'].trim())
}

export const verifyAppleMusicCredentials = async() => {
  await requestApple('/search', {
    term: 'test',
    types: 'songs',
    limit: 1,
  })

  const { authorization, mediaUserToken } = getAppleCredentials()
  const request = httpFetch('https://amp-api.music.apple.com/v1/me/storefront', {
    headers: {
      Authorization: authorization,
      'Media-User-Token': mediaUserToken,
      Origin: 'https://music.apple.com',
      Referer: 'https://music.apple.com/',
      Accept: 'application/json',
    },
    timeout: 5_000,
  }) as unknown as { promise: Promise<{ statusCode?: number, body?: unknown }> }
  const response = await request.promise
  if (response?.statusCode === 401 || response?.statusCode === 403) {
    throw new Error(`Media-User-Token 已过期或无效 (${response.statusCode})，请在浏览器中重新登录 Apple Music 并更新设置`)
  }
}

const WARM_UP_INTERVAL_MS = 45_000
let lastLyricWarmUpAt = 0

export const warmUpLyricConnections = (): void => {
  try {
    const now = Date.now()
    if (now - lastLyricWarmUpAt < WARM_UP_INTERVAL_MS) return
    lastLyricWarmUpAt = now

    if (isAppleMusicConfigured()) {
      void requestApple('/search', {
        term: 'a',
        types: 'songs',
        limit: 1,
      }, true, 3_000).catch(() => {})
    }

    if (!isAmllBreakerOpen()) {
      try {
        const request = httpFetch(`${AMLL_API_BASE}/v1/lyrics/search?musicName=a&page=1&pageSize=1`, {
          headers: {
            Accept: 'application/json',
          },
          timeout: 2_500,
        }) as unknown as { promise?: Promise<unknown> }
        void request?.promise?.catch(() => {})
      } catch {}
    }
  } catch {}
}

const MAX_LYRIC_SOURCE_SEARCH_CACHE = 2
const lyricSourceSearchCache = new Map<string, LyricSearchGroup[]>()
const lyricSourceSearchPromises = new Map<string, Promise<LyricSearchGroup[]>>()

export const clearLyricSourceSearchCache = () => {
  lyricSourceSearchCache.clear()
}

const trimLyricSourceSearchCache = (limit: number) => {
  while (lyricSourceSearchCache.size > limit) {
    const firstKey = lyricSourceSearchCache.keys().next().value
    if (firstKey === undefined) break
    lyricSourceSearchCache.delete(firstKey)
  }
}

onForegroundMemoryTrim(() => {
  trimLyricSourceSearchCache(1)
})

onWindowDeepSleep(() => {
  clearLyricSourceSearchCache()
  clearAppleSongCatalogCache()
})
const lyricSourceListeners = new Map<string, Set<(group: LyricSearchGroup) => void>>()

export const addLyricSourceListener = (key: string, listener: (group: LyricSearchGroup) => void) => {
  let set = lyricSourceListeners.get(key)
  if (!set) {
    set = new Set()
    lyricSourceListeners.set(key, set)
  }
  set.add(listener)
  return () => {
    set?.delete(listener)
    if (set && set.size === 0) {
      lyricSourceListeners.delete(key)
    }
  }
}

const notifyLyricSourceListeners = (key: string, group: LyricSearchGroup) => {
  const set = lyricSourceListeners.get(key)
  if (set) {
    for (const listener of set) {
      try {
        listener(group)
      } catch (err) {
        console.error(err)
      }
    }
  }
}

export const getInFlightLyricSourcePromise = (key: string): Promise<LyricSearchGroup[]> | null => {
  return lyricSourceSearchPromises.get(key) ?? null
}

export const getLyricSearchCacheKey = (info?: { id?: string | null, name?: string, singer?: string } | null): string => {
  if (!info) return ''
  return info.id ? `${info.id}_${info.name ?? ''}_${info.singer ?? ''}` : `${info.name ?? ''}_${info.singer ?? ''}`
}

export const getCachedLyricSourceGroups = (key: string): LyricSearchGroup[] | null => {
  const cached = lyricSourceSearchCache.get(key)
  if (!cached) return null
  lyricSourceSearchCache.delete(key)
  lyricSourceSearchCache.set(key, cached)
  return cached
}

export const setCachedLyricSourceGroups = (key: string, groups: LyricSearchGroup[]) => {
  if (!key) return
  lyricSourceSearchCache.delete(key)
  while (lyricSourceSearchCache.size >= MAX_LYRIC_SOURCE_SEARCH_CACHE) {
    const firstKey = lyricSourceSearchCache.keys().next().value
    if (firstKey === undefined) break
    lyricSourceSearchCache.delete(firstKey)
  }
  lyricSourceSearchCache.set(key, groups)
}

const getMatchScore = (query: LyricSearchQuery, result: LyricSearchResult) => {
  const handle = result.handle as (AmllSongItem & {
    isDirectMatch?: boolean
    musicNames?: string[]
    artistNames?: string[]
    albumNames?: string[]
    attributes?: { contentRating?: unknown }
  }) | undefined

  if (handle?.isDirectMatch) {
    const candidateTitles = [result.name, ...(handle?.musicNames ?? [])].filter(Boolean)
    let nameScore = -1
    for (const title of candidateTitles) {
      const s = getTitleMatchScore(query.name, title)
      if (s > nameScore) nameScore = s
    }
    if (nameScore < 0) return -1
    return 100
  }

  // 1. Title matching: test result.name and all aliases in handle.musicNames
  const candidateTitles = [result.name, ...(handle?.musicNames ?? [])].filter(Boolean)
  let nameScore = -1
  for (const title of candidateTitles) {
    const s = getTitleMatchScore(query.name, title)
    if (s > nameScore) nameScore = s
  }
  if (nameScore < 0) return -1

  // 2. Duration check
  if (query.duration != null && result.duration != null && Math.abs(query.duration - result.duration) > 90) return -1

  // 3. Artist matching
  const querySinger = result.provider == 'apple' ? query.appleSinger ?? query.singer : query.singer
  const artistScore = getArtistMatchScore(querySinger, result.singer, handle?.artistNames ?? [])

  // Strict check: if query has an artist and result has an artist, but they don't match, REJECT!
  if (querySinger.trim() && (result.singer.trim() || handle?.artistNames?.length) && artistScore <= 0) {
    return -1
  }

  let score = nameScore + artistScore

  // 4. Version qualifier check: reject accompaniment/cover results and
  // penalize live/remix/clean variants unless the query itself asks for them.
  const candidateAlbums = [result.album, ...(handle?.albumNames ?? [])].filter(Boolean)
  const candidateQualifierText = normalizeQualifierText([...candidateTitles, ...candidateAlbums].join(' '))
  const queryQualifierText = normalizeQualifierText(`${query.name} ${query.album}`)
  for (const rule of versionQualifierRules) {
    if (!rule.rx.test(candidateQualifierText)) continue
    if (rule.rx.test(queryQualifierText)) continue
    if (rule.reject) return -1
    score += rule.penalty
  }

  // 5. Apple Music clean vs explicit preference.
  if (result.provider == 'apple' && !queryRequestsCleanOrEdited(query)) {
    const contentRating = handle?.attributes?.contentRating
    if (typeof contentRating == 'string') {
      if (contentRating == 'clean') score -= 12
      else if (contentRating == 'explicit') score += 4
    }
  }

  // 6. Album matching: prefer the official album over singles, EPs and compilations.
  const queryAlbum = query.album.trim()
  if (queryAlbum) {
    const queryAlbumNorm = normalizeAlbumForCompare(queryAlbum)
    const queryAlbumRawNorm = normalizeText(queryAlbum)
    const queryIsSingleOrEp = isSingleOrEpAlbum(queryAlbum)
    const queryIsCompilation = isCompilationAlbum(queryAlbum)
    let bestAlbumScore: number | null = null
    for (const candidateAlbum of candidateAlbums) {
      const candidateRawNorm = normalizeText(candidateAlbum)
      const candidateNorm = normalizeAlbumForCompare(candidateAlbum)
      const candidateIsSingleOrEp = isSingleOrEpAlbum(candidateAlbum)
      const candidateIsCompilation = isCompilationAlbum(candidateAlbum)
      let albumScore = 0
      if (
        (Boolean(candidateNorm) && candidateNorm == queryAlbumNorm) ||
        (Boolean(candidateRawNorm) && candidateRawNorm == queryAlbumRawNorm)
      ) {
        albumScore = 26
      } else if (
        !candidateIsSingleOrEp &&
        candidateNorm.length >= 3 &&
        queryAlbumNorm.length >= 3 &&
        (candidateNorm.includes(queryAlbumNorm) || queryAlbumNorm.includes(candidateNorm))
      ) {
        albumScore = 14
      }
      if (candidateIsSingleOrEp && !queryIsSingleOrEp) albumScore -= 16
      if (candidateIsCompilation && !queryIsCompilation) albumScore -= 10
      if (bestAlbumScore == null || albumScore > bestAlbumScore) bestAlbumScore = albumScore
    }
    if (bestAlbumScore != null) score += bestAlbumScore
  } else if (candidateAlbums.length) {
    let bestAlbumScore: number | null = null
    for (const candidateAlbum of candidateAlbums) {
      let albumScore = 0
      if (isSingleOrEpAlbum(candidateAlbum)) albumScore -= 6
      if (isCompilationAlbum(candidateAlbum)) albumScore -= 8
      if (bestAlbumScore == null || albumScore > bestAlbumScore) bestAlbumScore = albumScore
    }
    if (bestAlbumScore != null) score += bestAlbumScore
  }

  // 7. Duration bonus
  if (query.duration != null && result.duration != null) {
    score += 10 - Math.min(10, Math.abs(query.duration - result.duration))
  }

  return score
}

const sortLyricResultsByMatch = (query: LyricSearchQuery, results: LyricSearchResult[]) => {
  if (results.length < 2) return results
  return results
    .map((result, index) => ({
      result,
      index,
      score: getMatchScore(query, result),
    }))
    .sort((a, b) => {
      const aScore = a.score == -1 ? Number.NEGATIVE_INFINITY : a.score
      const bScore = b.score == -1 ? Number.NEGATIVE_INFINITY : b.score
      if (aScore != bScore) return bScore - aScore
      return a.index - b.index
    })
    .map(item => item.result)
}

export const searchLyricProvider = async(provider: SearchableProviderId, query: LyricSearchQuery, options?: LyricProviderFetchOptions) => {
  return providers[provider].search(query, options)
}

export const getLyricFromSearchResult = async(result: LyricSearchResult, options?: LyricProviderFetchOptions) => {
  return providers[result.provider].getLyric(result, options)
}

export const searchAllLyricProvidersStream = async(
  query: LyricSearchQuery,
  onGroupFound?: (group: LyricSearchGroup) => void,
): Promise<LyricSearchGroup[]> => {
  const groups: LyricSearchGroup[] = []
  await Promise.all(searchableProviderIds.map(async provider => {
    try {
      const rawResults = await providers[provider].search(query)
      const results = sortLyricResultsByMatch(query, rawResults)
      const group: LyricSearchGroup = {
        provider,
        label: providerLabels[provider],
        results,
        error: null,
      }
      groups.push(group)
      if (results.length > 0) {
        onGroupFound?.(group)
      }
      return group
    } catch (error) {
      const group: LyricSearchGroup = {
        provider,
        label: providerLabels[provider],
        results: [],
        error: error instanceof Error ? error.message : 'Search failed',
      }
      groups.push(group)
      return group
    }
  }))

  groups.sort((a, b) => {
    const ia = lyricProviderPriority.indexOf(a.provider)
    const ib = lyricProviderPriority.indexOf(b.provider)
    return (ia >= 0 ? ia : 999) - (ib >= 0 ? ib : 999)
  })
  return groups
}

export const searchAllLyricProviders = async(query: LyricSearchQuery): Promise<LyricSearchGroup[]> => {
  return searchAllLyricProvidersStream(query)
}

export const prefetchLyricSources = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem) => {
  const target = 'progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo
  if (!target?.name) return
  const key = getLyricSearchCacheKey(target)
  if (!key || lyricSourceSearchCache.has(key) || lyricSourceSearchPromises.has(key)) return

  const query = getLyricQueryFromMusicInfo(target)
  const promise = searchAllLyricProvidersStream(query, (group) => {
    if (group.results.length > 0) {
      const current = lyricSourceSearchCache.get(key) ?? []
      const updated = [...current.filter(g => g.provider !== group.provider), group].sort((a, b) => {
        const ia = lyricProviderPriority.indexOf(a.provider)
        const ib = lyricProviderPriority.indexOf(b.provider)
        return (ia >= 0 ? ia : 999) - (ib >= 0 ? ib : 999)
      })
      setCachedLyricSourceGroups(key, updated)
      notifyLyricSourceListeners(key, group)
    }
  }).then(groups => {
    const validGroups = groups.filter(g => g.results.length > 0)
    setCachedLyricSourceGroups(key, validGroups)
    return validGroups
  }).catch(() => {
    return []
  }).finally(() => {
    lyricSourceSearchPromises.delete(key)
  })

  lyricSourceSearchPromises.set(key, promise)
}

export const findBestAutomaticLyricResult = (query: LyricSearchQuery, results: LyricSearchResult[]) => {
  let best: LyricSearchResult | null = null
  let bestScore = -1
  for (const result of results) {
    const score = getMatchScore(query, result)
    if (score > bestScore) {
      best = result
      bestScore = score
    }
  }
  return bestScore >= 35 ? best : null
}

export const getSortedLyricCandidates = (query: LyricSearchQuery, results: LyricSearchResult[]): LyricSearchResult[] => {
  const scored = results.map(result => ({
    result,
    score: getMatchScore(query, result),
  })).filter(item => item.score >= 35)

  scored.sort((a, b) => b.score - a.score)
  return scored.map(item => item.result)
}

const fetchCandidateLyric = async(
  providerId: SearchableProviderId,
  query: LyricSearchQuery,
  requestTimeoutMs = 2_000,
  bypassAmllBreaker = false,
): Promise<LX.Music.LyricInfo | null> => {
  if (providerId == 'apple' && !isAppleMusicConfigured()) return null
  const fetchOptions: LyricProviderFetchOptions = {
    automatic: true,
    timeoutMs: requestTimeoutMs,
    bypassAmllBreaker,
  }
  try {
    if (providerId == 'apple' && fetchOptions.automatic) {
      const cachedSong = lookupCachedAppleSong(query)
      if (cachedSong) {
        try {
          const cachedLyric = await getLyricFromSearchResult(cachedSong, fetchOptions)
          if (hasAnyLyric(cachedLyric)) return cachedLyric
        } catch {
          // Cached song id may be stale or have no lyric; fall back to search.
        }
      }
    }

    const isDomesticSdkProvider = providerId != 'apple' && providerId != 'amll'
    const sourceMusicInfo = query.musicInfo
    if (
      isDomesticSdkProvider &&
      sourceMusicInfo &&
      'meta' in sourceMusicInfo &&
      sourceMusicInfo.source === providerId
    ) {
      // Native SDK source: one direct getLyric call beats a search + getLyric waterfall.
      try {
        const directResult = toSearchResult(providerId as MusicProviderId, sourceMusicInfo)
        const directLyric = await getLyricFromSearchResult(directResult, fetchOptions)
        if (hasAnyLyric(directLyric)) return directLyric
      } catch {
        // Fall back to metadata search below.
      }
    }

    const results = await searchLyricProvider(providerId, query, fetchOptions)
    const candidates = getSortedLyricCandidates(query, results)
    if (!candidates.length) return null

    // Try top candidates in order. Non-Apple providers return immediately on
    // the first valid (highest-scored) candidate instead of serializing a
    // second fetch just to borrow a translation. Apple caps at 2 attempts and
    // stops early once word-synced lyrics are found.
    const maxAttempts = 2
    let bestCandidateLyric: LX.Music.LyricInfo | null = null
    let fallbackTransLyric: string | null = null

    for (let i = 0; i < Math.min(candidates.length, maxAttempts); i++) {
      const candidate = candidates[i]
      try {
        const lyricInfo = await getLyricFromSearchResult(candidate, fetchOptions)
        if (!hasAnyLyric(lyricInfo)) continue

        if (!fallbackTransLyric && lyricInfo.tlyric?.trim()) {
          fallbackTransLyric = lyricInfo.tlyric
        }

        if (!bestCandidateLyric || isLyricBetter(lyricInfo, bestCandidateLyric)) {
          bestCandidateLyric = lyricInfo
        }

        if (providerId != 'apple') return bestCandidateLyric

        // Tier 3 (word-synced) is the best Apple can provide; do not serialize
        // more candidate requests just to look for a translation.
        if (getLyricQualityTier(bestCandidateLyric) >= 3) {
          return bestCandidateLyric
        }
      } catch {
        // Fallback to next candidate
      }
    }

    if (appSetting['lyric.autoMatchTranslation'] && bestCandidateLyric && !hasLyricTranslation(bestCandidateLyric) && fallbackTransLyric) {
      let ttml = bestCandidateLyric.ttml
      if (ttml) {
        ttml = injectTlyricIntoTtml(ttml, fallbackTransLyric)
      }
      bestCandidateLyric = {
        ...bestCandidateLyric,
        ttml,
        tlyric: fallbackTransLyric,
      }
    }
    return bestCandidateLyric
  } catch (error) {
    console.warn(`[lyric] ${providerId} failed`, error)
    return null
  }
}

export const hasLyricTranslation = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null) => {
  if (lyricInfo?.tlyric?.trim()) return true
  if (lyricInfo?.ttml && /<translation[\s>]/i.test(lyricInfo.ttml)) return true
  return false
}

export const getLyricQualityTier = (lyricInfo?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null): number => {
  if (!lyricInfo) return 0
  if (hasWordSyncedLyric(lyricInfo)) return 3
  if (hasLineSyncedLyric(lyricInfo)) return 2
  if (hasAnyLyric(lyricInfo)) return 1
  return 0
}

export const getLyricRank = (lyric?: Partial<LX.Music.LyricInfo | LX.Player.LyricInfo> | null): number => {
  if (!lyric || !hasAnyLyric(lyric)) return 0
  const provider = lyric.provider ?? 'legacy'
  const isWord = hasWordSyncedLyric(lyric)
  const isLine = hasLineSyncedLyric(lyric)
  const isTrans = hasLyricTranslation(lyric)

  // Level 0: User imported local file
  if (provider === 'local') return 1000

  // Level 1: AMLL TTML DB
  if (provider === 'amll') {
    if (isWord) return isTrans ? 960 : 950
    return isTrans ? 910 : 900
  }

  // Level 2: Apple Music word synced (regardless of translation, higher than any domestic source)
  if (provider === 'apple' && isWord) {
    return isTrans ? 810 : 800
  }

  // Domestic mainstream (tx = QQ Music, wy = NetEase Cloud Music)
  if (provider === 'tx' || provider === 'wy') {
    const subPriority = provider === 'tx' ? 4 : 0
    // Level 3: QQ / NetEase word synced with translation
    if (isWord && isTrans) return 700 + subPriority
    // Level 5: QQ / NetEase word synced without translation
    if (isWord && !isTrans) return 500 + subPriority
    // Level 6: QQ / NetEase line synced with translation (beats AM untranslated line)
    if (isLine && isTrans) return 400 + subPriority
    // Level 8: QQ / NetEase line synced without translation
    if (isLine && !isTrans) return 200 + subPriority
  }

  // Apple Music line synced
  if (provider === 'apple' && isLine) {
    // Level 4: Apple Music line synced with translation (beats QQ untranslated word)
    if (isTrans) return 600
    // Level 7: Apple Music line synced without translation (beats domestic untranslated line)
    return 300
  }

  // Level 9: Secondary domestic providers (kg, kw, mg)
  const secIndex = ['kg', 'kw', 'mg'].indexOf(provider)
  const secSub = secIndex >= 0 ? 3 - secIndex : 0
  if (isWord) {
    return (isTrans ? 180 : 150) + secSub
  }
  if (isLine) {
    return (isTrans ? 140 : 120) + secSub
  }

  // Level 10: Untimed lyrics
  return 50
}

export const isLyricBetter = (incoming: LX.Music.LyricInfo, cached: LX.Music.LyricInfo | LX.Player.LyricInfo): boolean => {
  return getLyricRank(incoming) > getLyricRank(cached)
}

// When the first valid lyric has no translation, briefly wait for the rest of
// the concurrent stage candidates so we can borrow a translation before the
// single final commit instead of emitting twice.
const BACKGROUND_TRANSLATION_WAIT_MS = 800
const INTERACTIVE_TRANSLATION_WAIT_CAP_MS = 150

export interface AutomaticLyricOptions {
  /** Interactive budget from call start; omit for background prefetch. */
  interactiveDeadlineMs?: number
  /** Extra grace budget when only line-synced lyrics are ready while amll/apple are still pending. */
  wordSyncGraceDeadlineMs?: number
  requestTimeoutMs?: number
  /** Late higher-priority results are cache-only; never update current UI. */
  onLateHigherPriorityLyric?: (lyric: LX.Music.LyricInfo) => void
  /** Manual refresh bypasses the AMLL circuit breaker. */
  bypassAmllBreaker?: boolean
}

export const getAutomaticLyric = async(
  query: LyricSearchQuery,
  providersToTry: SearchableProviderId[],
  options: AutomaticLyricOptions = {},
): Promise<LX.Music.LyricInfo | null> => {
  const orderedProviders = Array.from(new Set(providersToTry))
    .filter(providerId => providerId != 'apple' || isAppleMusicConfigured())
    .sort((a, b) => {
      const ia = lyricProviderPriority.indexOf(a)
      const ib = lyricProviderPriority.indexOf(b)
      return (ia >= 0 ? ia : 999) - (ib >= 0 ? ib : 999)
    })

  if (!orderedProviders.length) return null

  const requestTimeoutMs = options.requestTimeoutMs ?? 2_000
  const bypassAmllBreaker = options.bypassAmllBreaker ?? false
  const startedAt = Date.now()
  const deadlineAt = options.interactiveDeadlineMs != null
    ? startedAt + Math.max(0, options.interactiveDeadlineMs)
    : null
  const graceDeadlineAt = options.interactiveDeadlineMs != null && options.wordSyncGraceDeadlineMs != null
    ? startedAt + Math.max(0, options.wordSyncGraceDeadlineMs)
    : null

  const candidateMap = new Map<SearchableProviderId, LX.Music.LyricInfo>()
  const pendingMap = new Map<SearchableProviderId, Promise<void>>()
  const settledProviders = new Set<SearchableProviderId>()

  const startProvider = (providerId: SearchableProviderId) => {
    if (pendingMap.has(providerId)) return
    const pending = fetchCandidateLyric(providerId, query, requestTimeoutMs, bypassAmllBreaker).then(lyric => {
      if (lyric && hasAnyLyric(lyric)) candidateMap.set(providerId, lyric)
    }).catch(() => {}).finally(() => {
      settledProviders.add(providerId)
    })
    pendingMap.set(providerId, pending)
  }

  const tryBorrowTranslation = (target: LX.Music.LyricInfo): LX.Music.LyricInfo => {
    if (!appSetting['lyric.autoMatchTranslation']) return target
    if (hasLyricTranslation(target)) return target
    for (const pId of orderedProviders) {
      const other = candidateMap.get(pId)
      if (!other) continue
      const trans = getTranslationFromLyric(other)
      if (trans) {
        let ttml = target.ttml
        if (ttml) {
          if (other.ttml && /<translation[\s>]/i.test(other.ttml)) {
            ttml = buildMergedTtmlAndTlyric(ttml, other.ttml).mergedTtml
          } else {
            ttml = injectTlyricIntoTtml(ttml, trans)
          }
        }
        return {
          ...target,
          ttml,
          tlyric: trans,
        }
      }
    }
    return target
  }

  const waitForPending = async(pending: Array<Promise<void>>, waitMs: number) => {
    if (!pending.length || waitMs <= 0) return
    let timer: ReturnType<typeof setTimeout> | null = null
    try {
      await Promise.race([
        Promise.all(pending),
        new Promise<void>(resolve => {
          timer = setTimeout(resolve, waitMs)
        }),
      ])
    } finally {
      if (timer) clearTimeout(timer)
    }
  }

  const finalize = async(target: LX.Music.LyricInfo, stageProviders: SearchableProviderId[]) => {
    if (!appSetting['lyric.autoMatchTranslation'] || hasLyricTranslation(target)) return target
    let hasCandidateTranslation = false
    for (const providerId of orderedProviders) {
      const other = candidateMap.get(providerId)
      if (other && getTranslationFromLyric(other)) {
        hasCandidateTranslation = true
        break
      }
    }
    if (!hasCandidateTranslation) {
      const pending: Array<Promise<void>> = []
      for (const providerId of stageProviders) {
        const promise = pendingMap.get(providerId)
        if (promise) pending.push(promise)
      }
      const waitMs = deadlineAt == null
        ? BACKGROUND_TRANSLATION_WAIT_MS
        : Math.min(INTERACTIVE_TRANSLATION_WAIT_CAP_MS, Math.max(0, deadlineAt - Date.now()))
      if (pending.length && waitMs > 0) await waitForPending(pending, waitMs)
    }
    return tryBorrowTranslation(target)
  }

  const awaitPendingUntilDeadline = async(
    pending: Promise<void>,
    deadline: number | null,
  ): Promise<'resolved' | 'deadline'> => {
    if (deadline == null) {
      await pending
      return 'resolved'
    }
    const remaining = deadline - Date.now()
    if (remaining <= 0) return 'deadline'
    let timer: ReturnType<typeof setTimeout> | null = null
    try {
      return await Promise.race([
        pending.then(() => 'resolved' as const),
        new Promise<'deadline'>(resolve => {
          timer = setTimeout(() => {
            resolve('deadline')
          }, remaining)
        }),
      ])
    } finally {
      if (timer) clearTimeout(timer)
    }
  }

  const waitForFirstValid = async(
    stageProviders: SearchableProviderId[],
  ): Promise<{ provider: SearchableProviderId, lyric: LX.Music.LyricInfo } | null> => {
    return new Promise(resolve => {
      let remaining = 0
      let settled = false
      const settle = (value: { provider: SearchableProviderId, lyric: LX.Music.LyricInfo } | null) => {
        if (settled) return
        settled = true
        resolve(value)
      }
      for (const providerId of stageProviders) {
        const pending = pendingMap.get(providerId)
        if (!pending) continue
        remaining++
        void pending.then(() => {
          if (settled) return
          const lyric = candidateMap.get(providerId)
          if (lyric && hasAnyLyric(lyric)) {
            settle({ provider: providerId, lyric })
            return
          }
          remaining--
          if (remaining <= 0) settle(null)
        })
      }
      if (remaining === 0) settle(null)
    })
  }

  const waitForGraceProviders = async(
    graceProviders: SearchableProviderId[],
    graceDeadline: number,
  ): Promise<{ provider: SearchableProviderId, lyric: LX.Music.LyricInfo } | null> => {
    if (!graceProviders.length) return null
    const remainingMs = graceDeadline - Date.now()
    if (remainingMs <= 0) return null
    return new Promise(resolve => {
      let settled = false
      let remaining = 0
      let timer: ReturnType<typeof setTimeout> | null = null
      const finish = (value: { provider: SearchableProviderId, lyric: LX.Music.LyricInfo } | null) => {
        if (settled) return
        settled = true
        if (timer) clearTimeout(timer)
        resolve(value)
      }
      for (const providerId of graceProviders) {
        const pending = pendingMap.get(providerId)
        if (!pending) continue
        remaining++
        void pending.then(() => {
          if (settled) return
          const lyric = candidateMap.get(providerId)
          if (lyric && hasAnyLyric(lyric)) {
            finish({ provider: providerId, lyric })
            return
          }
          remaining--
          if (remaining <= 0) finish(null)
        })
      }
      if (settled) return
      if (remaining === 0) {
        finish(null)
        return
      }
      timer = setTimeout(() => {
        finish(null)
      }, Math.max(0, graceDeadline - Date.now()))
    })
  }

  const watchLateHigherPriorityLyrics = (
    selectedProvider: SearchableProviderId,
    stageProviders: SearchableProviderId[],
  ) => {
    const callback = options.onLateHigherPriorityLyric
    if (!callback) return
    const selectedOrder = lyricProviderPriority.indexOf(selectedProvider)
    if (selectedOrder < 0) return
    for (const providerId of stageProviders) {
      const order = lyricProviderPriority.indexOf(providerId)
      if (order < 0 || order >= selectedOrder) continue
      if (candidateMap.has(providerId)) continue
      const pending = pendingMap.get(providerId)
      if (!pending) continue
      void pending.then(() => {
        const lyric = candidateMap.get(providerId)
        if (!lyric || !hasAnyLyric(lyric)) return
        try {
          callback(lyric)
        } catch (error) {
          console.warn('[lyric] late higher priority lyric callback failed', error)
        }
      })
    }
  }

  // Concurrent fetching inside each stage, but selection always follows
  // lyricProviderPriority order. The single returned result is committed once;
  // higher-priority sources that finish after the deadline only notify the
  // silent cache callback and never overwrite the current UI.
  const nativeSource = query.musicInfo?.source as SearchableProviderId | undefined
  const primarySet = new Set<SearchableProviderId>(['amll', 'apple', 'tx', 'wy'])
  if (nativeSource && searchableProviderIds.includes(nativeSource)) {
    primarySet.add(nativeSource)
  }

  const stage1Providers = orderedProviders.filter(providerId => primarySet.has(providerId))
  const stage2Providers = orderedProviders.filter(providerId => !primarySet.has(providerId))

  if (stage1Providers.length) {
    for (const providerId of stage1Providers) startProvider(providerId)

    let selectedLyric: LX.Music.LyricInfo | null = null
    let selectedProvider: SearchableProviderId | null = null
    let timedOut = false

    for (const providerId of stage1Providers) {
      if (deadlineAt != null && Date.now() >= deadlineAt) {
        timedOut = true
        break
      }
      const pending = pendingMap.get(providerId)
      if (!pending) continue
      const status = await awaitPendingUntilDeadline(pending, deadlineAt)
      if (status === 'deadline') {
        timedOut = true
        break
      }
      const lyric = candidateMap.get(providerId)
      if (lyric && hasAnyLyric(lyric)) {
        selectedLyric = lyric
        selectedProvider = providerId
        break
      }
    }

    if (selectedLyric && selectedProvider) {
      return finalize(selectedLyric, stage1Providers)
    }

    if (timedOut) {
      // Deadline reached: immediately use the best ready stage-1 candidate.
      for (const providerId of stage1Providers) {
        const lyric = candidateMap.get(providerId)
        if (lyric && hasAnyLyric(lyric)) {
          selectedLyric = lyric
          selectedProvider = providerId
          break
        }
      }
      if (selectedLyric && selectedProvider) {
        const bestReadyLyric = selectedLyric
        const bestReadyProvider = selectedProvider
        let graceProviders: SearchableProviderId[] = []
        if (
          getLyricQualityTier(bestReadyLyric) <= 2 &&
          graceDeadlineAt != null &&
          deadlineAt != null &&
          graceDeadlineAt > deadlineAt
        ) {
          const bestOrder = lyricProviderPriority.indexOf(bestReadyProvider)
          graceProviders = stage1Providers.filter(providerId => {
            if (providerId != 'amll' && providerId != 'apple') return false
            const order = lyricProviderPriority.indexOf(providerId)
            if (order < 0 || (bestOrder >= 0 && order >= bestOrder)) return false
            return pendingMap.has(providerId) && !settledProviders.has(providerId)
          })
        }
        if (graceProviders.length && graceDeadlineAt != null) {
          const graceResult = await waitForGraceProviders(graceProviders, graceDeadlineAt)
          if (graceResult) {
            watchLateHigherPriorityLyrics(graceResult.provider, stage1Providers)
            return finalize(graceResult.lyric, stage1Providers)
          }
        }
        watchLateHigherPriorityLyrics(bestReadyProvider, stage1Providers)
        return finalize(bestReadyLyric, stage1Providers)
      }

      // Nothing returned before the deadline: wait for the first valid stage-1
      // source (single return, no empty error) and never overwrite it later.
      const firstValid = await waitForFirstValid(stage1Providers)
      if (firstValid) {
        watchLateHigherPriorityLyrics(firstValid.provider, stage1Providers)
        return finalize(firstValid.lyric, stage1Providers)
      }
    }
  }

  // Only start stage 2 after all stage-1 sources finished without a lyric.
  if (!stage2Providers.length) return null
  for (const providerId of stage2Providers) startProvider(providerId)
  for (const providerId of stage2Providers) {
    const pending = pendingMap.get(providerId)
    if (pending) await pending
    const lyric = candidateMap.get(providerId)
    if (lyric && hasAnyLyric(lyric)) return finalize(lyric, stage2Providers)
  }
  return null
}

export const parseImportedLyric = (text: string): LX.Music.LyricInfo => {
  const content = text.replace(/^\uFEFF/, '').trim()
  if (/<tt(?:\s|>)/i.test(content)) {
    return {
      lyric: '',
      ttml: content,
      provider: 'local',
    }
  }
  if (!timedLrcRx.test(content)) throw new Error('The selected file is not a timed lyric')
  if (wordTimingTestRx.test(content)) {
    wordTimingRx.lastIndex = 0
    return {
      lyric: content.replace(wordTimingRx, ''),
      lxlyric: content,
      provider: 'local',
    }
  }
  return {
    lyric: content,
    provider: 'local',
  }
}

export const getLyricQueryFromMusicInfo = (musicInfo: LX.Music.MusicInfo): LyricSearchQuery => ({
  name: musicInfo.name,
  singer: musicInfo.singer,
  appleSinger: getLyricArtistMapping(musicInfo) || musicInfo.singer,
  album: musicInfo.meta.albumName ?? '',
  duration: parseDuration(musicInfo.interval),
  musicInfo,
})
