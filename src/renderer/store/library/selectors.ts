import {
  makeArtistAvatarCacheKey,
  makeLibraryAlbumId,
  makeLibraryArtistId,
} from './state'

const normalizeName = (name: string) => name.trim().toLowerCase()

const YEAR_REGEXP = /\b(19\d{2}|20\d{2})\b/

/**
 * 从发行时间（优先）或专辑名里提取年份标签，取不到返回 null。
 */
export const extractYearLabel = (publishTime?: string | null, albumName?: string | null): string | null => {
  for (const text of [publishTime, albumName]) {
    if (!text) continue
    const match = YEAR_REGEXP.exec(text)
    if (match) return match[1]
  }
  return null
}

const getTrackAlbumId = (track: LX.Music.MusicInfo): string | null => {
  const raw = (track.meta as { albumId?: string | number | null } | undefined)?.albumId
  if (raw == null) return null
  const value = String(raw).trim()
  if (!value || value === '0') return null
  return value
}

const pickLeadTrack = (tracks: LX.Music.MusicInfo[]): LX.Music.MusicInfo | null => {
  if (!tracks.length) return null
  return tracks.find(track => (track.meta?.picUrl ?? '').trim()) ?? tracks[0]
}

const getTrackAddedAt = (track: LX.Music.MusicInfo): number => {
  return typeof track.addedAt === 'number' && Number.isFinite(track.addedAt) ? track.addedAt : 0
}

/**
 * 混合专辑选择器：显式收藏的专辑 + 收藏歌曲派生出的专辑。
 *
 * - 已收藏专辑保留其完整元数据（封面、发行时间、歌曲数、艺人），
 *   同时把收藏歌曲归并进同一张专辑的 tracks。
 * - 收藏歌曲里没有显式专辑信息的（albumName 为空）会被跳过，避免派生出空名专辑。
 * - 匹配时优先 `source + albumId`，找不到再退回 `source + normalizedName`。
 */
export const buildResolvedLibraryAlbums = (
  savedAlbums: LX.Library.AlbumInfo[],
  loveTracks: LX.Music.MusicInfo[],
): LX.Library.ResolvedLibraryAlbum[] => {
  const byIdKey = new Map<string, LX.Library.ResolvedLibraryAlbum>()
  const byNameKey = new Map<string, LX.Library.ResolvedLibraryAlbum>()
  const savedList: LX.Library.ResolvedLibraryAlbum[] = []
  const derivedList: LX.Library.ResolvedLibraryAlbum[] = []

  const albumIdKey = (source: LX.Source, albumId: string) => `${source}::id::${albumId}`
  const albumNameKey = (source: LX.Source, albumName: string) => `${source}::name::${normalizeName(albumName)}`

  const registerEntry = (entry: LX.Library.ResolvedLibraryAlbum) => {
    if (entry.albumId && entry.albumId !== '0') byIdKey.set(albumIdKey(entry.source, entry.albumId), entry)
    if (entry.name) {
      const key = albumNameKey(entry.source, entry.name)
      if (!byNameKey.has(key)) byNameKey.set(key, entry)
    }
  }

  const findEntry = (source: LX.Source, albumId: string | null, albumName: string) => {
    const nameKey = albumNameKey(source, albumName)
    if (albumId) {
      const found = byIdKey.get(albumIdKey(source, albumId))
      if (found) return found
      const foundByName = byNameKey.get(nameKey)
      if (foundByName) return foundByName
    } else {
      const foundByName = byNameKey.get(nameKey)
      if (foundByName) return foundByName
    }
    return undefined
  }

  for (const album of savedAlbums) {
    const entry: LX.Library.ResolvedLibraryAlbum = {
      ...album,
      isSaved: true,
      tracks: [],
      leadTrack: null,
      yearLabel: extractYearLabel(album.publishTime, album.name),
    }
    savedList.push(entry)
    registerEntry(entry)
  }

  for (const track of loveTracks) {
    const albumName = (track.meta?.albumName ?? '').trim()
    // 没有专辑名的歌曲不参与专辑派生
    if (!albumName) continue
    const albumId = getTrackAlbumId(track)
    let entry = findEntry(track.source, albumId, albumName)
    if (!entry) {
      const derived: LX.Library.ResolvedLibraryAlbum = {
        id: makeLibraryAlbumId(track.source, albumId ?? `name:${normalizeName(albumName)}`),
        source: track.source,
        albumId: albumId ?? '',
        name: albumName,
        artist: track.singer || '',
        artistId: null,
        picUrl: null,
        publishTime: null,
        songCount: null,
        addedAt: 0,
        isSaved: false,
        tracks: [],
        leadTrack: null,
        yearLabel: extractYearLabel(null, albumName),
      }
      entry = derived
      derivedList.push(entry)
      registerEntry(entry)
    }

    entry.tracks.push(track)
    const addedAt = getTrackAddedAt(track)
    if (!entry.isSaved && addedAt > entry.addedAt) entry.addedAt = addedAt
    const picUrl = (track.meta?.picUrl ?? '').trim()
    if (!(entry.picUrl ?? '').trim() && picUrl) entry.picUrl = picUrl
    if (!entry.artist && track.singer) entry.artist = track.singer
  }

  for (const entry of [...savedList, ...derivedList]) {
    entry.leadTrack = pickLeadTrack(entry.tracks)
    if (entry.isSaved && (entry.picUrl ?? '').trim() === '') {
      const leadPic = (entry.leadTrack?.meta?.picUrl ?? '').trim()
      if (leadPic) entry.picUrl = leadPic
    }
  }

  const sortedSaved = [...savedList].sort((a, b) => b.addedAt - a.addedAt)
  const sortedDerived = derivedList.sort((a, b) => b.addedAt - a.addedAt || a.name.localeCompare(b.name))
  return [...sortedSaved, ...sortedDerived]
}

