import { httpFetch } from '../../request'

import { decodeName, formatPlayTime, sizeFormate } from '../../index'
import { formatSingerName } from '../utils'
import { parseExplicitName } from '../../explicit'

// GetSingerSongList 返回的 songInfo 就是这个形状（音质挂在 file 上），
// 和 album.js 里那套 size128/size320 的老格式不是一回事，两边不能互换。
export const filterMusicInfoItem = item => {
  const types = []
  const _types = {}
  if (item.file.size_128mp3 != 0) {
    let size = sizeFormate(item.file.size_128mp3)
    types.push({ type: '128k', size })
    _types['128k'] = {
      size,
    }
  }
  if (item.file.size_320mp3 !== 0) {
    let size = sizeFormate(item.file.size_320mp3)
    types.push({ type: '320k', size })
    _types['320k'] = {
      size,
    }
  }
  if (item.file.size_flac !== 0) {
    let size = sizeFormate(item.file.size_flac)
    types.push({ type: 'flac', size })
    _types.flac = {
      size,
    }
  }
  if (item.file.size_hires !== 0) {
    let size = sizeFormate(item.file.size_hires)
    types.push({ type: 'flac24bit', size })
    _types.flac24bit = {
      size,
    }
  }

  const albumId = item.album.id ?? ''
  const albumMid = item.album.mid ?? ''
  const albumName = item.album.name ?? ''
  return {
    source: 'tx',
    singer: formatSingerName(item.singer, 'name'),
    name: item.title,
    albumName,
    albumId,
    albumMid,
    interval: formatPlayTime(item.interval),
    songId: item.id,
    songmid: item.mid,
    strMediaMid: item.file.media_mid,
    img: (albumId === '' || albumId === '空')
      ? item.singer?.length ? `https://y.gtimg.cn/music/photo_new/T001R500x500M000${item.singer[0].mid}.jpg` : ''
      : `https://y.gtimg.cn/music/photo_new/T002R500x500M000${albumMid}.jpg`,
    types,
    _types,
    typeUrl: {},
  }
}


/**
 * 创建一个适用于TX的Http请求
 * @param {*} data
 * @param {*} options
 * @param {*} retryNum
 */
const createMusicuFetch = async(data, options, retryNum = 0) => {
  if (retryNum > 2) throw new Error('try max num')

  let result
  try {
    result = await httpFetch('https://u.y.qq.com/cgi-bin/musicu.fcg', {
      method: 'POST',
      body: {
        comm: {
          cv: 4747474,
          ct: 24,
          format: 'json',
          inCharset: 'utf-8',
          outCharset: 'utf-8',
          uin: 0,
        },
        ...data,
      },
      headers: {
        'User-Angent': 'Mozilla/5.0 (compatible; MSIE 9.0; Windows NT 6.1; WOW64; Trident/5.0)',
      },
    }).promise
  } catch (err) {
    console.log(err)
    return createMusicuFetch(data, options, ++retryNum)
  }
  if (result.statusCode !== 200 || result.body.code != 0) return createMusicuFetch(data, options, ++retryNum)

  return result.body
}

