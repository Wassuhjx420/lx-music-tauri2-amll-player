import { toRaw } from '@common/utils/vueTools'
import { rendererInvoke, rendererOff, rendererOn } from '@common/rendererIpc'
import { LIBRARY_EVENT_NAME } from '@common/ipcNames'
import {
  savedAlbums,
  savedArtists,
  artistAvatarCache,
  libraryInitialized,
  libraryRevision,
  makeLibraryAlbumId,
  makeLibraryArtistId,
} from './state'
import { normalizeSongCount } from './selectors'

const normalizeName = (name: string) => name.trim().toLowerCase()

interface AlbumInput {
  id?: string
  source?: LX.Source
  albumId?: string | number | null
  name?: string
  artist?: string
  artistId?: string | null
  picUrl?: string | null
  publishTime?: string | null
  songCount?: number | string | null
  addedAt?: number | string | null
}

interface ArtistInput {
  id?: string
  source?: LX.Source
  singerId?: string | number | null
  name?: string
  avatarUrl?: string | null
  addedAt?: number | string | null
}

const normalizeAlbum = (raw: AlbumInput | null | undefined): LX.Library.AlbumInfo | null => {
  if (!raw || typeof raw !== 'object') return null
  const source = raw.source
  if (!source) return null
  const albumId = raw.albumId != null ? String(raw.albumId) : ''
  const name = typeof raw.name === 'string' ? raw.name : ''
  if (!albumId && !name) return null
  const id = (typeof raw.id === 'string' && raw.id) || makeLibraryAlbumId(source, albumId || `name:${normalizeName(name)}`)
  const addedAt = raw.addedAt == null ? NaN : Number(raw.addedAt)
  const songCount = normalizeSongCount(raw.songCount)
  return {
    id,
    source,
    albumId,
    name,
    artist: typeof raw.artist === 'string' ? raw.artist : '',
    artistId: raw.artistId ?? null,
    picUrl: raw.picUrl ?? null,
    publishTime: raw.publishTime ?? null,
    songCount,
    addedAt: Number.isFinite(addedAt) ? addedAt : Date.now(),
  }
}

const normalizeAlbums = (rawList: unknown): LX.Library.AlbumInfo[] => {
  const list = Array.isArray(rawList) ? rawList : null
  if (!list) return []
  const result: LX.Library.AlbumInfo[] = []
  const seen = new Set<string>()
  for (const raw of list) {
    const album = normalizeAlbum(raw as AlbumInput)
    if (!album || seen.has(album.id)) continue
    seen.add(album.id)
    result.push(album)
  }
  return result
}

const normalizeArtist = (raw: ArtistInput | null | undefined): LX.Library.ArtistInfo | null => {
  if (!raw || typeof raw !== 'object') return null
  const source = raw.source
  const name = typeof raw.name === 'string' ? raw.name.trim() : ''
  if (!source || !name) return null
  const singerId = raw.singerId != null && String(raw.singerId).trim() !== '' ? String(raw.singerId) : null
  const id = (typeof raw.id === 'string' && raw.id) || makeLibraryArtistId(source, singerId ?? normalizeName(name))
  const addedAt = raw.addedAt == null ? NaN : Number(raw.addedAt)
  return {
    id,
    source,
    singerId,
    name,
    avatarUrl: raw.avatarUrl ?? null,
    addedAt: Number.isFinite(addedAt) ? addedAt : Date.now(),
  }
}

const normalizeArtists = (rawList: unknown): LX.Library.ArtistInfo[] => {
  const list = Array.isArray(rawList) ? rawList : null
  if (!list) return []
  const result: LX.Library.ArtistInfo[] = []
  const seen = new Set<string>()
  for (const raw of list) {
    const artist = normalizeArtist(raw as ArtistInput)
    if (!artist || seen.has(artist.id)) continue
    seen.add(artist.id)
    result.push(artist)
  }
  return result
}

