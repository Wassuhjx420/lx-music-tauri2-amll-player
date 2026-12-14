import { userLists } from '@renderer/store/list/state'
import { dialog } from '@renderer/plugins/Dialog'
import syncSourceList from '@renderer/store/list/syncSourceList'
import { createUserList, setTempList } from '@renderer/store/list/action'
import { playList } from '@renderer/core/player/action'
import { LIST_IDS } from '@common/constants'
import { toMD5 } from '@renderer/utils'

// 带 singer 段是为了不和同 id 的歌单/专辑撞车
const getListId = (id: string, source: LX.OnlineSource) => `${source}__singer__${id}`

export const addSingerDetail = async(id: string, source: LX.OnlineSource, name: string | undefined, list: LX.Music.MusicInfoOnline[]) => {
  if (!list.length) return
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

  await createUserList({
    name,
    id: `${source}_${toMD5(listId)}`,
    list: [...list],
    source,
    sourceListId: listId,
  })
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
