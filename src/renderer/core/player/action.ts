import { invoke } from '@tauri-apps/api/core'
import { hydrateAudioSnapshot, isEmpty, isPaused, setPause, setPlay as setPlayerPlay, setResource, setStop, type RustAudioSnapshot } from '@renderer/plugins/player'
import { isPlay, lastTrackSwitchDir, playedList, playInfo, playMusicInfo, tempPlayList, playerList, playerListRevision, musicInfo as _musicInfo } from '@renderer/store/player/state'
import { qualityList } from '@renderer/store'
import {
  getList,
  setPlayerList,
  clearPlayedList,
  clearTempPlayeList,
  setPlayMusicInfo,
  setMusicInfo,
  setPlay,
  setAllStatus,
  removeTempPlayList,
  setPlayListId,
  removePlayedList,
  updatePlayIndex,
  setLyricLoading,
} from '@renderer/store/player/action'
import { setProgress } from '@renderer/store/player/playProgress'
import { appSetting } from '@renderer/store/setting'
import { getMusicUrl, getPicPath, getLyricInfo } from '../music/index'
import { resolveAudioProxyUrl } from '@renderer/utils/audioProxy'
import { prefetchCachedLyricToRam, prefetchOnlineLyric } from '../music/online'
import { warmUpLyricConnections } from '../music/lyricProvider'
import { onWindowWake, recordForegroundActivity } from '@renderer/core/windowLifecycle'
import { filterList } from './utils'
import { requestMsg } from '@renderer/utils/message'
import { getRandom } from '@renderer/utils/index'
import { arrShuffle, parsePlayTimeInterval } from '@common/utils/common'
import { addListMusics, getListMusics } from '@renderer/store/list/action'
import { cancelPendingUnlike, markPendingUnlike } from '@renderer/store/library/pendingUnlike'
import { loveList } from '@renderer/store/list/state'
import { addDislikeInfo } from '@renderer/core/dislikeList'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

setTimeout(() => {
  warmUpLyricConnections()
}, 600)

onWindowWake(() => {
  warmUpLyricConnections()
})

export interface RustQueueTrack {
  id: string
  name: string
  singer: string
  albumName: string
  interval: string
  source: string
  meta: Record<string, any>
}

export interface RustPlayerFullState {
  active: boolean
  backgroundAdvanced: boolean
  currentTrack: RustQueueTrack | null
  currentListId: string | null
  listId: string | null
  playerPlayIndex: number
  playIndex: number
  isTempPlay: boolean
  tempPlayList: Array<{ listId: string | null, musicInfo: RustQueueTrack, isTempPlay: boolean }>
  picUrl: string
  snapshot: RustAudioSnapshot
}

const toQueueTrack = (item: LX.Music.MusicInfo | LX.Download.ListItem): RustQueueTrack => {
  if ('progress' in item) {
    const m = item.metadata.musicInfo
    return {
      id: item.id,
      name: m.name,
      singer: m.singer,
      albumName: m.meta?.albumName ?? '',
      interval: m.interval ?? '',
      source: 'local',
      meta: {
        ...(m.meta ?? {}),
        filePath: item.metadata.filePath,
      },
    }
  }
  return {
    id: item.id,
    name: item.name,
    singer: item.singer,
    albumName: item.meta?.albumName ?? '',
    interval: item.interval ?? '',
    source: item.source,
    meta: { ...(item.meta ?? {}) },
  }
}

const toMusicInfoFallback = (t: RustQueueTrack): LX.Music.MusicInfo => {
  const albumName = t.albumName || String(t.meta?.albumName ?? '')
  const songId: string | number = t.meta?.songId ?? t.id
  const baseMeta = {
    songId,
    albumName,
    picUrl: typeof t.meta?.picUrl === 'string' ? t.meta.picUrl : null,
  }
  if (t.source === 'local') {
    const info: LX.Music.MusicInfoLocal = {
      id: t.id,
      name: t.name,
      singer: t.singer,
      source: 'local',
      interval: t.interval || null,
      meta: {
        ...baseMeta,
        filePath: String(t.meta?.filePath ?? ''),
        ext: String(t.meta?.ext ?? 'mp3'),
      },
    }
    return info
  }
  const onlineBaseMeta: LX.Music.MusicInfoMeta_online = {
    ...baseMeta,
    albumId: t.meta?.albumId,
    qualitys: Array.isArray(t.meta?.qualitys) ? t.meta.qualitys : [],
    _qualitys: t.meta?._qualitys ?? {},
  }
  switch (t.source) {
    case 'kg': {
      const info: LX.Music.MusicInfo_kg = {
        id: t.id,
        name: t.name,
        singer: t.singer,
        source: 'kg',
        interval: t.interval || null,
        meta: {
          ...onlineBaseMeta,
          qualitys: Array.isArray(t.meta?.qualitys) ? t.meta.qualitys : [],
          _qualitys: t.meta?._qualitys ?? {},
          hash: String(t.meta?.hash ?? ''),
          albumAudioId: t.meta?.albumAudioId,
        },
      }
      return info
    }
    case 'tx': {
      const info: LX.Music.MusicInfo_tx = {
        id: t.id,
        name: t.name,
        singer: t.singer,
        source: 'tx',
        interval: t.interval || null,
        meta: {
          ...onlineBaseMeta,
          strMediaMid: String(t.meta?.strMediaMid ?? ''),
          id: typeof t.meta?.id === 'number' ? t.meta.id : undefined,
          albumMid: t.meta?.albumMid,
        },
      }
      return info
    }
    case 'mg': {
      const info: LX.Music.MusicInfo_mg = {
        id: t.id,
        name: t.name,
        singer: t.singer,
        source: 'mg',
        interval: t.interval || null,
        meta: {
          ...onlineBaseMeta,
          copyrightId: String(t.meta?.copyrightId ?? songId),
          lrcUrl: t.meta?.lrcUrl,
          mrcUrl: t.meta?.mrcUrl,
          trcUrl: t.meta?.trcUrl,
        },
      }
      return info
    }
    default: {
      const info: LX.Music.MusicInfo_online_common = {
        id: t.id,
        name: t.name,
        singer: t.singer,
        source: t.source === 'wy' ? 'wy' : 'kw',
        interval: t.interval || null,
        meta: onlineBaseMeta,
      }
      return info
    }
  }
}