const normalizeAvatarEntries = (rawList: unknown): LX.Library.ArtistAvatarCacheEntry[] => {
  if (!Array.isArray(rawList)) return []
  const result: LX.Library.ArtistAvatarCacheEntry[] = []
  for (const raw of rawList) {
    if (!raw || typeof raw !== 'object') continue
    const entry = raw as Partial<LX.Library.ArtistAvatarCacheEntry>
    if (typeof entry.cacheKey !== 'string' || !entry.cacheKey) continue
    if (typeof entry.avatarUrl !== 'string' || !entry.avatarUrl) continue
    const updatedAt = Number(entry.updatedAt)
    result.push({
      cacheKey: entry.cacheKey,
      singerId: entry.singerId ?? null,
      avatarUrl: entry.avatarUrl,
      updatedAt: Number.isFinite(updatedAt) ? updatedAt : Date.now(),
    })
  }
  return result
}

export const bumpLibraryRevision = () => {
  libraryRevision.value++
}

const setSavedAlbumsState = (albums: LX.Library.AlbumInfo[]) => {
  savedAlbums.value = albums
  bumpLibraryRevision()
}

const setSavedArtistsState = (artists: LX.Library.ArtistInfo[]) => {
  savedArtists.value = artists
  bumpLibraryRevision()
}

const MAX_LOADED_AVATAR_CACHE_ENTRIES = 1000

const setAvatarCacheState = (entries: LX.Library.ArtistAvatarCacheEntry[]) => {
  for (const key of Object.keys(artistAvatarCache)) Reflect.deleteProperty(artistAvatarCache, key)
  let boundedEntries = entries
  if (entries.length > MAX_LOADED_AVATAR_CACHE_ENTRIES) {
    const sorted = [...entries].sort((a, b) => b.updatedAt - a.updatedAt)
    boundedEntries = sorted.slice(0, MAX_LOADED_AVATAR_CACHE_ENTRIES)
  }
  for (const entry of boundedEntries) {
    artistAvatarCache[entry.cacheKey] = entry
  }
}

const isSameAlbum = (a: LX.Library.AlbumInfo, b: LX.Library.AlbumInfo) => {
  if (a.id === b.id) return true
  return a.source === b.source && !!a.albumId && a.albumId === b.albumId
}

const upsertAlbumState = (album: LX.Library.AlbumInfo) => {
  const list = savedAlbums.value
  const index = list.findIndex(item => isSameAlbum(item, album))
  if (index > -1) {
    const next = [...list]
    next.splice(index, 1, album)
    savedAlbums.value = next
  } else {
    savedAlbums.value = [album, ...list]
  }
  bumpLibraryRevision()
}

const removeAlbumState = (id: string) => {
  const list = savedAlbums.value
  const next = list.filter(item => item.id !== id)
  if (next.length === list.length) return
  savedAlbums.value = next
  bumpLibraryRevision()
}

const findSavedAlbum = (source: LX.Source, albumId?: string | null, name?: string | null) => {
  const normalizedId = albumId != null ? String(albumId).trim() : ''
  return savedAlbums.value.find(item => {
    if (item.source !== source) return false
    if (normalizedId && normalizedId !== '0' && item.albumId === normalizedId) return true
    if (name && normalizeName(item.name) === normalizeName(name)) return true
    return false
  }) ?? null
}

const isSameArtist = (a: LX.Library.ArtistInfo, b: LX.Library.ArtistInfo) => {
  if (a.id === b.id) return true
  if (a.source !== b.source) return false
  if (a.singerId && b.singerId && a.singerId === b.singerId) return true
  return normalizeName(a.name) === normalizeName(b.name)
}

const upsertArtistState = (artist: LX.Library.ArtistInfo) => {
  const list = savedArtists.value
  const index = list.findIndex(item => isSameArtist(item, artist))
  if (index > -1) {
    const next = [...list]
    next.splice(index, 1, artist)
    savedArtists.value = next
  } else {
    savedArtists.value = [artist, ...list]
  }
  bumpLibraryRevision()
}

const removeArtistState = (id: string) => {
  const list = savedArtists.value
  const next = list.filter(item => item.id !== id)
  if (next.length === list.length) return
  savedArtists.value = next
  bumpLibraryRevision()
}

