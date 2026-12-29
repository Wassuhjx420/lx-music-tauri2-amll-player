import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { LIST_IDS } from '@common/constants'
import { basename, extname } from '@common/utils/nodejs'
import { onBeforeUnmount } from '@common/utils/vueTools'
import { addListMusics, getListMusics, removeListMusics, updateListMusics } from '@renderer/store/list/action'
import { userLists } from '@renderer/store/list/state'

export interface LocalWatchDir {
  dirPath: string
  listId: string
  recursive: boolean
  addedAt: number
  trackCount: number
}

export interface LocalAudioMetaDto {
  path: string
  name: string
  singer: string
  albumName: string
  durationMs: number
  interval: string
  ext: string
  fileSize: number
  mtimeMs?: number
}

export interface LocalSyncDiff {
  dirPath: string
  listId: string
  revision?: number
  added: LocalAudioMetaDto[]
  updated: LocalAudioMetaDto[]
  removedPaths: string[]
  totalIndexed: number
}

export interface LocalWatchSnapshot {
  dirPath: string
  listId: string
  revision: number
  tracks: LocalAudioMetaDto[]
}

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const CHUNK_SIZE = 200
const pendingDiffs = new Map<string, Promise<void>>()
const lastAppliedRevisionByDir = new Map<string, number>()
let pendingReconciliation: Promise<void> | null = null
const listExists = (listId: string) => listId === LIST_IDS.DEFAULT || listId === LIST_IDS.LOVE || userLists.some(list => list.id === listId)

