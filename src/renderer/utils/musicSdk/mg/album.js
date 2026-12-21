import { createHttpFetch } from './utils'
import { filterMusicInfoList } from './musicInfo'
import { formatPlayCount } from '../../index'
import { parseExplicitName } from '../../explicit'

export default {
  /**
   * 通过AlbumId获取专辑
   * @param {*} id
   * @param {*} page
   */
  async getAlbumDetail(id, page = 1) {
    const [list, listInfo] = await Promise.all([
      createHttpFetch(`http://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/queryAlbumSong?albumId=${id}&pageNo=${page}`),
      this.getAlbumInfo(id),
    ])
    if (!list.songList) return Promise.reject(new Error('Get album list error.'))

    // 同 kg：共用的 musicInfo filter 不剥 explicit 文字，在专辑这一层补
    const songList = (filterMusicInfoList(list.songList) ?? []).map(item => ({ ...item, ...parseExplicitName(item.name) }))

    return {
      list: songList || [],
      page,
      limit: listInfo.total,
      total: listInfo.total,
      source: 'mg',
      info: {
        // mg 没有 explicit 字段，标记写在专辑名里（'Beautiful (International Version) [Explicit]'）
        ...parseExplicitName(listInfo.name),
        img: listInfo.image,
        desc: listInfo.desc,
        author: listInfo.author,
        play_count: listInfo.play_count,
        publishTime: listInfo.publishTime,
        company: listInfo.company,
        songCount: listInfo.total,
        lan: listInfo.lan,
      },
    }
  },

  // 该接口不认 pageSize，每页固定 20 条，只有 pageNo 有效
  limit_list: 20,
  async search(text, page = 1) {
    const body = await createHttpFetch(`http://pd.musicapp.migu.cn/MIGUM2.0/v1.0/content/search_all.do?ua=Android_migu&version=5.0.1&text=${encodeURIComponent(text)}&pageNo=${page}&pageSize=${this.limit_list}&searchSwitch=${encodeURIComponent('{"album":1}')}`)
    const data = body.albumResultData
    if (!data) return Promise.reject(new Error('Get album search list failed.'))

    // 结果里混着 resourceType 5 的数字专辑，它们的 id 用 queryAlbumSong 查不出曲目
    // （返回 data:{}），只有 2003 才是能打开的实体专辑，必须滤掉其余的。
    const list = (data.result ?? []).filter(item => item.resourceType == '2003')

    return {
      list: list.map(item => ({
        id: String(item.id),
        ...parseExplicitName(item.name),
        author: item.singer,
        img: item.imgItems?.length ? item.imgItems[0].img : '',
        time: item.publishDate,
        total: item.songNum,
        play_count: '',
        desc: null,
        source: 'mg',
      })),
      limit: this.limit_list,
      total: parseInt(data.totalCount) || 0,
      source: 'mg',
    }
  },
  /**
   * 通过AlbumId获取专辑信息
   * @param {*} id
   * @param {*} page
   */
  async getAlbumInfo(id) {
    const info = await createHttpFetch(`https://app.c.nf.migu.cn/MIGUM3.0/resource/album/v2.0?albumId=${id}`)
    if (!info) return Promise.reject(new Error('Get album info error.'))

    return {
      name: info.title,
      image: info.imgItems.length ? info.imgItems[0].img : null,
      desc: info.summary,
      author: info.singer,
      play_count: formatPlayCount(info.opNumItem.playNum),
      total: info.totalCount,
      publishTime: info.publishTime || info.publishDate,
      company: info.publishCorp || info.publishCompany,
      lan: info.language,
    }
  },
}
