// import { reactive, ref, shallowRef } from '@common/utils/vueTools'
import {
  type PlayerMusicInfo,
  musicInfo,
  isPlay,
  status,
  statusText,
  isShowPlayerDetail,
  isShowPlayComment,
  isShowLrcSelectContent,
  isShowPlayList,
  isLyricLoading,
  playInfo,
  playMusicInfo,
  playedList,
  tempPlayList,
  playerList,
  playerListRevision,
} from './state'
import { getListMusicsFromCache } from '@renderer/store/list/action'
import { downloadList } from '@renderer/store/download/state'
import { setProgress } from './playProgress'
import { playNext } from '@renderer/core/player'
import { LIST_IDS } from '@common/constants'
import { toRaw } from '@common/utils/vueTools'
import { arrUnshift } from '@common/utils/common'


type PlayerMusicInfoKeys = keyof typeof musicInfo

const musicInfoKeys: PlayerMusicInfoKeys[] = Object.keys(musicInfo) as PlayerMusicInfoKeys[]

export const setMusicInfo = (_musicInfo: Partial<PlayerMusicInfo>) => {
  for (const key of musicInfoKeys) {
    const val = _musicInfo[key]
    if (val !== undefined) {
      // @ts-expect-error
      musicInfo[key] = val
    }
  }
}

export const setPlay = (val: boolean) => {
  isPlay.value = val
}

export const setStatus = (val: string) => {
  console.log('setStatus', val)
  status.value = val
}


export const setStatusText = (val: string) => {
  statusText.value = val
}

export const setAllStatus = (val: string) => {
  console.log('setAllStatus', val)
  status.value = val
  statusText.value = val
}


export const setShowPlayerDetail = (val: boolean) => {
  isShowPlayerDetail.value = val
}

export const setShowPlayComment = (val: boolean) => {
  isShowPlayComment.value = val
}

export const setShowPlayLrcSelectContentLrc = (val: boolean) => {
  isShowLrcSelectContent.value = val
}

export const setShowPlayList = (val: boolean) => {
  isShowPlayList.value = val
}

export const setLyricLoading = (val: boolean) => {
  isLyricLoading.value = val
}

export const setPlayListId = (listId: string | null) => {
  playInfo.playerListId = listId
}

export const getList = (listId: string | null): Array<LX.Music.MusicInfo | LX.Download.ListItem> => {
  return listId == LIST_IDS.DOWNLOAD ? downloadList : getListMusicsFromCache(listId)
}

export const setPlayerList = (list: Array<LX.Music.MusicInfo | LX.Download.ListItem>) => {
  playerList.splice(0, playerList.length, ...list)
  playerListRevision.value++
}

export const syncTempPlayListWithPlayerList = () => {
  if (!tempPlayList.length) return
  const currentMusicId = playMusicInfo.musicInfo?.id
  const curIndex = currentMusicId ? playerList.findIndex(m => m.id === currentMusicId) : playInfo.playerPlayIndex

  // Remove temp items that are now at or before current playing index
  if (curIndex >= 0) {
    for (let i = tempPlayList.length - 1; i >= 0; i--) {
      const idx = playerList.findIndex(m => m.id === tempPlayList[i].musicInfo.id)
      if (idx <= curIndex) {
        tempPlayList.splice(i, 1)
      }
    }
  }

  // Sort remaining temp items by their index in playerList
  tempPlayList.sort((a, b) => {
    const idxA = playerList.findIndex(m => m.id === a.musicInfo.id)
    const idxB = playerList.findIndex(m => m.id === b.musicInfo.id)
    return idxA - idxB
  })
}

export const updatePlayerListPosition = (from: number, to: number) => {
  if (from < 0 || to < 0 || from >= playerList.length || to >= playerList.length || from === to) return
  const [moved] = playerList.splice(from, 1)
  playerList.splice(to, 0, moved)
  playerListRevision.value++

  if (tempPlayList.length) {
    syncTempPlayListWithPlayerList()
  }
}

export const removePlayerListMusic = (id: string) => {
  const index = playerList.findIndex(m => m.id === id)
  if (index >= 0) {
    playerList.splice(index, 1)
    playerListRevision.value++
  }
  const tempIndex = tempPlayList.findIndex(m => m.musicInfo.id === id)
  if (tempIndex >= 0) {
    tempPlayList.splice(tempIndex, 1)
  }
}

