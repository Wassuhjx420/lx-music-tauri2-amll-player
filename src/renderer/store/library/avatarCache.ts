import { log } from '@common/utils'
import { rendererInvoke } from '@common/rendererIpc'
import { LIBRARY_EVENT_NAME } from '@common/ipcNames'
import musicSdk from '@renderer/utils/musicSdk'
import { resolveArtistAcrossSources } from '@renderer/core/metadataResolver'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { bumpLibraryRevision } from './action'
import {
  artistAvatarCache,
  makeArtistAvatarCacheKey,
  makeUnifiedArtistAvatarCacheKey,
} from './state'

// 低并发后台解析艺人头像：避免一次性打爆各音乐源接口
const MAX_CONCURRENCY = 2
// 头像缓存写入 SQLite 的防抖间隔与批量上限
const FLUSH_DELAY = 1500
const MAX_FLUSH_BATCH = 8
// 已尝试 key 集合的上限，超出时按插入顺序淘汰最旧条目
const ATTEMPTED_KEYS_LIMIT = 1000
// 内存态头像表上限（超出后按 updatedAt 淘汰最旧条目；SQLite 冷缓存仍保留完整记录）
const MAX_AVATAR_CACHE_ENTRIES = 1000
const AVATAR_CACHE_TRIM_TARGET = 800
const FOREGROUND_TRIM_AVATAR_CACHE_ENTRIES = 600
const DEEP_SLEEP_AVATAR_CACHE_ENTRIES = 200

interface ArtistAvatarFetchInput {
  source: LX.Source
  name: string
  singerId?: string | null
}

interface ArtistAvatarTask {
  source: LX.Source
  name: string
  singerId: string | null
  cacheKey: string
}

const queue: ArtistAvatarTask[] = []
const queuedKeys = new Set<string>()
const inFlightKeys = new Set<string>()
// 已尝试过的 key（无论成功失败），避免失败的请求反复重试
const attemptedKeys = new Set<string>()
let activeCount = 0

const markAttemptedKey = (key: string) => {
  if (attemptedKeys.has(key)) attemptedKeys.delete(key)
  attemptedKeys.add(key)
  while (attemptedKeys.size > ATTEMPTED_KEYS_LIMIT) {
    const oldest = attemptedKeys.values().next().value
    if (oldest !== undefined) attemptedKeys.delete(oldest)
  }
}

// 深度休眠/空闲时释放已尝试 key 集合并裁剪内存态头像表，不影响进行中的请求
const trimArtistAvatarCache = (maxEntries: number) => {
  const keys = Object.keys(artistAvatarCache)
  const excess = keys.length - maxEntries
  if (excess <= 0) return
  keys.sort((a, b) => (artistAvatarCache[a]?.updatedAt ?? 0) - (artistAvatarCache[b]?.updatedAt ?? 0))
  for (let i = 0; i < excess; i++) {
    Reflect.deleteProperty(artistAvatarCache, keys[i])
  }
}

const trimArtistAvatarCacheIfNeeded = () => {
  if (Object.keys(artistAvatarCache).length > MAX_AVATAR_CACHE_ENTRIES) {
    trimArtistAvatarCache(AVATAR_CACHE_TRIM_TARGET)
  }
}

onForegroundMemoryTrim(() => {
  trimArtistAvatarCache(FOREGROUND_TRIM_AVATAR_CACHE_ENTRIES)
})

onWindowDeepSleep(() => {
  attemptedKeys.clear()
  trimArtistAvatarCache(DEEP_SLEEP_AVATAR_CACHE_ENTRIES)
})

const pendingFlush = new Map<string, LX.Library.ArtistAvatarCacheEntry>()
let flushTimer: ReturnType<typeof setTimeout> | null = null
let isFlushing = false

const flushAvatarCache = async() => {
  if (flushTimer) {
    clearTimeout(flushTimer)
    flushTimer = null
  }
  if (isFlushing || !pendingFlush.size) return
  // eslint-disable-next-line require-atomic-updates
  isFlushing = true
  const batch = [...pendingFlush.values()]
  pendingFlush.clear()
  try {
    await rendererInvoke(LIBRARY_EVENT_NAME.avatar_cache_set, batch)
  } catch (error) {
    log.error('flush artist avatar cache failed', error)
  } finally {
    // eslint-disable-next-line require-atomic-updates
    isFlushing = false
    if (pendingFlush.size) scheduleFlush()
  }
}

const scheduleFlush = () => {
  if (pendingFlush.size >= MAX_FLUSH_BATCH) {
    void flushAvatarCache()
    return
  }
  if (flushTimer) return
  flushTimer = setTimeout(() => {
    flushTimer = null
    void flushAvatarCache()
  }, FLUSH_DELAY)
}

