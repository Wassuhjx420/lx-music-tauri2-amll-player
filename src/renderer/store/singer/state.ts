import { reactive, ref, markRaw } from '@common/utils/vueTools'
import music from '@renderer/utils/musicSdk'
import type { ListInfo } from '@renderer/store/songList/state'

/**
 * 歌手信息。各源能给的不一样（tx 没有简介、kw 才有地区、mg 没有数量），
 * 取不到的就是 undefined，页面对应那一项不渲染。
 */
export interface SingerInfo {
  name?: string
  avatar?: string
  desc?: string | null
  country?: string | null
  songCount?: string | number
  albumCount?: string | number
}

/**
 * 歌手详情。两个板块（热门歌曲 / 专辑）各自持有独立的 noItemLabel，
 * 一个源的某个板块挂了不会把另一个板块也拖成失败态。
 */
export interface SingerDetailInfo {
  id: string
  // 歌手名。路由是按名字走的（music info 里没有歌手 id），
  // 这里保留它，kw/mg 的近似实现要靠它做过滤。
  name: string
  source: LX.OnlineSource
  key: string | null
  info: SingerInfo
  songList: LX.Music.MusicInfoOnline[]
  // 热门歌曲中 explicit 曲目的 id 集合。去重前从 SDK 原始数据截图。
  songExplicitIds: Set<string>
  songNoItemLabel: string
  // 直接喂给 <song-list> 的卡片网格，所以用它认识的 ListInfo 形状
  albumInfo: Omit<ListInfo, 'source'>
}

// 能力探测：没实现歌手歌曲的源不允许跳转过来
export const sources: LX.OnlineSource[] = markRaw([])
for (const source of music.sources) {
  if (!music[source.id as LX.OnlineSource]?.singer?.getSongList) continue
  sources.push(source.id as LX.OnlineSource)
}

export const singerDetailInfo = reactive<SingerDetailInfo>({
  id: '',
  name: '',
  source: 'kw',
  key: null,
  info: {},
  songList: [],
  songExplicitIds: new Set(),
  songNoItemLabel: '',
  albumInfo: {
    list: [],
    total: 0,
    page: 1,
    limit: 20,
    key: null,
    noItemLabel: '',
    // 歌手的专辑板块没有标签/排序，但 <song-list> 收的是完整的 ListInfo，补空值占位
    tagId: '',
    sortId: '',
  },
})

export const isVisibleSingerDetail = ref(false)
