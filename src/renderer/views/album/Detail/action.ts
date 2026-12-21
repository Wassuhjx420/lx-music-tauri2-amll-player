import { tempListMeta } from '@renderer/store/list/state'
import { getAlbumDetail, getAlbumDetailAll } from '@renderer/store/album/action'
import { setTempList } from '@renderer/store/list/action'
import { playList } from '@renderer/core/player/action'
import { LIST_IDS } from '@common/constants'
import { isAlbumSaved, makeLibraryAlbumId, toggleLibraryAlbum } from '@renderer/store/library'

// 带 album 段是为了不和同 id 的歌单撞车
const getListId = (id: string, source: LX.OnlineSource) => `${source}__album__${id}`

export const isAlbumCollected = (source: LX.OnlineSource, id: string): boolean => {
  return isAlbumSaved(source, id)
}

export const toggleAlbumCollect = async(info: {
  id: string
  source: LX.OnlineSource
  name?: string
  artist?: string
  picUrl?: string | null
  publishTime?: string | null
  songCount?: number | string | null
}): Promise<boolean> => {
  if (!info.id) return false
  const songCount = info.songCount == null ? null : Number(info.songCount) || null
  return toggleLibraryAlbum({
    id: makeLibraryAlbumId(info.source, info.id),
    source: info.source,
    albumId: info.id,
    name: info.name ?? '',
    artist: info.artist ?? '',
    picUrl: info.picUrl ?? null,
    publishTime: info.publishTime ?? null,
    songCount,
    addedAt: Date.now(),
  })
}

// 兼容旧调用：不再创建歌单，改为收藏/取消收藏到音乐库
export const addAlbumDetail = async(id: string, source: LX.OnlineSource, name?: string) => {
  return toggleAlbumCollect({ id, source, name })
}

export const playAlbumDetail = async(id: string, source: LX.OnlineSource, list?: LX.Music.MusicInfoOnline[], index: number = 0) => {
  let isPlayingList = false
  const targetSong = list?.[index]
  const listId = getListId(id, source)
  // 先用已加载的第一页立即起播，再后台把全部页补齐
  if (!list?.length) list = (await getAlbumDetail(id, source, 1)).list
  if (list?.length) {
    await setTempList(listId, [...list])
    playList(LIST_IDS.TEMP, index)
    isPlayingList = true
  }
  const fullList = await getAlbumDetailAll(id, source)
  if (!fullList.length) return
  if (isPlayingList) {
    // 用户可能已经切走了，别覆盖人家现在在听的临时列表
    if (tempListMeta.id == listId) {
      await setTempList(listId, [...fullList])
    }
  } else {
    let playIndex = index
    if (targetSong) {
      const foundIndex = fullList.findIndex(m => m.id === targetSong.id)
      if (foundIndex > -1) playIndex = foundIndex
    }
    await setTempList(listId, [...fullList])
    playList(LIST_IDS.TEMP, playIndex)
  }
}