let lastSyncedListRevision = -1
let lastSyncedListId: string | null = null
let pendingWakeTrack: LX.Music.MusicInfo | LX.Download.ListItem | null = null
let queueSyncEnabled = false

export const setQueueSyncEnabled = (enabled: boolean) => {
  queueSyncEnabled = enabled
}

export const syncQueueToRust = (forceList = false) => {
  if (!hasTauri() || !queueSyncEnabled) return
  const listChanged = forceList ||
    playerListRevision.value !== lastSyncedListRevision ||
    playInfo.playerListId !== lastSyncedListId
  if (listChanged) {
    lastSyncedListRevision = playerListRevision.value
    lastSyncedListId = playInfo.playerListId
  }

  const payload: Record<string, any> = {
    listId: playInfo.playerListId ?? '',
    listRevision: playerListRevision.value,
    playerPlayIndex: playInfo.playerPlayIndex,
    playIndex: playInfo.playIndex,
    tempPlayList: tempPlayList.map(item => ({
      listId: item.listId,
      musicInfo: toQueueTrack(item.musicInfo),
      isTempPlay: item.isTempPlay,
    })),
    currentTrack: playMusicInfo.musicInfo ? toQueueTrack(playMusicInfo.musicInfo) : undefined,
    currentListId: playMusicInfo.listId ?? '',
    isTempPlay: playMusicInfo.isTempPlay,
    picUrl: _musicInfo.pic ?? '',
    togglePlayMethod: appSetting['player.togglePlayMethod'],
    playQuality: appSetting['player.playQuality'],
    qualityList: qualityList.value,
  }
  if (listChanged) {
    payload.playerList = playerList.map(toQueueTrack)
  }
  void invoke('player_sync_queue', { payload }).catch((err) => {
    console.warn('[player] player_sync_queue failed:', err)
  })
}

export const hydrateWakeState = async(): Promise<boolean> => {
  if (!hasTauri()) return false
  let fullState: RustPlayerFullState
  try {
    fullState = await invoke<RustPlayerFullState>('player_get_full_state')
  } catch {
    return false
  }
  if (!fullState?.active || !fullState.currentTrack) return false

  if (appSetting['player.volume'] !== fullState.snapshot.volume) {
    appSetting['player.volume'] = fullState.snapshot.volume
  }
  if (appSetting['player.isMute'] !== fullState.snapshot.muted) {
    appSetting['player.isMute'] = fullState.snapshot.muted
  }
  const userRate = fullState.snapshot.userPlaybackRate
  const playbackRate = typeof userRate === 'number' && Number.isFinite(userRate) && userRate > 0
    ? userRate
    : fullState.snapshot.playbackRate
  if (Number.isFinite(playbackRate) && playbackRate > 0 && appSetting['player.playbackRate'] !== playbackRate) {
    appSetting['player.playbackRate'] = playbackRate
  }

  const rawListId = fullState.listId && fullState.listId.length > 0 ? fullState.listId : null
  const rawCurListId = fullState.currentListId && fullState.currentListId.length > 0 ? fullState.currentListId : null
  const targetListId = rawListId ?? rawCurListId
  setPlayListId(targetListId)
  const sourceList = targetListId ? await getListMusics(targetListId) : []
  if (sourceList.length) {
    setPlayerList([...sourceList])
  }

  const findTrack = (id: string, listId?: string | null) => {
    const fromPlayer = playerList.find(m => m.id === id)
    if (fromPlayer) return fromPlayer
    if (listId) {
      const l = getList(listId)
      const f = l.find(m => m.id === id)
      if (f) return f
    }
    return null
  }

  tempPlayList.splice(0, tempPlayList.length)
  for (const item of fullState.tempPlayList ?? []) {
    const found = findTrack(item.musicInfo.id, item.listId) ?? toMusicInfoFallback(item.musicInfo)
    tempPlayList.push({
      listId: item.listId,
      musicInfo: found,
      isTempPlay: item.isTempPlay,
    })
  }

  const curListId = fullState.currentListId ?? targetListId
  const matched = findTrack(fullState.currentTrack.id, curListId) ?? toMusicInfoFallback(fullState.currentTrack)

  setPlayMusicInfo(curListId, matched, fullState.isTempPlay)
  hydrateAudioSnapshot(fullState.snapshot)
  setProgress(
    Math.max(0, fullState.snapshot.positionMs / 1000),
    Math.max(0, fullState.snapshot.durationMs / 1000),
  )
  if (fullState.playerPlayIndex >= 0) {
    const matchedIdx = playerList.findIndex(m => m.id === matched.id)
    playInfo.playerPlayIndex = matchedIdx >= 0 ? matchedIdx : fullState.playerPlayIndex
  }
  if (fullState.playIndex >= 0) {
    playInfo.playIndex = fullState.playIndex
  }
  setPlay(fullState.snapshot.status === 'playing')
  if (fullState.picUrl) {
    setMusicInfo({ pic: fullState.picUrl })
  }
  pendingWakeTrack = matched
  return true
}