export const clearPlayerList = (keepCurrent = true) => {
  if (keepCurrent && playMusicInfo.musicInfo) {
    const curId = playMusicInfo.musicInfo.id
    const current = playerList.find(m => m.id === curId)
    playerList.splice(0, playerList.length, ...(current ? [current] : []))
  } else {
    playerList.splice(0, playerList.length)
  }
  clearTempPlayeList()
  playerListRevision.value++
}

/**
 * 更新播放位置
 * @returns 播放位置
 */
export const updatePlayIndex = () => {
  const indexInfo = getPlayIndex(playMusicInfo.listId, playMusicInfo.musicInfo, playMusicInfo.isTempPlay)
  // console.log(indexInfo)
  playInfo.playIndex = indexInfo.playIndex
  playInfo.playerPlayIndex = indexInfo.playerPlayIndex

  return indexInfo
}

export const getPlayIndex = (listId: string | null, musicInfo: LX.Download.ListItem | LX.Music.MusicInfo | null, isTempPlay: boolean): {
  playIndex: number
  playerPlayIndex: number
} => {
  const pList = playerList.length ? playerList : getList(playInfo.playerListId)

  let playIndex = -1
  let playerPlayIndex = -1
  if (pList.length) {
    if (musicInfo) {
      playerPlayIndex = pList.findIndex(m => m.id == musicInfo.id)
    }
    if (playerPlayIndex < 0) {
      playerPlayIndex = Math.min(playInfo.playerPlayIndex, pList.length - 1)
    }
  }

  const list = getList(listId)
  if (list.length && musicInfo) {
    const currentId = musicInfo.id
    playIndex = list.findIndex(m => m.id == currentId)
  }

  return {
    playIndex,
    playerPlayIndex,
  }
}

export const resetPlayerMusicInfo = () => {
  setMusicInfo({
    id: null,
    pic: null,
    lrc: null,
    tlrc: null,
    rlrc: null,
    lxlrc: null,
    ttml: null,
    rawlrc: null,
    lyricProvider: null,
    isLyricOverride: false,
    name: '',
    singer: '',
    album: '',
  })
}

const setPlayerMusicInfo = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem | null) => {
  if (musicInfo) {
    setMusicInfo('progress' in musicInfo ? {
      id: musicInfo.id,
      pic: musicInfo.metadata.musicInfo.meta.picUrl,
      name: musicInfo.metadata.musicInfo.name,
      singer: musicInfo.metadata.musicInfo.singer,
      album: musicInfo.metadata.musicInfo.meta.albumName ?? '',
      lrc: null,
      tlrc: null,
      rlrc: null,
      lxlrc: null,
      ttml: null,
      rawlrc: null,
      lyricProvider: null,
      isLyricOverride: false,
    } : {
      id: musicInfo.id,
      pic: musicInfo.meta.picUrl,
      name: musicInfo.name,
      singer: musicInfo.singer,
      album: musicInfo.meta.albumName ?? '',
      lrc: null,
      tlrc: null,
      rlrc: null,
      lxlrc: null,
      ttml: null,
      rawlrc: null,
      lyricProvider: null,
      isLyricOverride: false,
    })
  } else resetPlayerMusicInfo()
}

/**
 * 设置当前播放歌曲的信息
 * @param listId 歌曲所属的列表id
 * @param musicInfo 歌曲信息
 * @param isTempPlay 是否临时播放
 */
export const setPlayMusicInfo = (listId: string | null, musicInfo: LX.Download.ListItem | LX.Music.MusicInfo | null, isTempPlay: boolean = false) => {
  musicInfo = toRaw(musicInfo)

  playMusicInfo.listId = listId
  playMusicInfo.musicInfo = musicInfo
  playMusicInfo.isTempPlay = isTempPlay

  setLyricLoading(musicInfo != null)
  setPlayerMusicInfo(musicInfo)

  setProgress(0, 0)

  if (musicInfo == null) {
    playInfo.playIndex = -1
    playInfo.playerListId = null
    playInfo.playerPlayIndex = -1
    if (isShowPlayerDetail.value) setShowPlayerDetail(false)
  } else {
    const { playIndex, playerPlayIndex } = getPlayIndex(listId, musicInfo, isTempPlay)

    playInfo.playIndex = playIndex
    playInfo.playerPlayIndex = playerPlayIndex
    window.app_event.musicToggled()
  }
}

