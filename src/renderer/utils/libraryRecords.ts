import { getPicPath } from '@renderer/core/music'
import { resolveCoverTone, type CoverTone } from '@renderer/utils/coverTone'
import { LruCache } from '@renderer/utils/lruCache'

export type LibraryViewMode = 'list' | 'shelf' | 'coverflow'

export interface PlaylistOption {
  id: string
  name: string
}

export type LibraryRecordSortMode = 'order' | 'title' | 'artist' | 'count'

export interface LibraryRecordTrackItem {
  musicInfo: LX.Music.MusicInfo
  listIndex: number
}

export interface LibraryRecordGroup {
  key: string
  title: string
  artist: string
  albumId: string | null
  source: LX.Source
  songCount?: number | null
  firstIndex: number
  orderIndex: number
  yearLabel: string | null
  leadTrack: LX.Music.MusicInfo
  tracks: LibraryRecordTrackItem[]
}

export interface RecordPalette {
  bg: string
  fg: string
  muted: string
}

const FALLBACK_SPINES: readonly RecordPalette[] = [
  { bg: '#25252b', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.68)' },
  { bg: '#2e2436', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.7)' },
  { bg: '#1e2c3a', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.7)' },
  { bg: '#382229', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.72)' },
  { bg: '#1e312b', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.7)' },
  { bg: '#372b20', fg: '#f7f7f8', muted: 'rgba(247, 247, 248, 0.7)' },
  { bg: '#dcd9e2', fg: '#111115', muted: 'rgba(17, 17, 21, 0.65)' },
  { bg: '#d4e2ea', fg: '#111115', muted: 'rgba(17, 17, 21, 0.65)' },
]

const picUrlCache = new LruCache<string, string>(1600)
const picInFlight = new Map<string, Promise<string>>()
const PIC_CONCURRENCY = 8
let activePicTasks = 0
const picWaitQueue: Array<() => void> = []

async function withPicSlot<T>(task: () => Promise<T>): Promise<T> {
  if (activePicTasks < PIC_CONCURRENCY) {
    activePicTasks++
  } else {
    await new Promise<void>(resolve => {
      picWaitQueue.push(resolve)
    })
  }
  try {
    return await task()
  } finally {
    const next = picWaitQueue.shift()
    if (next) next()
    else activePicTasks--
  }
}

function hashString(input: string): number {
  let hash = 2166136261
  for (let i = 0; i < input.length; i++) {
    hash ^= input.charCodeAt(i)
    hash = Math.imul(hash, 16777619)
  }
  return hash >>> 0
}

function extractYearHint(text: string): string | null {
  const match = /\b(19[5-9]\d|20[0-3]\d)\b/.exec(text)
  return match ? match[1] : null
}

/**
 * Group playlist tracks into album/record showcase entries while keeping each
 * record's original playlist index for instant native playback.
 */
export function buildLibraryRecordGroups(list: LX.Music.MusicInfo[]): LibraryRecordGroup[] {
  const map = new Map<string, LibraryRecordGroup>()
  const groups: LibraryRecordGroup[] = []

  for (let i = 0; i < list.length; i++) {
    const track = list[i]
    const meta = track.meta as Partial<LX.Music.MusicInfoMeta_online>
    const rawAlbumName = (meta?.albumName ?? '').trim()
    const rawAlbumId = meta?.albumId != null && String(meta.albumId).trim() !== '' && String(meta.albumId) !== '0'
      ? String(meta.albumId)
      : null
    const groupKey = rawAlbumName
      ? `${track.source}::album::${rawAlbumId ?? rawAlbumName.toLowerCase()}`
      : `${track.source}::single::${track.id}`

    let existing = map.get(groupKey)
    if (!existing) {
      const title = rawAlbumName || track.name
      existing = {
        key: groupKey,
        title,
        artist: track.singer || 'Unknown Artist',
        albumId: rawAlbumId,
        source: track.source,
        firstIndex: i,
        orderIndex: groups.length,
        yearLabel: extractYearHint(`${title} ${track.name}`),
        leadTrack: track,
        tracks: [],
      }
      map.set(groupKey, existing)
      groups.push(existing)
    } else if (!existing.leadTrack.meta?.picUrl && track.meta?.picUrl) {
      // Prefer a track that already carries cover metadata as the showcase lead.
      existing.leadTrack = track
    }

    existing.tracks.push({ musicInfo: track, listIndex: i })
  }

  return groups
}

/**
 * Sort record groups according to the chosen library presentation order.
 */
export function sortLibraryRecordGroups(
  groups: LibraryRecordGroup[],
  mode: LibraryRecordSortMode,
): LibraryRecordGroup[] {
  const copy = [...groups]
  switch (mode) {
    case 'title':
      return copy.sort((a, b) => a.title.localeCompare(b.title))
    case 'artist':
      return copy.sort((a, b) => a.artist.localeCompare(b.artist) || a.title.localeCompare(b.title))
    case 'count':
      return copy.sort((a, b) => b.tracks.length - a.tracks.length || a.orderIndex - b.orderIndex)
    case 'order':
    default:
      return copy.sort((a, b) => a.orderIndex - b.orderIndex)
  }
}

export function getFallbackSpinePalette(seed: string): RecordPalette {
  const index = hashString(seed) % FALLBACK_SPINES.length
  return FALLBACK_SPINES[index]
}

export function toneToRecordPalette(tone: CoverTone | undefined, fallbackSeed: string): RecordPalette {
  if (!tone?.sourceUrl) return getFallbackSpinePalette(fallbackSeed)
  return {
    bg: tone.card,
    fg: tone.onCard,
    muted: tone.cardMuted,
  }
}

export function getCachedTrackPicUrl(track: LX.Music.MusicInfo): string {
  const direct = (track.meta?.picUrl ?? '').trim()
  if (direct) return direct
  return picUrlCache.get(track.id) ?? ''
}

/**
 * Lazily resolve a track cover URL with concurrency throttling and LRU caching
 * so scrubbing large record shelves never floods source providers.
 */
export async function resolveTrackPicUrl(
  track: LX.Music.MusicInfo,
  listId?: string | null,
): Promise<string> {
  const direct = (track.meta?.picUrl ?? '').trim()
  if (direct) {
    picUrlCache.set(track.id, direct)
    return direct
  }

  const cached = picUrlCache.get(track.id)
  if (cached !== undefined) return cached

  const inflight = picInFlight.get(track.id)
  if (inflight) return inflight

  const req = withPicSlot(async() => {
    try {
      const url = (await getPicPath({ musicInfo: track, listId, isRefresh: false }))?.trim() ?? ''
      if (url) picUrlCache.set(track.id, url)
      return url
    } catch {
      return ''
    } finally {
      picInFlight.delete(track.id)
    }
  })

  picInFlight.set(track.id, req)
  return req
}

export async function resolveRecordTone(
  track: LX.Music.MusicInfo,
  listId?: string | null,
): Promise<{ url: string, tone: CoverTone | null }> {
  const url = await resolveTrackPicUrl(track, listId)
  if (!url) return { url: '', tone: null }
  const tone = await resolveCoverTone(url)
  return { url, tone }
}