export const loadWakeTrackMedia = () => {
  const track = pendingWakeTrack
  pendingWakeTrack = null
  if (!track) return
  const activeId = track.id
  if (!_musicInfo.pic) {
    void getPicPath({ musicInfo: track, listId: playMusicInfo.listId }).then((url: string) => {
      if (activeId !== playMusicInfo.musicInfo?.id || url === _musicInfo.pic) return
      setMusicInfo({ pic: url })
      window.app_event.picUpdated()
    }).catch(_ => _)
  }
  loadTrackLyric(track)
  scheduleNextTrackPrefetch(activeId)
}

let gettingUrlId = ''
const createGettingUrlId = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem) => {
  const tInfo = 'progress' in musicInfo ? musicInfo.metadata.musicInfo.meta.toggleMusicInfo : musicInfo.meta.toggleMusicInfo
  return `${musicInfo.id}_${tInfo?.id ?? ''}`
}
const createDelayNextTimeout = (delay: number) => {
  let timeout: NodeJS.Timeout | null
  const clearDelayNextTimeout = () => {
    // console.log(this.timeout)
    if (timeout) {
      clearTimeout(timeout)
      timeout = null
    }
  }

  const addDelayNextTimeout = () => {
    clearDelayNextTimeout()
    timeout = setTimeout(() => {
      timeout = null
      if (window.lx.isPlayedStop) return
      console.warn('delay next timeout timeout', delay)
      void playNext(true)
    }, delay)
  }

  return {
    clearDelayNextTimeout,
    addDelayNextTimeout,
  }
}
const { addDelayNextTimeout, clearDelayNextTimeout } = createDelayNextTimeout(5000)
const { addDelayNextTimeout: addLoadTimeout, clearDelayNextTimeout: clearLoadTimeout } = createDelayNextTimeout(100000)

/**
 * 检查音乐信息是否已更改
 */
const diffCurrentMusicInfo = (curMusicInfo: LX.Music.MusicInfo | LX.Download.ListItem): boolean => {
  // return curMusicInfo !== playMusicInfo.musicInfo || isPlay.value
  return gettingUrlId != createGettingUrlId(curMusicInfo) || curMusicInfo.id != playMusicInfo.musicInfo?.id || isPlay.value
}

let cancelDelayRetry: (() => void) | null = null
const delayRetry = async(musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, isRefresh = false): Promise<string | null> => {
  // if (cancelDelayRetry) cancelDelayRetry()
  return new Promise<string | null>((resolve, reject) => {
    const time = getRandom(2, 6)
    setAllStatus(window.i18n.t('player__getting_url_delay_retry', { time }))
    const tiemout = setTimeout(() => {
      getMusicPlayUrl(musicInfo, isRefresh, true).then((result) => {
        cancelDelayRetry = null
        resolve(result)
      }).catch(async(err: any) => {
        cancelDelayRetry = null
        reject(err)
      })
    }, time * 1000)
    cancelDelayRetry = () => {
      clearTimeout(tiemout)
      cancelDelayRetry = null
      resolve(null)
    }
  })
}
const getMusicPlayUrl = async(musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, isRefresh = false, isRetryed = false): Promise<string | null> => {
  // this.musicInfo.url = await getMusicPlayUrl(targetSong, type)
  setAllStatus(window.i18n.t('player__getting_url'))
  if (appSetting['player.autoSkipOnError']) addLoadTimeout()

  // const type = getPlayType(appSetting['player.highQuality'], musicInfo)
  let toggleMusicInfo = ('progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo).meta.toggleMusicInfo

  return (toggleMusicInfo ? getMusicUrl({
    musicInfo: toggleMusicInfo,
    isRefresh,
    allowToggleSource: false,
  }) : Promise.reject(new Error('not found'))).catch(async() => {
    return getMusicUrl({
      musicInfo,
      isRefresh,
      onToggleSource(mInfo) {
        if (diffCurrentMusicInfo(musicInfo)) return
        setAllStatus(window.i18n.t('toggle_source_try'))
      },
    })
  }).then(url => {
    if (window.lx.isPlayedStop || diffCurrentMusicInfo(musicInfo)) return null

    return url
  // eslint-disable-next-line @typescript-eslint/promise-function-async
  }).catch(err => {
    // console.log('err', err.message)
    if (window.lx.isPlayedStop ||
      diffCurrentMusicInfo(musicInfo) ||
      err.message == requestMsg.cancelRequest) return null

    if (err.message == requestMsg.tooManyRequests) return delayRetry(musicInfo, isRefresh)

    if (!isRetryed) return getMusicPlayUrl(musicInfo, isRefresh, true)

    throw err
  })
}

export const setMusicUrl = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, isRefresh?: boolean) => {
  // if (appSetting['player.autoSkipOnError']) addLoadTimeout()
  if (!diffCurrentMusicInfo(musicInfo)) return
  if (cancelDelayRetry) cancelDelayRetry()
  const reqId = createGettingUrlId(musicInfo)
  gettingUrlId = reqId
  void getMusicPlayUrl(musicInfo, isRefresh).then(async(url) => {
    if (!url) return
    const resolvedUrl = await resolveAudioProxyUrl(url)
    if (window.lx.isPlayedStop || gettingUrlId !== reqId || musicInfo.id != playMusicInfo.musicInfo?.id) return
    setResource(resolvedUrl)
  }).catch((err: any) => {
    console.log(err)
    setAllStatus(err.message)
    window.app_event.error()
    if (appSetting['player.autoSkipOnError']) addDelayNextTimeout()
  }).finally(() => {
    if (musicInfo === playMusicInfo.musicInfo) {
      gettingUrlId = ''
      clearLoadTimeout()
    }
  })
}