// 本模块里的 id 一律指 singerMid（歌手搜索返回的 singerMID），
// 各接口收的都是它，数字 singerID 用不上。
export default {
  limit_song: 50,
  limit_album: 20,

  // 歌手头像没有接口，靠 mid 拼模板（实测可用）
  getAvatar(mid) {
    return `https://y.gtimg.cn/music/photo_new/T001R500x500M000${mid}.jpg`
  },

  // tx 没有可用的歌手详情接口（GetSingerDetail 各种参数形态都返回 104400），
  // 只能一次请求里同时问歌曲总数和专辑总数，名字从歌曲的歌手数组里反查。
  async getInfo(id) {
    const body = await createMusicuFetch({
      req_1: {
        module: 'musichall.song_list_server',
        method: 'GetSingerSongList',
        param: { singerMid: id, order: 1, begin: 0, num: 1 },
      },
      req_2: {
        module: 'music.musichallAlbum.AlbumListServer',
        method: 'GetAlbumList',
        param: { singerMid: id, order: 0, begin: 0, num: 1, songNumTag: 0, singerID: 0 },
      },
    })

    const songData = body.req_1?.data
    const albumData = body.req_2?.data
    const singer = songData?.songList?.[0]?.songInfo?.singer?.find(s => s.mid == id)

    return {
      id: String(id),
      source: 'tx',
      info: {
        name: singer?.name ?? albumData?.albumList?.[0]?.singerName ?? '',
        avatar: this.getAvatar(id),
        // tx 没有歌手简介接口，这一项恒为空，页面会自动不渲染那一段
        desc: null,
        songCount: songData?.totalNum,
        albumCount: albumData?.total,
      },
    }
  },

  // order: 1 = 按热度
  async getSongList(id, page = 1, limit = 50) {
    const body = await createMusicuFetch({
      req: {
        module: 'musichall.song_list_server',
        method: 'GetSingerSongList',
        param: { singerMid: id, order: 1, begin: (page - 1) * limit, num: limit },
      },
    })
    if (body.req?.code != 0 || !body.req.data) throw new Error('get singer song list failed.')

    return {
      list: this.filterSongList(body.req.data.songList ?? []),
      page,
      limit,
      total: body.req.data.totalNum,
      source: 'tx',
    }
  },

  // order: 0 = 按发行时间倒序，接口已经排好，不用再排；
  // songNumTag 必须给 1，否则每项的 totalNum 恒为 0
  async getAlbumList(id, page = 1, limit = 20) {
    const body = await createMusicuFetch({
      req: {
        module: 'music.musichallAlbum.AlbumListServer',
        method: 'GetAlbumList',
        param: { singerMid: id, order: 0, begin: (page - 1) * limit, num: limit, songNumTag: 1, singerID: 0 },
      },
    })
    if (body.req?.code != 0 || !body.req.data) throw new Error('get singer album list failed.')

    return {
      list: this.filterAlbumList(body.req.data.albumList ?? []),
      page,
      limit,
      total: body.req.data.total,
      source: 'tx',
    }
  },

  // 新版 DoSearchForQQMusicDesktop 的 singer 段恒返回 0 条，只有老的 client_search_cp t=9 还能用
  async search(text, page = 1, limit = 20) {
    const { statusCode, body } = await httpFetch(`https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w=${encodeURIComponent(text)}&t=9&format=json&p=${page}&n=${limit}`, {
      headers: {
        Referer: 'https://y.qq.com/',
      },
    }).promise
    if (statusCode !== 200 || body.code != 0) throw new Error('search singer failed.')

    const singer = body.data?.singer ?? {}
    const list = singer.list ?? []
    return {
      list: list.map(item => ({
        id: item.singerMID,
        name: decodeName(item.singerName),
        author: '',
        img: item.singerPic || this.getAvatar(item.singerMID),
        time: '',
        total: item.songNum,
        songCount: item.songNum,
        albumCount: item.albumNum,
        play_count: '',
        desc: null,
        source: 'tx',
      })),
      limit,
      total: singer.totalnum ?? list.length,
      source: 'tx',
    }
  },

  filterAlbumList(raw) {
    return raw.map(item => ({
      // 专辑详情接口收的是 albumMid，这里不能给数字 albumID
      id: item.albumMid,
      ...parseExplicitName(decodeName(item.albumName)),
      author: item.singerName,
      img: `https://y.gtimg.cn/music/photo_new/T002R500x500M000${item.albumMid}.jpg`,
      time: item.publishDate ?? '',
      total: item.totalNum,
      play_count: '',
      desc: null,
      source: 'tx',
    }))
  },

  filterSongList(raw) {
    return raw.map(item => filterMusicInfoItem(item.songInfo))
  },
}