// 与 src/renderer/utils/useSingerLink.ts 的 splitSingers 保持一致：
// 各源 SDK 都通过 formatSingerName 以「、」拼接多个歌手名。
const SINGER_SEPARATOR = '、'

/**
 * 把「周杰伦、费玉清」拆成单个歌手名，并按规范化后的名字去重。
 */
export const splitArtistNames = (singer?: string | null): string[] => {
  if (!singer) return []
  const seen = new Set<string>()
  const names: string[] = []
  for (const part of singer.split(SINGER_SEPARATOR)) {
    const name = part.trim()
    if (!name) continue
    const key = normalizeName(name)
    if (seen.has(key)) continue
    seen.add(key)
    names.push(name)
  }
  return names
}

/**
 * 混合艺人选择器：显式收藏的艺人 + 从收藏歌曲/已解析专辑派生出的艺人。
 *
 * - 以 `(source, normalizedName)` 归并显式收藏与派生数据。
 * - avatarUrl 优先级：显式实体 -> 头像缓存 -> null。
 * - fallbackCoverUrl 使用歌曲封面或所属专辑封面，让 UI 在头像解析完成前也有图可显示。
 */
export const buildResolvedLibraryArtists = (
  savedArtists: LX.Library.ArtistInfo[],
  resolvedAlbums: LX.Library.ResolvedLibraryAlbum[],
  loveTracks: LX.Music.MusicInfo[],
  avatarCache: Record<string, LX.Library.ArtistAvatarCacheEntry>,
): LX.Library.ResolvedLibraryArtist[] => {
  const map = new Map<string, LX.Library.ResolvedLibraryArtist>()
  const list: LX.Library.ResolvedLibraryArtist[] = []
  const albumCoverByKey = new Map<string, string>()

  const artistKey = (source: LX.Source, name: string) => `${source}::${normalizeName(name)}`

  const ensureDerivedArtist = (source: LX.Source, name: string, addedAt: number): LX.Library.ResolvedLibraryArtist | null => {
    const trimmed = name.trim()
    if (!trimmed) return null
    const key = artistKey(source, trimmed)
    let artist = map.get(key)
    if (artist) return artist
    const cacheKey = makeArtistAvatarCacheKey(source, trimmed)
    const cached = avatarCache[cacheKey]
    const singerId = cached?.singerId ?? null
    artist = {
      id: makeLibraryArtistId(source, singerId ?? normalizeName(trimmed)),
      source,
      singerId,
      name: trimmed,
      avatarUrl: (cached?.avatarUrl ?? '').trim() || null,
      fallbackCoverUrl: null,
      isSaved: false,
      trackCount: 0,
      albumCount: 0,
      weight: 1,
      addedAt,
      leadTrack: null,
    }
    map.set(key, artist)
    list.push(artist)
    return artist
  }

  for (const saved of savedArtists) {
    const name = saved.name?.trim() ?? ''
    if (!name) continue
    const key = artistKey(saved.source, name)
    if (map.has(key)) {
      const existing = map.get(key)!
      existing.isSaved = true
      existing.id = saved.id || existing.id
      existing.avatarUrl = (saved.avatarUrl ?? '').trim() || existing.avatarUrl
      existing.singerId = saved.singerId ?? existing.singerId ?? null
      continue
    }
    const cacheKey = makeArtistAvatarCacheKey(saved.source, name)
    const cached = avatarCache[cacheKey]
    const singerId = saved.singerId ?? cached?.singerId ?? null
    const artist: LX.Library.ResolvedLibraryArtist = {
      id: saved.id || makeLibraryArtistId(saved.source, singerId ?? normalizeName(name)),
      source: saved.source,
      singerId,
      name,
      avatarUrl: (saved.avatarUrl ?? '').trim() || (cached?.avatarUrl ?? '').trim() || null,
      fallbackCoverUrl: null,
      isSaved: true,
      trackCount: 0,
      albumCount: 0,
      weight: 1,
      addedAt: typeof saved.addedAt === 'number' && Number.isFinite(saved.addedAt) ? saved.addedAt : 0,
      leadTrack: null,
    }
    map.set(key, artist)
    list.push(artist)
  }

  for (const track of loveTracks) {
    const names = splitArtistNames(track.singer)
    if (!names.length) continue
    const addedAt = getTrackAddedAt(track)
    for (const name of names) {
      const artist = ensureDerivedArtist(track.source, name, addedAt)
      if (!artist) continue
      artist.trackCount++
      if (!artist.isSaved && addedAt > artist.addedAt) artist.addedAt = addedAt
      if (!artist.leadTrack) {
        artist.leadTrack = track
      } else if (
        (artist.leadTrack.meta?.picUrl ?? '').trim() === '' &&
        (track.meta?.picUrl ?? '').trim() !== ''
      ) {
        artist.leadTrack = track
      }
    }
  }

  for (const album of resolvedAlbums) {
    const names = splitArtistNames(album.artist)
    if (!names.length) continue
    const albumPic = (album.picUrl ?? '').trim()
    for (const name of names) {
      const artist = ensureDerivedArtist(album.source, name, album.addedAt || 0)
      if (!artist) continue
      artist.albumCount++
      if (albumPic) {
        const key = artistKey(album.source, name)
        if (!albumCoverByKey.has(key)) albumCoverByKey.set(key, albumPic)
      }
      if (!artist.leadTrack) {
        const lead = album.leadTrack ?? album.tracks[0] ?? null
        if (lead) artist.leadTrack = lead
      }
    }
  }

  const resolved = list.map(artist => {
    const cacheKey = makeArtistAvatarCacheKey(artist.source, artist.name)
    const cached = avatarCache[cacheKey]
    const key = artistKey(artist.source, artist.name)
    const leadPic = (artist.leadTrack?.meta?.picUrl ?? '').trim()
    const albumCover = albumCoverByKey.get(key)
    const fallbackCoverUrl = leadPic.length ? leadPic : (albumCover ?? null)
    const cachedAvatar = (cached?.avatarUrl ?? '').trim()
    return {
      ...artist,
      singerId: artist.singerId ?? cached?.singerId ?? null,
      avatarUrl: artist.avatarUrl ? artist.avatarUrl : (cachedAvatar.length ? cachedAvatar : null),
      fallbackCoverUrl,
      weight: artist.trackCount > 0 ? artist.trackCount : Math.max(artist.albumCount, 1),
    }
  })

  resolved.sort((a, b) => {
    if (a.isSaved !== b.isSaved) return a.isSaved ? -1 : 1
    if (b.weight !== a.weight) return b.weight - a.weight
    if (b.addedAt !== a.addedAt) return b.addedAt - a.addedAt
    return a.name.localeCompare(b.name)
  })

  return resolved
}

export type LibraryPlaylistFilterTab = 'all' | 'created' | 'collected'

export const getPlaylistKind = (list: LX.List.UserListInfo): 'created' | 'collected' => {
  return list.kind ?? (list.sourceListId ? 'collected' : 'created')
}

/**
 * 按「全部 / 创建 / 收藏」筛选歌单。旧数据没有 kind 时按 sourceListId 推断。
 */
export const filterUserPlaylists = (
  userLists: LX.List.UserListInfo[],
  tab: LibraryPlaylistFilterTab = 'all',
): LX.List.UserListInfo[] => {
  if (tab === 'all') return userLists
  return userLists.filter(list => getPlaylistKind(list) === tab)
}
