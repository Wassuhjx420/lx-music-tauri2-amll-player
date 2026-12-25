import { reactive } from '@common/utils/vueTools'
import { LIST_IDS } from '@common/constants'
import { removeListMusics } from '@renderer/store/list/action'

/**
 * 全局共享的「取消喜欢延迟提交」状态（防误触 / 防后悔）：
 * - 点击取消喜欢时仅在本地标记为空心，不立即从 LIST_IDS.LOVE 删除，
 *   避免播放页取消喜欢后触发 useWatchList 立即跳转下一首，也避免歌单列表闪烁。
 * - 再次点击爱心直接撤销标记（0ms 响应、零 IPC、零闪烁）。
 * - 切歌、离开“我喜欢的歌曲”页（排除正在播放的歌曲）或退出应用时统一提交删除。
 */
export const pendingUnlikeIds = reactive(new Set<string>())

export const isPendingUnlike = (id?: string | null): boolean => {
  return Boolean(id && pendingUnlikeIds.has(id))
}

export const markPendingUnlike = (id?: string | null): void => {
  if (!id) return
  pendingUnlikeIds.add(id)
}

export const cancelPendingUnlike = (id?: string | null): boolean => {
  if (!id) return false
  return pendingUnlikeIds.delete(id)
}

export const prunePendingUnlikes = (presentIds: ReadonlySet<string>): void => {
  if (pendingUnlikeIds.size === 0) return
  for (const id of Array.from(pendingUnlikeIds)) {
    if (!presentIds.has(id)) pendingUnlikeIds.delete(id)
  }
}

export const flushPendingUnlikes = async(options?: {
  excludeIds?: ReadonlyArray<string | null | undefined>
}): Promise<void> => {
  if (pendingUnlikeIds.size === 0) return
  const excluded = new Set<string>()
  if (options?.excludeIds) {
    for (const id of options.excludeIds) {
      if (id) excluded.add(id)
    }
  }
  const toCommit: string[] = []
  for (const id of Array.from(pendingUnlikeIds)) {
    if (excluded.has(id)) continue
    toCommit.push(id)
  }
  if (toCommit.length === 0) return
  for (const id of toCommit) pendingUnlikeIds.delete(id)
  await removeListMusics({ listId: LIST_IDS.LOVE, ids: toCommit })
}