let lyricLoadSeq = 0

const getLyricTrackMeta = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem) => {
  if ('progress' in musicInfo) {
    return {
      source: musicInfo.metadata.musicInfo.source,
      id: musicInfo.id,
    }
  }
  return {
    source: musicInfo.source,
    id: musicInfo.id,
  }
}

const isCurrentLyricTrack = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem) => {
  const current = playMusicInfo.musicInfo
  if (!current) return false
  const target = getLyricTrackMeta(musicInfo)
  const active = getLyricTrackMeta(current)
  return target.id == active.id && target.source == active.source
}

const applyPlayerLyric = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, lyricInfo: LX.Player.LyricInfo, seq: number) => {
  if (seq !== lyricLoadSeq) return
  if (!isCurrentLyricTrack(musicInfo)) return
  if (
    _musicInfo.id == musicInfo.id &&
    _musicInfo.lrc == lyricInfo.lyric &&
    _musicInfo.tlrc == lyricInfo.tlyric &&
    _musicInfo.lxlrc == lyricInfo.lxlyric &&
    _musicInfo.rlrc == lyricInfo.rlyric &&
    _musicInfo.ttml == (lyricInfo.ttml ?? null) &&
    _musicInfo.lyricProvider == (lyricInfo.provider ?? null) &&
    _musicInfo.isLyricOverride == lyricInfo.isOverride
  ) {
    return
  }
  setMusicInfo({
    lrc: lyricInfo.lyric,
    tlrc: lyricInfo.tlyric,
    lxlrc: lyricInfo.lxlyric,
    rlrc: lyricInfo.rlyric,
    ttml: lyricInfo.ttml ?? null,
    rawlrc: lyricInfo.isOverride ? (lyricInfo.rawlrcInfo.lyric || null) : null,
    lyricProvider: lyricInfo.provider ?? null,
    isLyricOverride: lyricInfo.isOverride,
  })
  window.app_event.lyricUpdated()
}

const loadTrackLyric = (musicInfo: LX.Music.MusicInfo | LX.Download.ListItem) => {
  const seq = ++lyricLoadSeq
  setLyricLoading(true)
  void getLyricInfo({ musicInfo }).then((lyricInfo) => {
    if (seq !== lyricLoadSeq || !isCurrentLyricTrack(musicInfo)) return
    applyPlayerLyric(musicInfo, lyricInfo, seq)
    setLyricLoading(false)
  }).catch((err) => {
    console.log(err)
    if (seq !== lyricLoadSeq || !isCurrentLyricTrack(musicInfo)) return
    setLyricLoading(false)
    if (_musicInfo.lrc || _musicInfo.ttml) return
    setAllStatus(window.i18n.t('lyric__load_error'))
  })
}

// 恢复上次播放的状态
const handleRestorePlay = async(restorePlayInfo: LX.Player.SavedPlayInfo) => {
  const sourceList = getList(restorePlayInfo.listId)
  if (sourceList.length) {
    if (appSetting['player.togglePlayMethod'] == 'random' && restorePlayInfo.index >= 0 && restorePlayInfo.index < sourceList.length) {
      const listCopy = [...sourceList]
      const [selected] = listCopy.splice(restorePlayInfo.index, 1)
      arrShuffle(listCopy)
      setPlayerList([selected, ...listCopy])
    } else {
      setPlayerList([...sourceList])
    }
  }
  const musicInfo = playMusicInfo.musicInfo
  if (!musicInfo) {
    setLyricLoading(false)
    return
  }
  warmUpLyricConnections()

  setImmediate(() => {
    if (musicInfo.id != playMusicInfo.musicInfo?.id) return
    window.app_event.setProgress(appSetting['player.isSavePlayTime'] ? restorePlayInfo.time : 0, restorePlayInfo.maxTime)
    window.app_event.pause()
  })


  void getPicPath({ musicInfo, listId: playMusicInfo.listId }).then((url: string) => {
    if (musicInfo.id != playMusicInfo.musicInfo?.id || url == _musicInfo.pic) return
    setMusicInfo({ pic: url })
    window.app_event.picUpdated()
  }).catch(_ => _)

  loadTrackLyric(musicInfo)
}


