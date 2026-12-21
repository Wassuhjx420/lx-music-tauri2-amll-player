import { log } from '@common/utils'
import { rendererInvoke } from '@common/rendererIpc'
import { LIBRARY_EVENT_NAME } from '@common/ipcNames'
import musicSdk from '@renderer/utils/musicSdk'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { bumpLibraryRevision } from './action'
import {
  artistAvatarCache,
  makeArtistAvatarCacheKey,
} from './state'

// 低并发后台解析艺人头像：避免一次性打爆各音乐源接口
const MAX_CONCURRENCY = 2
// 头像缓存写入 SQLite 的防抖间隔与批量上限
const FLUSH_DELAY = 1500
const MAX_FLUSH_BATCH = 8
// 已尝试 key 集合的上限，超出时按插入顺序淘汰最旧条目
const ATTEMPTED_KEYS_LIMIT = 1000

interface ArtistAvatarFetchInput {
  source: LX.Source
  name: string
  singerId?: string | null
}

interface ArtistAvatarTask {
  source: LX.OnlineSource
  name: string
  singerId: string | null
  cacheKey: string
}

interface SingerSearchItem {
  id?: string | number
  name?: string
  img?: string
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

// 深度休眠/空闲时释放已尝试 key 集合，不影响进行中的请求
onWindowDeepSleep(() => {
  attemptedKeys.clear()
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
  const singerSdk = musicSdk[task.source]?.singer
  if (!singerSdk) return { singerId: task.singerId, avatarUrl: '' }

  let singerId = task.singerId
  let avatarUrl = ''

  // 没有歌手 id 时先按名字搜索解析 id（与 singer/action.ts 的 resolveSingerId 保持同样的匹配策略）
  if (!singerId) {
    const result = await singerSdk.search(name, 1, 20)
    const list = (result?.list ?? []) as SingerSearchItem[]
    const item = list.find(i => i.name == name) ?? list[0]
    if (item?.id != null) singerId = String(item.id)
    if (typeof item?.img === 'string') avatarUrl = item.img.trim()
  }

  if (singerId) {
    try {
      const result = await singerSdk.getInfo(singerId, name)
      const avatar = result?.info?.avatar
      if (typeof avatar === 'string' && avatar.trim()) avatarUrl = avatar.trim()
    } catch (error) {
      // 详情接口失败时，如果搜索结果里已有头像就继续用，否则放弃
      if (!avatarUrl) throw error
    }
  }

  return { singerId, avatarUrl }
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
 * 把艺人头像解析任务加入低并发后台队列。
 * 已命中缓存、已尝试过或已在队列/请求中的任务会被跳过。
 */
export const queueArtistAvatarFetch = (artist: ArtistAvatarFetchInput) => {
  if (!artist || artist.source === 'local') return
  const name = (artist.name ?? '').trim()
  if (!name) return
  const cacheKey = makeArtistAvatarCacheKey(artist.source, name)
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

export const getCachedArtistAvatar = (source: LX.Source, name: string): string | null => {
  if (!source || !name?.trim()) return null
  const entry = artistAvatarCache[makeArtistAvatarCacheKey(source, name)]
  const avatarUrl = entry?.avatarUrl?.trim()
  return avatarUrl || null
}
