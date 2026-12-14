import { httpFetch } from '../../request'
import { formatPlayTime, sizeFormate, dateFormat } from '../../index'
import { formatSingerName } from '../utils'
import { isWyExplicitMark } from '../../explicit'
import { normalizePicUrl } from './utils'

// 和 album.js 一样走普通 GET 的公开接口，不需要 eapi 加密。
const commonHeaders = {
  Referer: 'https://music.163.com',
  Cookie: 'appver=8.7.01; os=pc',
}

export default {
  successCode: 200,
  limit_album: 20,

  // /api/artist/{id} 一个请求同时给出歌手信息和 50 条热门歌曲，
  // getInfo 和 getSongList 共用它，避免进一次页面打两次同样的请求。
  _artistCache: { id: null, promise: null },
  _getArtist(id) {
    const key = String(id)
    if (this._artistCache.id == key && this._artistCache.promise) return this._artistCache.promise
    const promise = httpFetch(`https://music.163.com/api/artist/${key}`, {
      headers: commonHeaders,
    }).promise.then(({ body }) => {
      if (!body || body.code !== this.successCode || !body.artist) throw new Error('get singer info failed.')
      return body
    }).catch(err => {
      // 失败的 promise 不能留在缓存里，否则这个歌手页永远起不来
      if (this._artistCache.id == key) this._artistCache = { id: null, promise: null }
      throw err
    })
    this._artistCache = { id: key, promise }
    return promise
  },

  filterSongList(rawList) {
    const list = []
    for (const item of rawList) {
      if (!item.id) continue

      const types = []
      const _types = {}
      // 这个接口不返回 privilege，音质完全由这几个对象在不在决定，
      // 不能照搬 album.js 里那套 maxbr 判断。
      if (item.hrMusic) {
        const size = sizeFormate(item.hrMusic.size)
        types.push({ type: 'flac24bit', size })
        _types.flac24bit = { size }
      }
      if (item.sqMusic) {
        const size = sizeFormate(item.sqMusic.size)
        types.push({ type: 'flac', size })
        _types.flac = { size }
      }
      if (item.hMusic) {
        const size = sizeFormate(item.hMusic.size)
        types.push({ type: '320k', size })
        _types['320k'] = { size }
      }
      if (item.lMusic) {
        const size = sizeFormate(item.lMusic.size)
        types.push({ type: '128k', size })
        _types['128k'] = { size }
      }
      types.reverse()

      // 歌手接口的歌曲字段名和专辑接口不同：
      // 歌手接口用 artists / album / duration / hMusic / sqMusic（长格式），
      // 专辑接口用 ar / al / dt / h / sq（短格式）。
      list.push({
        singer: formatSingerName(item.artists, 'name'),
        name: item.name ?? '',
        explicit: isWyExplicitMark(item.mark),
        albumName: item.album?.name ?? '',
        albumId: item.album?.id,
        songmid: item.id,
        source: 'wy',
        interval: formatPlayTime(item.duration / 1000),
        img: normalizePicUrl(item.album?.picUrl),
        lrc: null,
        otherSource: null,
        types,
        _types,
        typeUrl: {},
      })
    }
    return list
  },

  async getInfo(id) {
    const body = await this._getArtist(id)
    const artist = body.artist
    return {
      id: String(artist.id),
      source: 'wy',
      info: {
        name: artist.name,
        avatar: normalizePicUrl(artist.picUrl || artist.img1v1Url),
        desc: artist.briefDesc || null,
        songCount: artist.musicSize,
        albumCount: artist.albumSize,
      },
    }
  },

  // hotSongs 固定 50 条，正好就是「热门 50 首」，没有分页
  async getSongList(id, page = 1, limit = 50) {
    const body = await this._getArtist(id)
    const list = this.filterSongList(body.hotSongs ?? [])
    return {
      list,
      page: 1,
      limit: list.length || limit,
      total: list.length,
      source: 'wy',
    }
  },

  // 该接口返回的 hotAlbums 已经按发行时间倒序，不用再排
  async getAlbumList(id, page = 1, limit = 20) {
    const { body } = await httpFetch(`https://music.163.com/api/artist/albums/${id}?limit=${limit}&offset=${limit * (page - 1)}`, {
      headers: commonHeaders,
    }).promise
    if (!body || body.code !== this.successCode || !body.hotAlbums) throw new Error('get singer album list failed.')

    return {
      list: body.hotAlbums.map(item => ({
        id: String(item.id),
        name: item.name,
        // 同一张专辑的 explicit 版和干净版会并列出现，靠这一位区分
        explicit: isWyExplicitMark(item.mark),
        author: item.artist?.name ?? formatSingerName(item.artists, 'name'),
        img: normalizePicUrl(item.picUrl),
        time: item.publishTime ? dateFormat(item.publishTime, 'Y-M-D') : '',
        total: item.size,
        play_count: '',
        desc: null,
        source: 'wy',
      })),
      page,
      limit,
      total: body.artist?.albumSize ?? body.hotAlbums.length,
      source: 'wy',
    }
  },

  async search(text, page = 1, limit = 20) {
    const { body } = await httpFetch(`https://music.163.com/api/search/get?s=${encodeURIComponent(text)}&type=100&limit=${limit}&offset=${limit * (page - 1)}`, {
      headers: commonHeaders,
    }).promise
    if (!body || body.code !== this.successCode) throw new Error('search singer failed.')

    const result = body.result ?? {}
    return {
      list: (result.artists ?? []).map(item => ({
        id: String(item.id),
        name: item.name,
        author: '',
        img: normalizePicUrl(item.picUrl || item.img1v1Url),
        time: '',
        total: item.musicSize,
        songCount: item.musicSize,
        albumCount: item.albumSize,
        play_count: '',
        desc: null,
        source: 'wy',
      })),
      limit,
      total: result.artistCount ?? 0,
      source: 'wy',
    }
  },
}