let prefetchTimer: ReturnType<typeof setTimeout> | null = null
let onlineLyricPrefetchTimer: ReturnType<typeof setTimeout> | null = null

const scheduleNextTrackPrefetch = (activeId: string) => {
  if (prefetchTimer) {
    clearTimeout(prefetchTimer)
    prefetchTimer = null
  }
  if (onlineLyricPrefetchTimer) {
    clearTimeout(onlineLyricPrefetchTimer)
    onlineLyricPrefetchTimer = null
  }
  prefetchTimer = setTimeout(() => {
    prefetchTimer = null
    if (playMusicInfo.musicInfo?.id !== activeId) return
    void getNextPlayMusicInfo().then(nextInfo => {
      if (!nextInfo || playMusicInfo.musicInfo?.id !== activeId) return
      const target = 'progress' in nextInfo.musicInfo ? null : nextInfo.musicInfo
      if (!target || target.source === 'local') return
      void prefetchCachedLyricToRam(target)
      onlineLyricPrefetchTimer = setTimeout(() => {
        onlineLyricPrefetchTimer = null
        if (playMusicInfo.musicInfo?.id !== activeId) return
        void prefetchOnlineLyric(target)
      }, 1200)
    }).catch(() => {})
  }, 450)
}

// 处理音乐播放
const handlePlay = () => {
  window.lx.isPlayedStop &&= false

  resetRandomNextMusicInfo()
  if (window.lx.restorePlayInfo) {
    void handleRestorePlay(window.lx.restorePlayInfo)
    window.lx.restorePlayInfo = null
    return
  }
  const musicInfo = playMusicInfo.musicInfo

  if (!musicInfo) return

  setStop()
  window.app_event.pause()
  recordForegroundActivity('track')

  warmUpLyricConnections()
  clearDelayNextTimeout()
  clearLoadTimeout()

  setMusicUrl(musicInfo)

  void getPicPath({ musicInfo, listId: playMusicInfo.listId }).then((url: string) => {
    if (musicInfo.id != playMusicInfo.musicInfo?.id || url == _musicInfo.pic) return
    setMusicInfo({ pic: url })
    window.app_event.picUpdated()
  }).catch(_ => _)

  loadTrackLyric(musicInfo)
  scheduleNextTrackPrefetch(musicInfo.id)
}

let gaplessTransitioning = false
let seamlessTransitionStartTime = 0
export const isGaplessTransitioning = () => gaplessTransitioning
export const getSeamlessTransitionStartTime = () => seamlessTransitionStartTime

export const applyGaplessTransition = (targetInfo: LX.Player.PlayMusicInfo, durationSec?: number, startTimeSec = 0): void => {
  const safeStart = Number.isFinite(startTimeSec) && startTimeSec > 0 ? startTimeSec : 0
  const { listId, musicInfo, isTempPlay } = targetInfo
  lastTrackSwitchDir.value = 'next'
  window.lx.isPlayedStop = false
  resetRandomNextMusicInfo()
  clearDelayNextTimeout()
  clearLoadTimeout()
  if (cancelDelayRetry) cancelDelayRetry()
  gettingUrlId = ''

  // Guard seamless handoff across tempPlayList removal, playIndex update, and musicToggled
  // so frontend preload/progress listeners do not cancel an in-flight AutoMix overlap.
  seamlessTransitionStartTime = safeStart
  gaplessTransitioning = true
  try {
    if (isTempPlay) {
      const head = tempPlayList[0]
      if (head?.musicInfo.id === musicInfo.id && head.listId === listId) removeTempPlayList(0)
    }

    setPlayMusicInfo(listId, musicInfo, isTempPlay)
  } finally {
    gaplessTransitioning = false
    seamlessTransitionStartTime = 0
  }
  setPlay(!isPaused())
  setAllStatus('')
  const track = 'progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo
  setProgress(safeStart, durationSec != null && Number.isFinite(durationSec) && durationSec > 0
    ? durationSec
    : parsePlayTimeInterval(track.interval))
  recordForegroundActivity('track')
  warmUpLyricConnections()

  void getPicPath({ musicInfo, listId }).then((url: string) => {
    if (musicInfo.id !== playMusicInfo.musicInfo?.id || url === _musicInfo.pic) return
    setMusicInfo({ pic: url })
    window.app_event.picUpdated()
  }).catch(_ => _)

  loadTrackLyric(musicInfo)
  scheduleNextTrackPrefetch(musicInfo.id)
  syncQueueToRust(true)
  if (!isPaused()) window.app_event.play()
}

/**
 * 获取当前播放队列（独立于来源列表）
 */
export const getPlayerList = (): Array<LX.Music.MusicInfo | LX.Download.ListItem> => {
  if (playerList.length) return playerList
  if (playInfo.playerListId) {
    const list = getList(playInfo.playerListId)
    if (list.length) {
      setPlayerList([...list])
      return playerList
    }
  }
  return []
}

/**
 * 随机打乱播放队列（保持当前播放歌曲置顶或指定歌曲置顶）
 * 每次调用均产生完全不同的随机顺序
 */
