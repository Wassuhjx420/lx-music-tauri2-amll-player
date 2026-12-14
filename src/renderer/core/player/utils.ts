import { toRaw, markRawList } from '@common/utils/vueTools'
import { SPLIT_CHAR } from '@common/constants'
// import { qualityList } from '@renderer/store'
import { clearPlayedList } from '@renderer/store/player/action'
import { appSetting } from '@renderer/store/setting'
import { dislikeInfo } from '@renderer/store/dislikeList'
import { setPowerSaveBlocker as setPowerSaveBlockerRemote } from '@renderer/utils/ipc'

// export const getPlayType = (highQuality: boolean, musicInfo: LX.Music.MusicInfo | LX.Download.ListItem): LX.Quality | null => {
//   if ('progress' in musicInfo || musicInfo.source == 'local') return null
//   let type: LX.Quality = '128k'
//   let list = qualityList.value[musicInfo.source]
//   if (highQuality && musicInfo.meta._qualitys['320k'] && list?.includes('320k')) type = '320k'
//   return type
// }

const filterMusicListLocal = ({ playedList, listId, list, playerMusicInfo, dislikeRules, isNext }: {
  playedList: LX.Player.PlayMusicInfo[]
  listId: string
  list: Array<LX.Music.MusicInfo | LX.Download.ListItem>
  playerMusicInfo?: LX.Music.MusicInfo | LX.Download.ListItem
  dislikeRules: Omit<LX.Dislike.DislikeInfo, 'rules'>
  isNext: boolean
}) => {
  let playerIndex = -1
  const canPlayList: Array<LX.Music.MusicInfo | LX.Download.ListItem> = []

  // 用计数 Map 将原 O(N^2) findIndex+splice 优化为 O(N)，并在主线程就地完成过滤，避免唤醒 main Worker
  const playedCountMap = new Map<string, number>()
  for (const pmInfo of playedList) {
    if (pmInfo.listId == listId && !pmInfo.isTempPlay) {
      const id = pmInfo.musicInfo.id
      playedCountMap.set(id, (playedCountMap.get(id) ?? 0) + 1)
    }
  }

  const hasDislikeRules = dislikeRules.musicNames.size > 0 || dislikeRules.singerNames.size > 0 || dislikeRules.names.size > 0
  const hasDislike = (info: LX.Music.MusicInfo) => {
    if (!hasDislikeRules) return false
    const name = info.name?.replaceAll(SPLIT_CHAR.DISLIKE_NAME, SPLIT_CHAR.DISLIKE_NAME_ALIAS).toLocaleLowerCase().trim() ?? ''
    const singer = info.singer?.replaceAll(SPLIT_CHAR.DISLIKE_NAME, SPLIT_CHAR.DISLIKE_NAME_ALIAS).toLocaleLowerCase().trim() ?? ''
    return dislikeRules.musicNames.has(name) || dislikeRules.singerNames.has(singer) ||
      dislikeRules.names.has(`${name}${SPLIT_CHAR.DISLIKE_NAME}${singer}`)
  }

  let isDislike = false
  const filteredList: Array<LX.Music.MusicInfo | LX.Download.ListItem> = []
  for (const item of list) {
    const s = toRaw(item)
    if ('progress' in s) {
      if (!s.isComplate) continue
    } else if (hasDislike(s)) {
      if (s.id != playerMusicInfo?.id) continue
      isDislike = true
    }

    canPlayList.push(s)

    const playedCount = playedCountMap.get(s.id) ?? 0
    if (playedCount > 0) {
      if (playedCount === 1) playedCountMap.delete(s.id)
      else playedCountMap.set(s.id, playedCount - 1)
      continue
    }
    filteredList.push(s)
  }

  if (playerMusicInfo) {
    if (isDislike) {
      if (filteredList.length <= 1) {
        filteredList.splice(0, 1)
        if (canPlayList.length > 1) {
          const currentMusicIndex = canPlayList.findIndex(m => m.id == playerMusicInfo.id)
          if (isNext) {
            playerIndex = currentMusicIndex - 1
            if (playerIndex < 0 && canPlayList.length > 1) playerIndex = canPlayList.length - 2
          } else {
            playerIndex = currentMusicIndex
            if (canPlayList.length <= 1) playerIndex = -1
          }
          canPlayList.splice(currentMusicIndex, 1)
        } else canPlayList.splice(0, 1)
      } else {
        const currentMusicIndex = filteredList.findIndex(m => m.id == playerMusicInfo.id)
        if (isNext) {
          playerIndex = currentMusicIndex - 1
          if (playerIndex < 0 && filteredList.length > 1) playerIndex = filteredList.length - 2
        } else {
          playerIndex = currentMusicIndex
          if (filteredList.length <= 1) playerIndex = -1
        }
        filteredList.splice(currentMusicIndex, 1)
      }
    } else {
      playerIndex = (filteredList.length ? filteredList : canPlayList).findIndex(m => m.id == playerMusicInfo.id)
    }
  }

  return {
    filteredList,
    canPlayList,
    playerIndex,
  }
}

/**
 * 过滤列表中已播放的歌曲
 */
export const filterList = async({ playedList, listId, list, playerMusicInfo, isNext }: {
  playedList: LX.Player.PlayMusicInfo[]
  listId: string
  list: Array<LX.Music.MusicInfo | LX.Download.ListItem>
  playerMusicInfo?: LX.Music.MusicInfo | LX.Download.ListItem
  isNext: boolean
}) => {
  const { filteredList, canPlayList, playerIndex } = filterMusicListLocal({
    listId,
    list,
    playedList: toRaw(playedList),
    playerMusicInfo: toRaw(playerMusicInfo),
    dislikeRules: {
      names: toRaw(dislikeInfo.names),
      musicNames: toRaw(dislikeInfo.musicNames),
      singerNames: toRaw(dislikeInfo.singerNames),
    },
    isNext,
  })

  if (!filteredList.length && playedList.length) {
    clearPlayedList()
    return { filteredList: markRawList(canPlayList), playerIndex }
  }
  return { filteredList: markRawList(filteredList), playerIndex }
}

let timeout: NodeJS.Timeout | null = null
const clearTimer = () => {
  if (!timeout) return
  clearTimeout(timeout)
  timeout = null
}
export const setPowerSaveBlocker = (enabled: boolean, force = false) => {
  if (enabled) {
    clearTimer()
    if (!force && !appSetting['player.powerSaveBlocker']) return
    setPowerSaveBlockerRemote(true)
  } else if (force) {
    clearTimer()
    setPowerSaveBlockerRemote(false)
  } else {
    if (timeout) return
    timeout = setTimeout(() => {
      setPowerSaveBlockerRemote(false)
    }, 60_000 * 1.5)
  }
}