const normalizeLocalPath = (path: string): string => {
  let normalized = path.replace(/\\/g, '/').replace(/^\/\/\?\/UNC\//i, '//').replace(/^\/\/\?\//, '')
  if (/^[a-z]:\//i.test(normalized) || normalized.startsWith('//')) normalized = normalized.toLowerCase()
  return normalized.replace(/\/+$/, '')
}

// Keep the path-based identity and metadata identical to createLocalMusicInfo.
export const toLocalMusicInfo = (meta: LocalAudioMetaDto): LX.Music.MusicInfoLocal => {
  const rawExt = meta.ext ? `.${meta.ext}` : extname(meta.path)
  return {
    id: meta.path,
    name: meta.name?.trim() || basename(meta.path, rawExt).trim(),
    singer: meta.singer ?? '',
    source: 'local',
    interval: meta.interval ?? '',
    meta: {
      albumName: meta.albumName ?? '',
      filePath: meta.path,
      songId: meta.path,
      picUrl: '',
      ext: (meta.ext || rawExt.replace(/^\./, '')).toLowerCase(),
    },
  }
}

const syncLocalDiff = async(diff: LocalSyncDiff): Promise<void> => {
  if (!listExists(diff.listId) || (!diff.added.length && !diff.updated.length && !diff.removedPaths.length)) return
  const list = await getListMusics(diff.listId)
  if (!listExists(diff.listId)) return

  const removedPaths = new Set(diff.removedPaths)
  const removedIds: string[] = []
  const existingIds = new Set<string>()
  const localTracks = new Map<string, LX.Music.MusicInfoLocal>()
  for (const music of list) {
    if (music.source === 'local') {
      if (removedPaths.has(music.meta.filePath) || removedPaths.has(music.id)) {
        removedIds.push(music.id)
        continue
      }
      localTracks.set(music.meta.filePath, music)
      localTracks.set(music.id, music)
    }
    existingIds.add(music.id)
  }

  for (let index = 0; index < removedIds.length; index += CHUNK_SIZE) {
    if (!listExists(diff.listId)) return
    await removeListMusics({ listId: diff.listId, ids: removedIds.slice(index, index + CHUNK_SIZE) })
  }

  const updates: LX.List.ListActionMusicUpdate = []
  for (const meta of diff.updated) {
    const existing = localTracks.get(meta.path)
    if (!existing) continue
    const musicInfo = toLocalMusicInfo(meta)
    updates.push({
      id: diff.listId,
      musicInfo: {
        ...existing,
        ...musicInfo,
        id: existing.id,
        meta: { ...existing.meta, ...musicInfo.meta },
      },
    })
  }
  for (let index = 0; index < updates.length; index += CHUNK_SIZE) {
    if (!listExists(diff.listId)) return
    await updateListMusics(updates.slice(index, index + CHUNK_SIZE))
  }

  for (let index = 0; index < diff.added.length; index += CHUNK_SIZE) {
    if (!listExists(diff.listId)) return
    const additions: LX.Music.MusicInfoLocal[] = []
    for (const meta of diff.added.slice(index, index + CHUNK_SIZE)) {
      if (existingIds.has(meta.path) || localTracks.has(meta.path)) continue
      const musicInfo = toLocalMusicInfo(meta)
      additions.push(musicInfo)
      existingIds.add(musicInfo.id)
      localTracks.set(meta.path, musicInfo)
    }
    if (additions.length) await addListMusics(diff.listId, additions, 'bottom')
  }
}

const queueLocalSync = async(
  { dirPath, listId, revision }: Pick<LocalSyncDiff, 'dirPath' | 'listId' | 'revision'>,
  sync: () => Promise<void>,
): Promise<void> => {
  // Snapshots and duplicate command/event diffs must share the same list queue.
  const previous = pendingDiffs.get(listId) ?? Promise.resolve()
  const pending = previous.catch(() => undefined).then(async() => {
    if (!listExists(listId) || (revision != null && revision < (lastAppliedRevisionByDir.get(dirPath) ?? -1))) return
    await sync()
    if (revision != null && listExists(listId)) lastAppliedRevisionByDir.set(dirPath, revision)
  })
  pendingDiffs.set(listId, pending)
  try {
    await pending
  } finally {
    if (pendingDiffs.get(listId) === pending) pendingDiffs.delete(listId)
  }
}

export const applyLocalSyncDiff = async(diff: LocalSyncDiff): Promise<void> => {
  // Buffer live diffs until startup snapshots are applied, then reject superseded revisions.
  if (pendingReconciliation) await pendingReconciliation.catch(() => undefined)
  await queueLocalSync(diff, async() => syncLocalDiff(diff))
}

const syncLocalSnapshot = async(snapshot: LocalWatchSnapshot): Promise<void> => {
  const list = await getListMusics(snapshot.listId)
  if (!listExists(snapshot.listId)) return

  const snapshotPaths = new Set(snapshot.tracks.map(meta => normalizeLocalPath(meta.path)))
  const dirPrefix = `${normalizeLocalPath(snapshot.dirPath)}/`
  const existingIds = new Set<string>()
  const existingPaths = new Set<string>()
  const staleIds: string[] = []
  for (const music of list) {
    existingIds.add(music.id)
    if (music.source !== 'local') continue
    const path = normalizeLocalPath(music.meta.filePath)
    existingPaths.add(path)
    if (path.startsWith(dirPrefix) && !snapshotPaths.has(path)) staleIds.push(music.id)
  }

  const additions: LX.Music.MusicInfoLocal[] = []
  for (const meta of snapshot.tracks) {
    const path = normalizeLocalPath(meta.path)
    if (existingIds.has(meta.path) || existingPaths.has(path)) continue
    additions.push(toLocalMusicInfo(meta))
    existingIds.add(meta.path)
    existingPaths.add(path)
  }
  for (let index = 0; index < additions.length; index += CHUNK_SIZE) {
    if (!listExists(snapshot.listId)) return
    await addListMusics(snapshot.listId, additions.slice(index, index + CHUNK_SIZE), 'bottom')
  }
  for (let index = 0; index < staleIds.length; index += CHUNK_SIZE) {
    if (!listExists(snapshot.listId)) return
    await removeListMusics({ listId: snapshot.listId, ids: staleIds.slice(index, index + CHUNK_SIZE) })
  }
}

export const reconcileWatchedLocalDirs = async(): Promise<void> => {
  if (!hasTauri()) return
  if (pendingReconciliation) return pendingReconciliation
  pendingReconciliation = (async() => {
    const snapshots = await invoke<LocalWatchSnapshot[]>('local_watch_reconcile_all')
    for (const snapshot of snapshots) {
      await queueLocalSync(snapshot, async() => syncLocalSnapshot(snapshot))
    }
  })().finally(() => {
    pendingReconciliation = null
  })
  return pendingReconciliation
}

export const listLocalWatchDirs = async(): Promise<LocalWatchDir[]> => {
  if (!hasTauri()) return []
  return invoke<LocalWatchDir[]>('local_watch_list_dirs')
}

export const addLocalWatchDir = async(dirPath: string, listId: string, recursive = true): Promise<LocalSyncDiff | null> => {
  if (!hasTauri()) return null
  const diff = await invoke<LocalSyncDiff>('local_watch_add_dir', { dirPath, listId, recursive })
  await applyLocalSyncDiff(diff)
  return diff
}

export const removeLocalWatchDir = async(dirPath: string): Promise<string[]> => {
  if (!hasTauri()) return []
  return invoke<string[]>('local_watch_remove_dir', { dirPath })
}

export const rescanLocalWatchDir = async(dirPath: string): Promise<LocalSyncDiff | null> => {
  if (!hasTauri()) return null
  const diff = await invoke<LocalSyncDiff>('local_watch_rescan_dir', { dirPath })
  await applyLocalSyncDiff(diff)
  return diff
}

export default function useLocalWatcher() {
  const lifecycle: {
    unlisten: UnlistenFn | null
    initializing: boolean
    disposed: boolean
  } = { unlisten: null, initializing: false, disposed: false }
  onBeforeUnmount(() => {
    lifecycle.disposed = true
    lifecycle.unlisten?.()
    lifecycle.unlisten = null
  })

  return async function initLocalWatcher(): Promise<void> {
    if (!hasTauri() || lifecycle.disposed || lifecycle.initializing || lifecycle.unlisten) return
    lifecycle.initializing = true
    try {
      const stop = await listen<LocalSyncDiff>('local_library_changed', event => {
        void applyLocalSyncDiff(event.payload).catch(error => {
          console.error('[LocalWatcher] Failed to apply library changes:', error)
        })
      })
      if (lifecycle.disposed) stop()
      else {
        lifecycle.unlisten = stop
        void reconcileWatchedLocalDirs().catch(error => {
          console.error('[LocalWatcher] Failed to reconcile watched directories:', error)
        })
      }
    } catch (error) {
      console.error('[LocalWatcher] Failed to register library listener:', error)
    } finally {
      lifecycle.initializing = false
    }
  }
}