export const shufflePlayerList = (currentMusicId?: string | null) => {
  if (playedList.length) clearPlayedList()
  const current = getPlayerList()
  if (current.length <= 1) return
  const curId = currentMusicId ?? playMusicInfo.musicInfo?.id
  const curIndex = curId ? current.findIndex(m => m.id === curId) : -1
  if (curIndex > -1) {
    const listCopy = [...current]
    const [selected] = listCopy.splice(curIndex, 1)
    if (tempPlayList.length) {
      const tempIds = new Set(tempPlayList.map(t => t.musicInfo.id))
      const tempMusics: Array<LX.Music.MusicInfo | LX.Download.ListItem> = []
      const restMusics: Array<LX.Music.MusicInfo | LX.Download.ListItem> = []
      for (const m of listCopy) {
        if (tempIds.has(m.id)) tempMusics.push(m)
        else restMusics.push(m)
      }
      arrShuffle(restMusics)
      setPlayerList([selected, ...tempMusics, ...restMusics])
    } else {
      arrShuffle(listCopy)
      setPlayerList([selected, ...listCopy])
    }
    playInfo.playerPlayIndex = 0
  } else {
    const listCopy = [...current]
    arrShuffle(listCopy)
    setPlayerList(listCopy)
  }
  updatePlayIndex()
}

/**
 * 切换播放模式时联动更新播放队列
 */
export const handleTogglePlayMethodChange = (newMode: LX.AppSetting['player.togglePlayMethod'], oldMode?: LX.AppSetting['player.togglePlayMethod']) => {
  if (newMode == 'random') {
    shufflePlayerList()
  } else if (oldMode == 'random' && playInfo.playerListId) {
    const sourceList = getList(playInfo.playerListId)
    if (sourceList.length) {
      if (tempPlayList.length) {
        const tempIds = new Set(tempPlayList.map(t => t.musicInfo.id))
        const sourceCopy = sourceList.filter(m => !tempIds.has(m.id))
        const curId = playMusicInfo.musicInfo?.id
        const curIdx = curId ? sourceCopy.findIndex(m => m.id === curId) : -1
        if (curIdx >= 0) {
          sourceCopy.splice(curIdx + 1, 0, ...tempPlayList.map(t => t.musicInfo))
        } else {
          sourceCopy.unshift(...tempPlayList.map(t => t.musicInfo))
        }
        setPlayerList(sourceCopy)
      } else {
        setPlayerList([...sourceList])
      }
      updatePlayIndex()
    }
  }
}

/**
 * 直接播放播放队列内的指定位置歌曲（不重载或重置播放队列）
 */
export const playFromPlayerList = (index: number) => {
  const currentList = getPlayerList()
  const targetMusic = currentList[index]
  if (!targetMusic) return
  setPlayMusicInfo(playMusicInfo.listId, targetMusic)
  playInfo.playerPlayIndex = index
  if (playMusicInfo.listId) {
    const sourceList = getList(playMusicInfo.listId)
    playInfo.playIndex = sourceList.findIndex(m => m.id == targetMusic.id)
  }
  if (tempPlayList.length) {
    for (let i = tempPlayList.length - 1; i >= 0; i--) {
      const idx = playerList.findIndex(m => m.id === tempPlayList[i].musicInfo.id)
      if (idx <= index) {
        tempPlayList.splice(i, 1)
      }
    }
  }
  handlePlay()
}

/**
 * 播放列表内歌曲
 * @param listId 列表id
 * @param id 歌曲id
 */
export const playListById = (listId: string, id: string) => {
  setPlayListId(listId)
  // pause()
  const sourceList = getList(listId)
  const foundIndex = sourceList.findIndex(m => m.id == id)
  if (foundIndex < 0) return
  const musicInfo = sourceList[foundIndex]
  if (appSetting['player.togglePlayMethod'] == 'random') {
    const listCopy = [...sourceList]
    const [selected] = listCopy.splice(foundIndex, 1)
    arrShuffle(listCopy)
    setPlayerList([selected, ...listCopy])
  } else {
    setPlayerList([...sourceList])
  }
  setPlayMusicInfo(listId, musicInfo)
  clearPlayedList()
  clearTempPlayeList()
  handlePlay()
}

/**
 * 播放列表内歌曲
 * @param listId 列表id
 * @param index 播放的歌曲位置
 */
export const playList = (listId: string, index: number) => {
  setPlayListId(listId)
  // pause()
  const sourceList = getList(listId)
  const targetMusic = sourceList[index]
  if (!targetMusic) return
  if (appSetting['player.togglePlayMethod'] == 'random') {
    const listCopy = [...sourceList]
    const [selected] = listCopy.splice(index, 1)
    arrShuffle(listCopy)
    setPlayerList([selected, ...listCopy])
  } else {
    setPlayerList([...sourceList])
  }
  setPlayMusicInfo(listId, targetMusic)
  clearPlayedList()
  clearTempPlayeList()
  handlePlay()
}

const handleToggleStop = () => {
  stop()
  setTimeout(() => {
    setPlayMusicInfo(null, null)
  })
}

