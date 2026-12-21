import { setTempList } from '@renderer/store/list/action'
import { playList } from '@renderer/core/player/action'
import { LIST_IDS } from '@common/constants'
import { makeLibraryArtistId, toggleLibraryArtist } from '@renderer/store/library'

// 带 singer 段是为了不和同 id 的歌单/专辑撞车
const getListId = (id: string, source: LX.OnlineSource) => `${source}__singer__${id}`

export const toggleSingerCollect = async(info: {
  id?: string
  source: LX.OnlineSource
  name: string
  avatarUrl?: string | null
}): Promise<boolean> => {
  if (!info.source || !info.name) return false
  return toggleLibraryArtist({
    id: info.id ? makeLibraryArtistId(info.source, info.id) : '',
    source: info.source,
    singerId: info.id ?? null,
    name: info.name,
    avatarUrl: info.avatarUrl ?? null,
    addedAt: Date.now(),
  })
}

// 兼容旧调用：不再把热门歌曲塞进歌单，改为收藏/取消收藏艺人到音乐库
export const addSingerDetail = async(id: string, source: LX.OnlineSource, name: string | undefined) => {
  return toggleSingerCollect({ id, source, name: name ?? '' })
}

/**
 * 热门歌曲只有一页（50 首），进页面时就全拿到了，
 * 所以不需要专辑页那套「先起播第一页、再后台补全」的两段式。
 */
export const playSingerDetail = async(id: string, source: LX.OnlineSource, list: LX.Music.MusicInfoOnline[], index: number = 0) => {
  if (!list.length) return
  const listId = getListId(id, source)
  await setTempList(listId, [...list])
  playList(LIST_IDS.TEMP, index)
}
