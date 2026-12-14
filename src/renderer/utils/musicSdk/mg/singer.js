import { createHttpFetch } from './utils'
import musicSearch from './musicSearch'
import album from './album'

// mg 没有开放歌手维度的歌曲/专辑接口 —— querySingerInfo、querySingerSongs、
// querySingerAlbum、MIGUM3.0/singer 全部返回 299996「路由请求不支持」，
// m.music.migu.cn 的 cms_* 只返回 SPA 空壳 HTML。
// 能用的只有：歌手详情走 resourceinfo（resourceType 2002），
// 歌曲和专辑靠「按歌手名搜索再精确过滤」近似。
export default {
  limit_song: 50,
  limit_album: 20,

  async getInfo(id) {
    const body = await createHttpFetch(`http://app.c.nf.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do?resourceId=${id}&resourceType=2002`)
    const resource = body?.resource?.[0]
    if (!resource) throw new Error('get singer info failed.')

    // imgs 是 [{ imgSizeType: '01'|'02'|'03', img }]，03 最大
    const imgs = resource.imgs ?? []
    const avatar = imgs.find(i => i.imgSizeType == '03')?.img ?? imgs[0]?.img ?? ''

    return {
      id: String(resource.singerId ?? id),
      source: 'mg',
      info: {
        name: resource.singer,
        avatar,
        desc: resource.summary || resource.detail || null,
      },
    }
  },

  async search(text, page = 1, limit = 20) {
    const body = await createHttpFetch(`http://pd.musicapp.migu.cn/MIGUM2.0/v1.0/content/search_all.do?ua=Android_migu&version=5.0.1&text=${encodeURIComponent(text)}&pageNo=${page}&pageSize=${limit}&searchSwitch=${encodeURIComponent('{"singer":1}')}`)
    const data = body?.singerResultData
    if (!data) throw new Error('search singer failed.')

    // 这个接口的歌手项只有 id 和 name，没有头像和数量
    return {
      list: (data.result ?? []).map(item => ({
        id: String(item.id),
        name: item.name,
        author: '',
        img: '',
        time: '',
        total: '',
        play_count: '',
        desc: null,
        source: 'mg',
      })),
      limit,
      total: parseInt(data.totalCount) || 0,
      source: 'mg',
    }
  },

  // 近似实现：按歌手名做普通歌曲搜索，再按歌手精确过滤
  async getSongList(id, page = 1, limit = 50, name) {
    const artistName = name ?? (await this.getInfo(id)).info.name
    if (!artistName) throw new Error('get singer song list failed.')

    const result = await musicSearch.search(artistName, page, limit)
    const list = result.list.filter(item => String(item.singer).split('、').some(s => s.trim() == artistName))

    return {
      list,
      page,
      limit,
      total: list.length,
      source: 'mg',
    }
  },

  // 近似实现：复用专辑搜索（它已经滤掉了 resourceType 5 的数字专辑），
  // 再按歌手精确过滤。好在这个接口带 publishDate，仍然排得出「从新到旧」。
  async getAlbumList(id, page = 1, limit = 20, name) {
    const artistName = name ?? (await this.getInfo(id)).info.name
    if (!artistName) throw new Error('get singer album list failed.')

    const result = await album.search(artistName, page)
    const list = result.list
      .filter(item => String(item.author).split('、').some(s => s.trim() == artistName))
      .sort((a, b) => String(b.time ?? '').localeCompare(String(a.time ?? '')))

    return {
      list,
      page,
      limit,
      total: list.length,
      source: 'mg',
    }
  },
}
