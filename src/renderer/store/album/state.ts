import { reactive, ref, markRaw } from '@common/utils/vueTools'
import music from '@renderer/utils/musicSdk'

/**
 * 专辑详情。结构与歌单详情基本一致，只是 info 多了几个专辑特有的字段
 * （各源能提供的不一样，取不到的就是 undefined，页面对应那一项不渲染）。
 */
export interface AlbumDetailInfo {
  list: LX.Music.MusicInfoOnline[]
  source: LX.OnlineSource
  total: number
  page: number
  limit: number
  key: string | null
  id: string
  info: {
    name?: string
    img?: string
    desc?: string
    author?: string
    play_count?: string
    publishTime?: string
    company?: string
    songCount?: string | number
    genre?: string
    lan?: string
    // 整张专辑是否 explicit
    explicit?: boolean
  }
  /**
   * explicit 曲目的 id 集合。
   *
   * 不走 music info 的 meta：`toNewMusicInfo` 只拷贝白名单字段，
   * 加进去就得改 `src/common` 并把这个纯展示用的标记落进 SQLite，不值当。
   * 这里在转换前把 id 摘出来，页面按 id 查。
   */
  explicitIds: Set<string>
  noItemLabel: string
}

// 能力探测：没实现专辑详情的源不允许跳转过来
export const sources: LX.OnlineSource[] = markRaw([])
for (const source of music.sources) {
  if (!music[source.id as LX.OnlineSource]?.album?.getAlbumDetail) continue
  sources.push(source.id as LX.OnlineSource)
}

export const albumDetailInfo = reactive<AlbumDetailInfo>({
  list: [],
  id: '',
  total: 0,
  page: 1,
  limit: 30,
  key: null,
  source: 'kw',
  info: {},
  explicitIds: new Set(),
  noItemLabel: '',
})

export const isVisibleAlbumDetail = ref(false)