const fetchArtistAvatar = async(task: ArtistAvatarTask): Promise<{ singerId: string | null, avatarUrl: string }> => {
  const { name } = task
  const resolved = await resolveArtistAcrossSources(name, {
    hintSource: task.source,
    hintId: task.singerId,
  })
  if (!resolved) return { singerId: task.singerId, avatarUrl: '' }

  const singerSdk = musicSdk[resolved.source]?.singer
  let avatarUrl = (resolved.avatar ?? '').trim()

  if (singerSdk?.getInfo) {
    try {
      const result = await singerSdk.getInfo(resolved.id, resolved.name || name)
      const avatar = result?.info?.avatar
      if (typeof avatar === 'string' && avatar.trim()) avatarUrl = avatar.trim()
    } catch (error) {
      if (!avatarUrl) throw error
    }
  }

  return { singerId: resolved.id, avatarUrl }
}

const runTask = async(task: ArtistAvatarTask) => {
  const { singerId, avatarUrl } = await fetchArtistAvatar(task)
  if (!avatarUrl) return
  const entry: LX.Library.ArtistAvatarCacheEntry = {
    cacheKey: task.cacheKey,
    singerId: singerId ?? null,
    avatarUrl,
    updatedAt: Date.now(),
  }
  artistAvatarCache[task.cacheKey] = entry
  trimArtistAvatarCacheIfNeeded()
  bumpLibraryRevision()
  pendingFlush.set(task.cacheKey, entry)
  scheduleFlush()
}

const runNext = () => {
  while (activeCount < MAX_CONCURRENCY && queue.length) {
    const task = queue.shift()!
    queuedKeys.delete(task.cacheKey)
    if (attemptedKeys.has(task.cacheKey)) continue
    if (artistAvatarCache[task.cacheKey]?.avatarUrl) continue
    markAttemptedKey(task.cacheKey)
    inFlightKeys.add(task.cacheKey)
    activeCount++
    void runTask(task).catch(error => {
      log.error('fetch artist avatar failed', task.source, task.name, error)
    }).finally(() => {
      inFlightKeys.delete(task.cacheKey)
      activeCount--
      runNext()
    })
  }
}

/**
 * 把艺人头像解析任务加入低并发后台队列（全局按 wy → tx 统一解析并共享缓存，支持本地曲目艺人）。
 */
export const queueArtistAvatarFetch = (artist: ArtistAvatarFetchInput) => {
  if (!artist) return
  const name = (artist.name ?? '').trim()
  if (!name) return
  const cacheKey = makeUnifiedArtistAvatarCacheKey(name)
  if (artistAvatarCache[cacheKey]?.avatarUrl) return
  if (attemptedKeys.has(cacheKey) || queuedKeys.has(cacheKey) || inFlightKeys.has(cacheKey)) return
  queuedKeys.add(cacheKey)
  queue.push({
    source: artist.source,
    name,
    singerId: artist.singerId != null && String(artist.singerId).trim() ? String(artist.singerId).trim() : null,
    cacheKey,
  })
  runNext()
}

/**
 * 歌手页加载出高清头像后直接回写统一头像缓存，避免音乐库与歌手页头像不一致。
 */
export const cacheArtistAvatarFromDetail = (name?: string | null, singerId?: string | null, avatarUrl?: string | null) => {
  const trimmedName = (name ?? '').trim()
  const trimmedAvatar = (avatarUrl ?? '').trim()
  if (!trimmedName || !trimmedAvatar) return
  const cacheKey = makeUnifiedArtistAvatarCacheKey(trimmedName)
  const existing = artistAvatarCache[cacheKey]
  if (existing && existing.avatarUrl === trimmedAvatar) return
  const entry: LX.Library.ArtistAvatarCacheEntry = {
    cacheKey,
    singerId: singerId ?? existing?.singerId ?? null,
    avatarUrl: trimmedAvatar,
    updatedAt: Date.now(),
  }
  artistAvatarCache[cacheKey] = entry
  trimArtistAvatarCacheIfNeeded()
  bumpLibraryRevision()
  pendingFlush.set(cacheKey, entry)
  scheduleFlush()
}

export const getCachedArtistAvatar = (source: LX.Source, name: string): string | null => {
  if (!name?.trim()) return null
  const unified = artistAvatarCache[makeUnifiedArtistAvatarCacheKey(name)]
  if (unified?.avatarUrl?.trim()) return unified.avatarUrl.trim()
  if (!source) return null
  const entry = artistAvatarCache[makeArtistAvatarCacheKey(source, name)]
  const avatarUrl = entry?.avatarUrl?.trim()
  return avatarUrl || null
}
