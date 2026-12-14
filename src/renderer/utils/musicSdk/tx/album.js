import { httpFetch } from '../../request'
import { decodeName, formatPlayTime, sizeFormate } from '../../index'
import { formatSingerName } from '../utils'
import { parseExplicitName } from '../../explicit'

// 专辑详情接口收的是 albummid（而不是数字 albumid），搜索结果里保留的正好也是它，
// 所以本模块里的 id 一律指 albumMID。
export default {
  limit_list: 20,
  successCode: 0,

  filterAlbumDetail(rawList, albumMid, albumName) {
    return rawList.map(item => {
      const types = []
      const _types = {}
      if (item.size128) {
        const size = sizeFormate(item.size128)
        types.push({ type: '128k', size })
        _types['128k'] = { size }
      }
      if (item.size320) {
        const size = sizeFormate(item.size320)
        types.push({ type: '320k', size })
        _types['320k'] = { size }
      }
      if (item.sizeflac) {
        const size = sizeFormate(item.sizeflac)
        types.push({ type: 'flac', size })
        _types.flac = { size }
      }

      const mid = item.albummid || albumMid
      // tx 把 explicit 写在曲名里（'White America (Explicit)'、'Curtains Up (Skit|Explicit)'），
      // 剥掉文字改由小标呈现
      const song = parseExplicitName(decodeName(item.songname))
      return {
        singer: formatSingerName(item.singer, 'name'),
        name: song.name,
        explicit: song.explicit,
        albumName: decodeName(item.albumname || albumName),
        albumId: mid,
        source: 'tx',
        interval: formatPlayTime(item.interval),
        songId: item.songid,
        albumMid: mid,
        strMediaMid: item.strMediaMid,
        songmid: item.songmid,
        img: mid ? `https://y.gtimg.cn/music/photo_new/T002R500x500M000${mid}.jpg` : '',
        lrc: null,
        otherSource: null,
        types,
        _types,
        typeUrl: {},
      }
    })
  },

  // 该接口一次返回整张专辑，没有分页，所以 page 只用于回填返回值
  async getAlbumDetail(id, page = 1, retryNum = 0) {
    if (retryNum > 2) return Promise.reject(new Error('try max num'))

    const { body } = await httpFetch(`https://c.y.qq.com/v8/fcg-bin/fcg_v8_album_info_cp.fcg?albummid=${id}&format=json`, {
      headers: {
        Referer: 'https://y.qq.com/portal/player.html',
      },
    }).promise
    if (body.code !== this.successCode || !body.data) return this.getAlbumDetail(id, page, ++retryNum)

    const data = body.data
    const list = this.filterAlbumDetail(data.list ?? [], data.mid || id, data.name)

    return {
      list,
      page: 1,
      limit: list.length || 1,
      total: list.length,
      source: 'tx',
      info: {
        ...parseExplicitName(decodeName(data.name)),
        img: `https://y.gtimg.cn/music/photo_new/T002R500x500M000${data.mid || id}.jpg`,
        desc: decodeName(data.desc ?? '').replace(/<br>/g, '\n'),
        author: decodeName(data.singername),
        publishTime: data.aDate,
        company: data.company,
        songCount: data.total ?? list.length,
        genre: data.genre,
        lan: data.lan,
      },
    }
  },

  async search(text, page = 1, limit = 20, retryNum = 0) {
    if (retryNum > 2) return Promise.reject(new Error('try max num'))

    const { body } = await httpFetch(`https://c.y.qq.com/soso/fcgi-bin/client_search_cp?p=${page}&n=${limit}&w=${encodeURIComponent(text)}&t=8&format=json&inCharset=utf8&outCharset=utf-8`, {
      headers: {
        Referer: 'http://y.qq.com/portal/search.html',
      },
    }).promise
    if (body.code !== this.successCode) return this.search(text, page, limit, ++retryNum)

    const album = body.data?.album ?? {}
    return {
      list: (album.list ?? []).map(item => ({
        id: item.albumMID,
        ...parseExplicitName(decodeName(item.albumName)),
        author: decodeName(item.singerName),
        img: item.albumPic,
        time: item.publicTime,
        total: item.song_count,
        play_count: '',
        desc: null,
        source: 'tx',
      })),
      limit,
      total: album.totalnum ?? 0,
      source: 'tx',
    }
  },
}
