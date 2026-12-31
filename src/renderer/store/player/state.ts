import { reactive, shallowReactive, ref } from '@common/utils/vueTools'

export interface PlayerMusicInfo {
  id: string | null
  pic: string | null
  lrc: string | null
  tlrc: string | null
  rlrc: string | null
  lxlrc: string | null
  ttml: string | null
  rawlrc: string | null
  lyricProvider: LX.Music.LyricProviderId | null
  isLyricOverride: boolean
  // url: string | null
  name: string
  singer: string
  album: string
}

export const musicInfo = window.lxData.musicInfo = reactive<PlayerMusicInfo>({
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
  // url: null,
  name: '',
  singer: '',
  album: '',
})

export interface AutoMixState {
  phase: 'idle' | 'analyzing' | 'ready' | 'mixing'
  strategy: 'gapless' | 'beatmatchBassSwap' | 'beatmatchFilterSweep' | 'smartEchoFade' | 'smartReverbFade' | 'smoothEnergyFade' | null
  fromBpm: number | null
  toBpm: number | null
  mixDurationMs: number | null
}

export const autoMixState = reactive<AutoMixState>({
  phase: 'idle',
  strategy: null,
  fromBpm: null,
  toBpm: null,
  mixDurationMs: null,
})

export const isPlay = ref(false)

export const lastTrackSwitchDir = ref<'next' | 'prev'>('next')

export const status = window.lxData.status = ref('')

export const statusText = ref('')

export const isShowPlayerDetail = ref(false)

export const isPlayerDetailCovered = ref(false)

export const isShowPlayComment = ref(false)

export const isShowLrcSelectContent = ref(false)

export const isShowPlayList = ref(false)

export const isLyricLoading = ref(false)

export const playMusicInfo = shallowReactive<{
  /**
   * 当前播放歌曲的列表 id
   */
  musicInfo: LX.Player.PlayMusicInfo['musicInfo'] | null
  /**
   * 当前播放歌曲的列表 id
   */
  listId: LX.Player.PlayMusicInfo['listId'] | null
  /**
   * 是否属于 “稍后播放”
   */
  isTempPlay: boolean
}>({
  listId: null,
  musicInfo: null,
  isTempPlay: false,
})
export const playInfo = shallowReactive<LX.Player.PlayInfo>({
  playIndex: -1,
  playerListId: null,
  playerPlayIndex: -1,
})


export const playedList = window.lxData.playedList = shallowReactive<LX.Player.PlayMusicInfo[]>([])

export const tempPlayList = shallowReactive<LX.Player.PlayMusicInfo[]>([])

export const playerList = window.lxData.playerList = shallowReactive<Array<LX.Music.MusicInfo | LX.Download.ListItem>>([])

export const playerListRevision = ref(0)

window.lxData.playInfo = playInfo
window.lxData.playMusicInfo = playMusicInfo
