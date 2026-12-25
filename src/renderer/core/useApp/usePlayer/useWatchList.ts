import { onBeforeUnmount, watch } from '@common/utils/vueTools'

import { playInfo, playMusicInfo } from '@renderer/store/player/state'
import { setPlayMusicInfo, updatePlayIndex } from '@renderer/store/player/action'
import { flushPendingUnlikes } from '@renderer/store/library/pendingUnlike'
import { throttle } from '@common/utils'
import { playNext, stop } from '@renderer/core/player'

const changedListIds = new Set<string | null>()

const getPlayingTrackId = (): string => {
  const info = playMusicInfo.musicInfo
  if (!info) return ''
  return 'progress' in info ? info.metadata.musicInfo.id : info.id
}

export default () => {
  const throttleListChange = throttle(() => {
    const isSkip = playMusicInfo.listId && !changedListIds.has(playInfo.playerListId) && !changedListIds.has(playMusicInfo.listId)
    changedListIds.clear()
    if (isSkip) return

    const { playIndex } = updatePlayIndex()
    if (playIndex < 0) { // 歌曲被移除
      if (window.lx.isPlayedStop) {
        stop()
        setTimeout(() => {
          setPlayMusicInfo(null, null)
        })
      } else if (!playMusicInfo.isTempPlay) {
        console.log('current music removed')
        void playNext(true)
      }
    }
  })

  const handleListChange = (listIds: string[]) => {
    for (const id of listIds) {
      changedListIds.add(id)
    }
    throttleListChange()
  }

  const handleDownloadListChange = () => {
    handleListChange(['download'])
  }

  const handleBeforeUnload = () => {
    void flushPendingUnlikes()
  }

  // 切歌后提交上一首的「取消喜欢」延迟删除，避免播放中立即被移出列表导致强制跳歌
  watch(getPlayingTrackId, (nextId, prevId) => {
    if (prevId && prevId !== nextId) {
      void flushPendingUnlikes({ excludeIds: nextId ? [nextId] : [] })
    }
  })

  window.app_event.on('myListUpdate', handleListChange)
  window.app_event.on('downloadListUpdate', handleDownloadListChange)
  window.addEventListener('beforeunload', handleBeforeUnload)

  onBeforeUnmount(() => {
    window.app_event.off('myListUpdate', handleListChange)
    window.app_event.off('downloadListUpdate', handleDownloadListChange)
    window.removeEventListener('beforeunload', handleBeforeUnload)
  })
}
