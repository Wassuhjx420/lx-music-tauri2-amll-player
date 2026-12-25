import { log } from '@common/utils'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import musicSdk from '@renderer/utils/musicSdk'
import { normalizeSongCount } from './selectors'
import { saveLibraryAlbum } from './action'
import { savedAlbums } from './state'

// 低并发后台补全收藏专辑曲目数，避免一次性打爆各音乐源接口
const MAX_CONCURRENCY = 4
// 失败后冷却时间，避免网络/接口异常时无限重试
const FAILURE_COOLDOWN_MS = 5 * 60 * 1000
// 失败冷却 key 集合上限，超出时按插入顺序淘汰最旧条目
const FAILURE_KEYS_LIMIT = 1000

export interface AlbumCountEnrichmentInput {
  id?: string
  source: LX.Source
  albumId?: string | null
  songCount?: number | string | null
  isSaved?: boolean
}

interface AlbumCountTask {
  key: string
  id: string
  source: LX.OnlineSource
  albumId: string
}

const queue: AlbumCountTask[] = []
const queuedKeys = new Set<string>()
const inFlightKeys = new Set<string>()
const failureUntil = new Map<string, number>()
let activeCount = 0

onWindowDeepSleep(() => {
  queue.length = 0
  queuedKeys.clear()
})

const normalizeAlbumId = (albumId?: string | null): string => {
  if (albumId == null) return ''
  const value = String(albumId).trim()
  return value && value !== '0' ? value : ''
}

const markFailure = (key: string) => {
  failureUntil.delete(key)
  failureUntil.set(key, Date.now() + FAILURE_COOLDOWN_MS)
  while (failureUntil.size > FAILURE_KEYS_LIMIT) {
    const oldest = failureUntil.keys().next().value
    if (oldest === undefined) break
    failureUntil.delete(oldest)
  }
}

const isInFailureCooldown = (key: string, now: number): boolean => {
  const until = failureUntil.get(key)
  if (until == null) return false
  if (until > now) return true
  failureUntil.delete(key)
  return false
}

const findSavedAlbumForTask = (task: AlbumCountTask): LX.Library.AlbumInfo | null => {
  const list = savedAlbums.value
  const matched = list.find(album => (
    album.source === task.source && normalizeAlbumId(album.albumId) === task.albumId
  ))
  if (matched) return matched
  if (task.id) return list.find(album => album.id === task.id) ?? null
  return null
}

const fetchAlbumSongCount = async(task: AlbumCountTask): Promise<number | null> => {
  const albumSdk = musicSdk[task.source]?.album
  if (!albumSdk?.getAlbumDetail) return null
  const result = await albumSdk.getAlbumDetail(task.albumId, 1)
  const listLength = Array.isArray(result?.list) ? result.list.length : 0
  return normalizeSongCount(result?.info?.songCount) ??
    normalizeSongCount(result?.total) ??
    normalizeSongCount(listLength)
}

const runTask = async(task: AlbumCountTask) => {
  const songCount = await fetchAlbumSongCount(task)
  if (songCount == null) throw new Error(`album songCount unavailable: ${task.source}/${task.albumId}`)
  const current = findSavedAlbumForTask(task)
  if (!current) return
  if (normalizeSongCount(current.songCount) != null) return
  // 完整保留已收藏专辑的原有字段，仅补全/回写 songCount 并持久化到 SQLite。
  await saveLibraryAlbum({ ...current, songCount })
}

const runNext = () => {
  while (activeCount < MAX_CONCURRENCY && queue.length) {
    const task = queue.shift()!
    queuedKeys.delete(task.key)
    if (inFlightKeys.has(task.key)) continue
    if (isInFailureCooldown(task.key, Date.now())) continue
    inFlightKeys.add(task.key)
    activeCount++
    void runTask(task)
      .catch(error => {
        markFailure(task.key)
        log.error('enrich saved album songCount failed', task.source, task.albumId, error)
      })
      .finally(() => {
        inFlightKeys.delete(task.key)
        activeCount--
        runNext()
      })
  }
}

/**
 * 把缺少 songCount 的已收藏在线专辑加入受控后台补全队列。
 * 同一专辑 key 去重；支持 prioritize 把可见项提到队首；失败后进入冷却 TTL，避免无限重试。
 */
export const queueAlbumCountEnrichment = (
  album: AlbumCountEnrichmentInput | null | undefined,
  options?: { prioritize?: boolean },
): void => {
  if (!album || album.isSaved === false) return
  const source = album.source
  if (source === 'local') return
  if (normalizeSongCount(album.songCount) != null) return
  const albumId = normalizeAlbumId(album.albumId)
  if (!albumId) return
  const key = `${source}::album::${albumId}`
  if (inFlightKeys.has(key)) return
  if (queuedKeys.has(key)) {
    if (options?.prioritize) {
      const idx = queue.findIndex(item => item.key === key)
      if (idx > 0) {
        const [existing] = queue.splice(idx, 1)
        queue.unshift(existing)
      }
    }
    return
  }
  if (isInFailureCooldown(key, Date.now())) return
  queuedKeys.add(key)
  const task: AlbumCountTask = {
    key,
    id: album.id ?? '',
    source,
    albumId,
  }
  if (options?.prioritize) queue.unshift(task)
  else queue.push(task)
  runNext()
}

/**
 * 批量加入已收藏在线专辑补全队列。
 */
export const queueMissingAlbumCounts = (albums: readonly AlbumCountEnrichmentInput[]): void => {
  for (const album of albums) queueAlbumCountEnrichment(album)
}
