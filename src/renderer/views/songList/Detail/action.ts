import { tempListMeta, userLists } from '@renderer/store/list/state'
import { getListDetail, getListDetailAll } from '@renderer/store/songList/action'
import { createUserList, removeUserList, setTempList } from '@renderer/store/list/action'
import { playList } from '@renderer/core/player/action'
import { LIST_IDS } from '@common/constants'
import { toMD5 } from '@renderer/utils'

const getListId = (id: string, source: LX.OnlineSource) => `${source}__${id}`

const findCollectedSongList = (id: string, source: LX.OnlineSource) => {
  return userLists.find(l => l.source === source && (l.sourceListId === id || l.sourceListId === `${source}__${id}`))
}

export const isSongListCollected = (id: string, source: LX.OnlineSource): boolean => {
  if (!id) return false
  return Boolean(findCollectedSongList(id, source))
}

export const toggleSongListCollect = async(id: string, source: LX.OnlineSource, meta?: {
  name?: string
  img?: string
  desc?: string
  author?: string
}) => {
  if (!id) return
  const existing = findCollectedSongList(id, source)
  if (existing) {
    await removeUserList([existing.id])
    return
  }

  const list = await getListDetailAll(id, source)
  const listId = getListId(id, source)
  const metaImg = meta?.img ?? ''
  const metaDesc = meta?.desc ?? ''
  const metaAuthor = meta?.author ?? ''
  await createUserList({
    name: meta?.name,
    id: `${source}_${toMD5(listId)}`,
    list,
    source,
    sourceListId: id,
    kind: 'collected',
    coverUrl: metaImg || list[0]?.meta?.picUrl || null,
    description: metaDesc || null,
    creator: metaAuthor || null,
  })
}

// 兼容旧调用
export const addSongListDetail = async(id: string, source: LX.OnlineSource, name?: string) => {
  return toggleSongListCollect(id, source, { name })
}

export const playSongListDetail = async(id: string, source: LX.OnlineSource, list?: LX.Music.MusicInfoOnline[], index: number = 0) => {
  let isPlayingList = false
  const targetSong = list?.[index]
  const listId = getListId(id, source)
  if (!list?.length) list = (await getListDetail(id, source, 1)).list
  if (list?.length) {
    await setTempList(listId, [...list])
    playList(LIST_IDS.TEMP, index)
    isPlayingList = true
  }
  const fullList = await getListDetailAll(id, source)
  if (!fullList.length) return
  if (isPlayingList) {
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