const randomNextMusicInfo = {
  info: null as LX.Player.PlayMusicInfo | null,
  // index: -1,
}
export const resetRandomNextMusicInfo = () => {
  if (randomNextMusicInfo.info) {
    randomNextMusicInfo.info = null
    // randomNextMusicInfo.index = -1
  }
}

const findValidPlayedIndex = (
  currentList: Array<LX.Music.MusicInfo | LX.Download.ListItem>,
  currentListId: string,
  currentId: string | undefined,
  direction: 1 | -1,
): number => {
  if (!playedList.length || !currentId) return -1
  const currentPlayedIdx = playedList.findIndex(m => m.musicInfo.id === currentId)
  if (currentPlayedIdx < 0) return -1
  let currentListIds: Set<string> | null = null
  let index = currentPlayedIdx + direction
  while (index >= 0 && index < playedList.length) {
    const item = playedList[index]
    if (item.listId == currentListId) {
      if (!currentListIds) currentListIds = new Set(currentList.map(m => m.id))
      if (!currentListIds.has(item.musicInfo.id)) {
        removePlayedList(index)
        if (direction < 0) index--
        continue
      }
    }
    return index
  }
  return -1
}

const getCurrentTrackIdForPlayedList = (currentList: Array<LX.Music.MusicInfo | LX.Download.ListItem>): string | undefined => {
  if (!playMusicInfo.musicInfo) return undefined
  if (playMusicInfo.isTempPlay) {
    return currentList[playInfo.playerPlayIndex]?.id
  }
  return playMusicInfo.musicInfo.id
}

export const getNextPlayMusicInfo = async(): Promise<LX.Player.PlayMusicInfo | null> => {
  if (tempPlayList.length) { // 如果稍后播放列表存在歌曲则直接播放改列表的歌曲
    const playMusicInfo = tempPlayList[0]
    return playMusicInfo
  }

  if (playMusicInfo.musicInfo == null) return null

  if (randomNextMusicInfo.info) return randomNextMusicInfo.info

  // console.log(playInfo.playerListId)
  const currentListId = playInfo.playerListId
  if (!currentListId) return null
  const currentList = getPlayerList()

  const playedIdx = findValidPlayedIndex(currentList, currentListId, getCurrentTrackIdForPlayedList(currentList), 1)
  if (playedIdx > -1) return playedList[playedIdx]
  // const isCheckFile = findNum > 2 // 针对下载列表，如果超过两次都碰到无效歌曲，则过滤整个列表内的无效歌曲
  let { filteredList, playerIndex } = await filterList({ // 过滤已播放歌曲
    listId: currentListId,
    list: currentList,
    playedList,
    playerMusicInfo: currentList[playInfo.playerPlayIndex],
    isNext: true,
  })

  if (!filteredList.length) return null
  // let currentIndex: number = filteredList.indexOf(currentList[playInfo.playerPlayIndex])
  if (playerIndex == -1 && filteredList.length) playerIndex = 0
  let nextIndex = playerIndex

  let togglePlayMethod = appSetting['player.togglePlayMethod']
  switch (togglePlayMethod) {
    case 'listLoop':
    case 'random':
      nextIndex = playerIndex === filteredList.length - 1 ? 0 : playerIndex + 1
      break
    case 'list':
      nextIndex = playerIndex === filteredList.length - 1 ? -1 : playerIndex + 1
      break
    case 'singleLoop':
      break
    default:
      return null
  }
  if (nextIndex < 0) return null

  return {
    musicInfo: filteredList[nextIndex],
    listId: currentListId,
    isTempPlay: false,
  }
}

const handlePlayNext = (playMusicInfo: LX.Player.PlayMusicInfo) => {
  // pause()
  setPlayMusicInfo(playMusicInfo.listId, playMusicInfo.musicInfo, playMusicInfo.isTempPlay)
  handlePlay()
}
/**
 * 下一曲
 * @param isAutoToggle 是否自动切换
 * @returns
 */
export const playNext = async(isAutoToggle = false): Promise<void> => {
  lastTrackSwitchDir.value = 'next'
  console.log('skip next', isAutoToggle)
  if (tempPlayList.length) { // 如果稍后播放列表存在歌曲则直接播放改列表的歌曲
    const playMusicInfo = tempPlayList[0]
    removeTempPlayList(0)
    handlePlayNext(playMusicInfo)
    console.log('play temp list')
    return
  }

  if (playMusicInfo.musicInfo == null) {
    handleToggleStop()
    console.log('musicInfo empty')
    return
  }

  // console.log(playInfo.playerListId)
  const currentListId = playInfo.playerListId
  if (!currentListId) {
    handleToggleStop()
    console.log('currentListId empty')
    return
  }
  const currentList = getPlayerList()

  const playedIdx = findValidPlayedIndex(currentList, currentListId, getCurrentTrackIdForPlayedList(currentList), 1)
  if (playedIdx > -1) {
    handlePlayNext(playedList[playedIdx])
    console.log('play played list')
    return
  }
  // const isCheckFile = findNum > 2 // 针对下载列表，如果超过两次都碰到无效歌曲，则过滤整个列表内的无效歌曲
  let { filteredList, playerIndex } = await filterList({ // 过滤已播放歌曲
    listId: currentListId,
    list: currentList,
    playedList,
    playerMusicInfo: currentList[playInfo.playerPlayIndex],
    isNext: true,
  })

  if (!filteredList.length) {
    handleToggleStop()
    console.log('filtered list empty')
    return
  }
  // let currentIndex: number = filteredList.indexOf(currentList[playInfo.playerPlayIndex])
  if (playerIndex == -1 && filteredList.length) playerIndex = 0
  let nextIndex = playerIndex

  let togglePlayMethod = appSetting['player.togglePlayMethod']
  if (!isAutoToggle) {
    switch (togglePlayMethod) {
      case 'list':
      case 'singleLoop':
      case 'none':
        togglePlayMethod = 'listLoop'
    }
  }
  switch (togglePlayMethod) {
    case 'listLoop':
    case 'random':
      nextIndex = playerIndex === filteredList.length - 1 ? 0 : playerIndex + 1
      break
    case 'list':
      nextIndex = playerIndex === filteredList.length - 1 ? -1 : playerIndex + 1
      break
    case 'singleLoop':
      break
    default:
      nextIndex = -1
      console.log('stop toggle play', togglePlayMethod, isAutoToggle)
      return
  }
  if (nextIndex < 0) {
    console.log('next index empty')
    return
  }

  handlePlayNext({
    musicInfo: filteredList[nextIndex],
    listId: currentListId,
    isTempPlay: false,
  })
}