const findSavedArtist = (source: LX.Source, singerId?: string | null, name?: string | null) => {
  const normalizedSingerId = singerId != null ? String(singerId).trim() : ''
  const normalizedName = name ? normalizeName(name) : ''
  return savedArtists.value.find(item => {
    if (item.source !== source) return false
    if (normalizedSingerId && item.singerId && String(item.singerId) === normalizedSingerId) return true
    if (normalizedName && normalizeName(item.name) === normalizedName) return true
    return false
  }) ?? null
}

export const isAlbumSaved = (source: LX.Source, albumId: string, name?: string | null): boolean => {
  return !!findSavedAlbum(source, albumId, name)
}

export const isArtistSaved = (source: LX.Source, singerId?: string | null, name?: string | null): boolean => {
  return !!findSavedArtist(source, singerId, name)
}

export const saveLibraryAlbum = async(album: LX.Library.AlbumInfo): Promise<void> => {
  const normalized = normalizeAlbum(album)
  if (!normalized) return
  const previous = savedAlbums.value
  upsertAlbumState(normalized)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.album_save, toRaw(normalized))
  } catch (error) {
    savedAlbums.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const removeLibraryAlbum = async(id: string): Promise<void> => {
  if (!id) return
  const previous = savedAlbums.value
  if (!previous.some(item => item.id === id)) return
  removeAlbumState(id)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.album_remove, id)
  } catch (error) {
    savedAlbums.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const toggleLibraryAlbum = async(album: LX.Library.AlbumInfo): Promise<boolean> => {
  const normalized = normalizeAlbum(album)
  if (!normalized) return false
  const saved = findSavedAlbum(normalized.source, normalized.albumId, normalized.name)
  if (saved) {
    await removeLibraryAlbum(saved.id)
    return false
  }
  await saveLibraryAlbum(normalized)
  return true
}

export const saveLibraryArtist = async(artist: LX.Library.ArtistInfo): Promise<void> => {
  const normalized = normalizeArtist(artist)
  if (!normalized) return
  const previous = savedArtists.value
  upsertArtistState(normalized)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.artist_save, toRaw(normalized))
  } catch (error) {
    savedArtists.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const removeLibraryArtist = async(id: string): Promise<void> => {
  if (!id) return
  const previous = savedArtists.value
  if (!previous.some(item => item.id === id)) return
  removeArtistState(id)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.artist_remove, id)
  } catch (error) {
    savedArtists.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const toggleLibraryArtist = async(artist: LX.Library.ArtistInfo): Promise<boolean> => {
  const normalized = normalizeArtist(artist)
  if (!normalized) return false
  const saved = findSavedArtist(normalized.source, normalized.singerId, normalized.name)
  if (saved) {
    await removeLibraryArtist(saved.id)
    return false
  }
  await saveLibraryArtist(normalized)
  return true
}

export const overwriteLibraryAlbums = async(albums: LX.Library.AlbumInfo[]): Promise<void> => {
  const normalized = normalizeAlbums(albums)
  const previous = savedAlbums.value
  setSavedAlbumsState(normalized)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.album_overwrite, normalized.map(album => toRaw(album)))
  } catch (error) {
    savedAlbums.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const overwriteLibraryArtists = async(artists: LX.Library.ArtistInfo[]): Promise<void> => {
  const normalized = normalizeArtists(artists)
  const previous = savedArtists.value
  setSavedArtistsState(normalized)
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.artist_overwrite, normalized.map(artist => toRaw(artist)))
  } catch (error) {
    savedArtists.value = previous
    bumpLibraryRevision()
    throw error
  }
}

export const runLegacyLibraryMigration = async(force = false): Promise<LX.Library.MigrationReport> => {
  return rendererInvoke<boolean, LX.Library.MigrationReport>(LIBRARY_EVENT_NAME.migrate_legacy, force)
}

const extractId = (payload: unknown): string => {
  if (typeof payload === 'string') return payload
  if (payload && typeof payload === 'object') {
    const id = (payload as { id?: unknown }).id
    if (typeof id === 'string') return id
  }
  return ''
}

