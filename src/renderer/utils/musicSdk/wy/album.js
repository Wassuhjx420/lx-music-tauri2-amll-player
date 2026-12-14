import { httpFetch } from '../../request'
import { formatPlayTime, sizeFormate, dateFormat } from '../../index'
import { formatSingerName } from '../utils'
import { isWyExplicitMark } from '../../explicit'
import { normalizePicUrl } from './utils'

// 走普通 GET 的公开接口，不需要 eapi 加密。
// 注意：旧的 /api/album/{id} 现在会返回 code:-462（要求绑定手机），必须用 /api/v1/album/{id}。
const commonHeaders = {
  Referer: 'https://music.163.com',
  Cookie: 'appver=8.7.01; os=pc',
}

export default {
  limit_list: 20,
  successCode: 200,

  filterAlbumDetail(rawList, album) {
    const list = []
    for (const item of rawList) {
      const types = []
      const _types = {}
      // 这个接口把 privilege 挂在每首歌上，不像歌单接口是并行数组
      const privilege = item.privilege ?? {}
      const maxbr = privilege.maxbr ?? 0

      if (privilege.maxBrLevel == 'hires') {
        const size = item.hr ? sizeFormate(item.hr.size) : null
        types.push({ type: 'flac24bit', size })
        _types.flac24bit = { size }
      }
      if (maxbr >= 999000) {
        const size = item.sq ? sizeFormate(item.sq.size) : null
        types.push({ type: 'flac', size })
        _types.flac = { size }
      }
      if (maxbr >= 320000) {
        const size = item.h ? sizeFormate(item.h.size) : null
        types.push({ type: '320k', size })
        _types['320k'] = { size }
      }
      if (maxbr >= 128000) {
        const size = item.l ? sizeFormate(item.l.size) : null
        types.push({ type: '128k', size })
        _types['128k'] = { size }
      }
      types.reverse()

      list.push({
        singer: formatSingerName(item.ar, 'name'),
        name: item.name ?? '',
        albumName: item.al?.name ?? album?.name ?? '',
        albumId: item.al?.id ?? album?.id,
        source: 'wy',
        // wy 把 explicit 放在 mark 位里，标题是干净的
        explicit: isWyExplicitMark(item.mark),
        interval: formatPlayTime(item.dt / 1000),
        songmid: item.id,
        img: normalizePicUrl(item.al?.picUrl ?? album?.picUrl),
        lrc: null,
        otherSource: null,
        types,
        _types,
        typeUrl: {},
      })
    }
    return list
  },

  // 该接口一次返回整张专辑，没有分页
  async getAlbumDetail(id, page = 1, retryNum = 0) {
    if (retryNum > 2) return Promise.reject(new Error('try max num'))

    const { body } = await httpFetch(`https://music.163.com/api/v1/album/${id}`, {
      headers: commonHeaders,
    }).promise
    if (body.code !== this.successCode || !body.songs) return this.getAlbumDetail(id, page, ++retryNum)

    const album = body.album ?? {}
    const list = this.filterAlbumDetail(body.songs, album)

    return {
      list,
      page: 1,
      limit: list.length || 1,
      total: list.length,
      source: 'wy',
      info: {
        name: album.name,
        explicit: isWyExplicitMark(album.mark),
        img: normalizePicUrl(album.picUrl),
        desc: album.description,
        author: album.artist?.name ?? formatSingerName(album.artists, 'name'),
        publishTime: album.publishTime ? dateFormat(album.publishTime, 'Y-M-D') : '',
        company: album.company,
        songCount: album.size ?? list.length,
        lan: album.subType,
      },
    }
  },

  async search(text, page = 1, limit = 20, retryNum = 0) {
    if (retryNum > 2) return Promise.reject(new Error('try max num'))

    const { body } = await httpFetch(`https://music.163.com/api/search/get?s=${encodeURIComponent(text)}&type=10&limit=${limit}&offset=${limit * (page - 1)}`, {
      headers: commonHeaders,
    }).promise
    if (body.code !== this.successCode) return this.search(text, page, limit, ++retryNum)

    const result = body.result ?? {}
    return {
      // 注意：这个搜索接口的 item.mark 实测恒为 0（专辑详情和歌手专辑列表才有值），
      // 所以 wy 的专辑搜索结果拿不到 explicit，卡片上不会有小标
      list: (result.albums ?? []).map(item => ({
        id: String(item.id),
        name: item.name,
        explicit: isWyExplicitMark(item.mark),
        author: item.artist?.name ?? formatSingerName(item.artists, 'name'),
        img: normalizePicUrl(item.picUrl),
        time: item.publishTime ? dateFormat(item.publishTime, 'Y-M-D') : '',
        total: item.size,
        play_count: '',
        desc: null,
        source: 'wy',
      })),
      limit,
      total: result.albumCount ?? 0,
      source: 'wy',
    }
  },
}
