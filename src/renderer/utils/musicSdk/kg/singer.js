import { getMusicInfosByList } from './musicInfo'
import { createHttpFetch } from './util'
import { parseExplicitName } from '../../explicit'

// createHttpFetch 会自动拆包：有 data 就给 data，info 是数组就给整个 body。
// 所以 singer/info 拿到的是 data 对象，singer/song 与 singer/album 拿到的是带 info/total 的 body。
export default {
  limit_song: 50,
  limit_album: 20,

  // kg 源某些歌曲在歌手没被 kg 收录时返回的歌手 id 为 0
  _assertId(id) {
    if (!id || id == 0) throw new Error('歌手不存在')
  },

  async getInfo(id) {
    this._assertId(id)
    const body = await createHttpFetch(`http://mobiles.kugou.com/api/v5/singer/info?singerid=${id}`)
    if (!body) throw new Error('get singer info failed.')

    return {
      id: String(body.singerid ?? id),
      source: 'kg',
      info: {
        name: body.singername,
        avatar: body.imgurl ? body.imgurl.replace('{size}', 480) : '',
        desc: body.intro || null,
        songCount: body.songcount,
        albumCount: body.albumcount,
      },
    }
  },

  async getSongList(id, page = 1, limit = 50) {
    this._assertId(id)
    const body = await createHttpFetch(`http://mobiles.kugou.com/api/v5/singer/song?singerid=${id}&page=${page}&pagesize=${limit}`)
    if (!body?.info) throw new Error('get singer song list failed.')

    const list = await getMusicInfosByList(body.info)
    return {
      list,
      page,
      limit,
      total: body.total,
      source: 'kg',
    }
  },

  // 该接口返回的专辑已经按发行时间倒序，不用再排
  async getAlbumList(id, page = 1, limit = 20) {
    this._assertId(id)
    const body = await createHttpFetch(`http://mobiles.kugou.com/api/v5/singer/album?singerid=${id}&page=${page}&pagesize=${limit}`)
    if (!body?.info) throw new Error('get singer album list failed.')

    return {
      list: body.info.map(item => ({
        id: String(item.albumid),
        ...parseExplicitName(item.albumname),
        author: item.singername,
        // imgurl 是带 {size} 占位符的模板，直接用会 404
        img: item.imgurl ? item.imgurl.replace('{size}', 240) : '',
        time: item.publishtime ? String(item.publishtime).split(' ')[0] : '',
        total: item.songcount,
        play_count: '',
        desc: item.intro || null,
        source: 'kg',
      })),
      page,
      limit,
      total: body.total,
      source: 'kg',
    }
  },

  // 这个搜索接口的响应体是 { status, errcode, data: [...] }，
  // data 直接就是扁平数组，不像其它 kg 搜索接口那样还套一层 info
  async search(text, page = 1, limit = 20) {
    const data = await createHttpFetch(`http://mobilecdn.kugou.com/api/v3/search/singer?keyword=${encodeURIComponent(text)}&page=${page}&pagesize=${limit}&format=json`)
    const list = Array.isArray(data) ? data : (data?.info ?? [])

    return {
      list: list.map(item => ({
        id: String(item.singerid),
        name: item.singername,
        author: '',
        img: item.imgurl ? item.imgurl.replace('{size}', 240) : '',
        time: '',
        total: item.songcount,
        songCount: item.songcount,
        albumCount: item.albumcount,
        play_count: '',
        desc: null,
        source: 'kg',
      })),
      limit,
      total: list.length,
      source: 'kg',
    }
  },
}