const extractArrayPayload = (payload: unknown, key: string): unknown[] => {
  if (Array.isArray(payload)) return payload
  if (payload && typeof payload === 'object') {
    const value = payload as Record<string, unknown>
    if (Array.isArray(value[key])) return value[key] as unknown[]
    if (Array.isArray(value.list)) return value.list as unknown[]
  }
  return []
}

const registerLibraryEvents = () => {
  const album_save = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    const album = normalizeAlbum(params as AlbumInput)
    if (album) upsertAlbumState(album)
  }
  const album_remove = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    const id = extractId(params)
    if (id) removeAlbumState(id)
  }
  const album_overwrite = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    setSavedAlbumsState(normalizeAlbums(extractArrayPayload(params, 'albums')))
  }
  const artist_save = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    const artist = normalizeArtist(params as ArtistInput)
    if (artist) upsertArtistState(artist)
  }
  const artist_remove = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    const id = extractId(params)
    if (id) removeArtistState(id)
  }
  const artist_overwrite = ({ params }: LX.IpcRendererEventParams<unknown>) => {
    setSavedArtistsState(normalizeArtists(extractArrayPayload(params, 'artists')))
  }

  rendererOn(LIBRARY_EVENT_NAME.album_save, album_save)
  rendererOn(LIBRARY_EVENT_NAME.album_remove, album_remove)
  rendererOn(LIBRARY_EVENT_NAME.album_overwrite, album_overwrite)
  rendererOn(LIBRARY_EVENT_NAME.artist_save, artist_save)
  rendererOn(LIBRARY_EVENT_NAME.artist_remove, artist_remove)
  rendererOn(LIBRARY_EVENT_NAME.artist_overwrite, artist_overwrite)

  return () => {
    rendererOff(LIBRARY_EVENT_NAME.album_save, album_save)
    rendererOff(LIBRARY_EVENT_NAME.album_remove, album_remove)
    rendererOff(LIBRARY_EVENT_NAME.album_overwrite, album_overwrite)
    rendererOff(LIBRARY_EVENT_NAME.artist_save, artist_save)
    rendererOff(LIBRARY_EVENT_NAME.artist_remove, artist_remove)
    rendererOff(LIBRARY_EVENT_NAME.artist_overwrite, artist_overwrite)
  }
}

let unregisterLibraryEvents: (() => void) | null = null

// 返回一个共享的清理函数：即使后续再次调用 initLibraryData（例如备份恢复后刷新），
// 调用方（useDataInit）在卸载时仍能清理掉最新注册的监听器。
const cleanupLibraryEvents = () => {
  if (!unregisterLibraryEvents) return
  unregisterLibraryEvents()
  unregisterLibraryEvents = null
}

/**
 * 初始化音乐库数据：加载已收藏专辑/艺人/头像缓存，并注册跨窗口同步事件。
 * 返回清理函数，应在调用方卸载时执行。
 */
export const initLibraryData = async(): Promise<() => void> => {
  const [albums, artists, avatarEntries] = await Promise.all([
    rendererInvoke<LX.Library.AlbumInfo[]>(LIBRARY_EVENT_NAME.album_get_all).catch(() => []),
    rendererInvoke<LX.Library.ArtistInfo[]>(LIBRARY_EVENT_NAME.artist_get_all).catch(() => []),
    rendererInvoke<LX.Library.ArtistAvatarCacheEntry[]>(LIBRARY_EVENT_NAME.avatar_cache_get_all).catch(() => []),
  ])

  setSavedAlbumsState(normalizeAlbums(albums))
  setSavedArtistsState(normalizeArtists(artists))
  setAvatarCacheState(normalizeAvatarEntries(avatarEntries))

  cleanupLibraryEvents()
  unregisterLibraryEvents = registerLibraryEvents()
  libraryInitialized.value = true
  bumpLibraryRevision()

  return cleanupLibraryEvents
}

export const unregisterLibraryData = cleanupLibraryEvents