/**
 * 将歌曲添加到已播放列表
 * @param playMusicInfo playMusicInfo对象
 */
export const addPlayedList = (playMusicInfo: LX.Player.PlayMusicInfo) => {
  const id = playMusicInfo.musicInfo.id
  if (playedList.some(m => m.musicInfo.id === id)) return
  playedList.push(playMusicInfo)
}
/**
 * 将歌曲从已播放列表移除
 * @param index 歌曲位置
 */
export const removePlayedList = (index: number) => {
  playedList.splice(index, 1)
}
/**
 * 清空已播放列表
 */
export const clearPlayedList = () => {
  playedList.splice(0, playedList.length)
}

/**
 * 添加歌曲到稍后播放列表
 * @param list 歌曲列表
 */
export const addTempPlayList = (list: LX.Player.TempPlayListItem[]) => {
  if (!list.length) return

  // Ensure playerList is initialized if source list exists
  if (!playerList.length && playInfo.playerListId) {
    const sourceList = getList(playInfo.playerListId)
    if (sourceList.length) {
      playerList.splice(0, playerList.length, ...sourceList)
    }
  }
  if (!playInfo.playerListId) {
    playInfo.playerListId = list[0]?.listId ?? LIST_IDS.TEMP
  }

  const topList: Array<Omit<LX.Player.TempPlayListItem, 'top'>> = []
  const bottomList = list.filter(({ isTop, ...musicInfo }) => {
    if (isTop) {
      topList.push(musicInfo)
      return false
    }
    return true
  })

  const currentMusicId = playMusicInfo.musicInfo?.id
  let curIndex = currentMusicId ? playerList.findIndex(m => m.id === currentMusicId) : -1
  if (curIndex < 0 && playInfo.playerPlayIndex >= 0 && playInfo.playerPlayIndex < playerList.length) {
    curIndex = playInfo.playerPlayIndex
  }

  // Deduplicate incoming songs against playerList and tempPlayList
  // (do not remove or duplicate currently playing music)
  const incomingIds = new Set(list.map(item => item.musicInfo.id))
  if (currentMusicId) {
    incomingIds.delete(currentMusicId)
  }

  for (let i = playerList.length - 1; i >= 0; i--) {
    const item = playerList[i]
    if (incomingIds.has(item.id)) {
      playerList.splice(i, 1)
      if (i < curIndex) {
        curIndex--
      }
    }
  }
  if (curIndex >= 0) {
    playInfo.playerPlayIndex = curIndex
  }

  for (let i = tempPlayList.length - 1; i >= 0; i--) {
    if (incomingIds.has(tempPlayList[i].musicInfo.id)) {
      tempPlayList.splice(i, 1)
    }
  }

  // Filter out any incoming item that is the currently playing song
  const validTopList = topList.filter(item => item.musicInfo.id !== currentMusicId)
  const validBottomList = bottomList.filter(item => item.musicInfo.id !== currentMusicId)
  const allNewItems = [...validTopList, ...validBottomList]

  // Update tempPlayList
  if (allNewItems.length) {
    arrUnshift(tempPlayList, allNewItems.map(({ musicInfo, listId }) => ({ musicInfo, listId, isTempPlay: true })))
  }

  // Synchronously update playerList: directly insert right after curIndex (next to current song)
  const allNewMusics = allNewItems.map(item => item.musicInfo)
  if (curIndex >= 0) {
    if (allNewMusics.length) {
      playerList.splice(curIndex + 1, 0, ...allNewMusics)
    }
  } else {
    playerList.splice(0, 0, ...allNewMusics)
  }

  syncTempPlayListWithPlayerList()
  playerListRevision.value++

  if (!playMusicInfo.musicInfo) void playNext()
}
/**
 * 从稍后播放列表移除歌曲
 * @param index 歌曲位置
 */
export const removeTempPlayList = (index: number) => {
  tempPlayList.splice(index, 1)
}
/**
 * 清空稍后播放列表
 */
export const clearTempPlayeList = () => {
  tempPlayList.splice(0, tempPlayList.length)
}
