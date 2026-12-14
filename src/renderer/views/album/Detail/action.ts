import { tempListMeta, userLists } from '@renderer/store/list/state'
import { dialog } from '@renderer/plugins/Dialog'
import syncSourceList from '@renderer/store/list/syncSourceList'
import { getAlbumDetail, getAlbumDetailAll } from '@renderer/store/album/action'
import { createUserList, setTempList } from '@renderer/store/list/action'
import { playList } from '@renderer/core/player/action'
import { LIST_IDS } from '@common/constants'
import { toMD5 } from '@renderer/utils'

// 带 album 段是为了不和同 id 的歌单撞车
const getListId = (id: string, source: LX.OnlineSource) => `${source}__album__${id}`

export const addAlbumDetail = async(id: string, source: LX.OnlineSource, name?: string) => {
  const listId = getListId(id, source)
  const targetList = userLists.find(l => l.sourceListId == listId)
  if (targetList) {
    const confirm = await dialog.confirm({
      message: window.i18n.t('duplicate_list_tip', { name: targetList.name }),
      cancelButtonText: window.i18n.t('lists__import_part_button_cancel'),
      confirmButtonText: window.i18n.t('confirm_button_text'),
    })
    if (!confirm) return
    void syncSourceList(targetList)
    return
  }

  const list = await getAlbumDetailAll(id, source)
  await createUserList({
    name,
    id: `${source}_${toMD5(listId)}`,
    list,
    source,
    sourceListId: listId,
  })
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