/**
 * 上一曲
 */
export const playPrev = async(isAutoToggle = false): Promise<void> => {
  lastTrackSwitchDir.value = 'prev'
  if (playMusicInfo.musicInfo == null) {
    handleToggleStop()
    return
  }

  const currentListId = playInfo.playerListId
  if (!currentListId) {
    handleToggleStop()
    return
  }
  const currentList = getPlayerList()

  const playedIdx = findValidPlayedIndex(currentList, currentListId, getCurrentTrackIdForPlayedList(currentList), -1)
  if (playedIdx > -1) {
    handlePlayNext(playedList[playedIdx])
    return
  }

  // const isCheckFile = findNum > 2
  let { filteredList, playerIndex } = await filterList({ // 过滤已播放歌曲
    listId: currentListId,
    list: currentList,
    playedList,
    playerMusicInfo: currentList[playInfo.playerPlayIndex],
    isNext: false,
  })
  if (!filteredList.length) {
    handleToggleStop()
    return
  }

  // let currentIndex = filteredList.indexOf(currentList[playInfo.playerPlayIndex])
  if (playerIndex == -1 && filteredList.length) playerIndex = 0
  let nextIndex = playerIndex
  let togglePlayMethod = appSetting['player.togglePlayMethod']
  if (!isAutoToggle) {
    switch (togglePlayMethod) {
      case 'list':
      case 'singleLoop':
      case 'none':
        togglePlayMethod = 'listLoop'
    }
  }
  switch (togglePlayMethod) {
    case 'random':
    case 'listLoop':
    case 'list':
      nextIndex = playerIndex === 0 ? filteredList.length - 1 : playerIndex - 1
      break
    case 'singleLoop':
      break
    default:
      nextIndex = -1
      return
  }
  if (nextIndex < 0) return

  handlePlayNext({
    musicInfo: filteredList[nextIndex],
    listId: currentListId,
    isTempPlay: false,
  })
}

/**
 * 恢复播放
 */
export const play = () => {
  window.lx.isPlayedStop &&= false
  if (playMusicInfo.musicInfo == null) return
  if (isEmpty()) {
    if (createGettingUrlId(playMusicInfo.musicInfo) != gettingUrlId) setMusicUrl(playMusicInfo.musicInfo)
    return
  }
  setPlayerPlay()
}

/**
 * 暂停播放
 */
export const pause = () => {
  setPause()
}

/**
 * 停止播放
 */
export const stop = () => {
  setStop()
  setTimeout(() => {
    window.app_event.stop()
  })
}

/**
 * 播放、暂停播放切换
 */
export const togglePlay = () => {
  window.lx.isPlayedStop &&= false
  if (isPlay.value) {
    pause()
  } else {
    play()
  }
}

/**
 * 收藏当前播放的歌曲
 */
export const collectMusic = () => {
  if (!playMusicInfo.musicInfo) return
  const track = 'progress' in playMusicInfo.musicInfo ? playMusicInfo.musicInfo.metadata.musicInfo : playMusicInfo.musicInfo
  if (cancelPendingUnlike(track.id)) return
  void addListMusics(loveList.id, [track])
}

/**
 * 取消收藏当前播放的歌曲（延迟提交，避免播放中立即跳歌并提供反悔机会）
 */
export const uncollectMusic = () => {
  if (!playMusicInfo.musicInfo) return
  const track = 'progress' in playMusicInfo.musicInfo ? playMusicInfo.musicInfo.metadata.musicInfo : playMusicInfo.musicInfo
  markPendingUnlike(track.id)
}

/**
 * 不喜欢当前播放的歌曲
 */
export const dislikeMusic = async() => {
  if (!playMusicInfo.musicInfo) return
  const minfo = 'progress' in playMusicInfo.musicInfo ? playMusicInfo.musicInfo.metadata.musicInfo : playMusicInfo.musicInfo
  await addDislikeInfo([{ name: minfo.name, singer: minfo.singer }])
  await playNext(true)
}
