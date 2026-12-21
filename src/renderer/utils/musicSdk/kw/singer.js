import { httpFetch } from '../../request'
import { decodeName } from '../../index'
import { objStr2JSON } from './util'
import { parseExplicitName } from '../../explicit'
import musicSearch from './musicSearch'

// 本模块里的 id 指 kw 的数字 artistid。
//
// kw 的 www.kuwo.cn/api/www/artist/* 已经不可用（返回 "The request is illegal!"，
// 且站点不再下发 kw_token，util.js 里那套 token 逻辑就是因此被注释掉的），
// artistlistinfo.kuwo.cn 也是 403。能用的只剩老的 search.kuwo.cn/r.s。
export default {
  limit_song: 50,
  limit_album: 20,
  // 专辑要在本地排序，必须先把全部取回来再分页。
  // rn 不能超过 50：给 100/200 时接口只回 10 条，total 还照样报 38，
  // 是静默截断，所以只能按 50 一页翻。
  limit_album_fetch: 50,
  // 兜底上限，防止歌手专辑特别多时请求失控
  max_album_pages: 4,

  _request(url, retryNum = 0) {
    if (retryNum > 2) return Promise.reject(new Error('try max num'))
    return httpFetch(url).promise.then(({ statusCode, body }) => {
      if (statusCode !== 200) return this._request(url, ++retryNum)
      try {
        return objStr2JSON(body)
      } catch (err) {
        return this._request(url, ++retryNum)
      }
    })
  },

  // 必须带 itemset=web_2013&client=kt，只给 ft=artist 会返回空列表。
  // 注意这个接口的总数字段是大写 TOTAL（专辑搜索那个是小写 total，两者不一样）。
  async search(text, page = 1, limit = 20) {
    const body = await this._request(`http://search.kuwo.cn/r.s?all=${encodeURIComponent(text)}&ft=artist&itemset=web_2013&client=kt&pn=${page - 1}&rn=${limit}&rformat=json&encoding=utf8`)
    if (!body?.abslist) throw new Error('search singer failed.')

    const basePicPath = body.BASEPICPATH ?? ''
    return {
      list: body.abslist.map(item => ({
        id: String(item.ARTISTID),
        name: decodeName(item.ARTIST),
        author: '',
        img: item.PICPATH ? basePicPath + item.PICPATH : '',
        time: '',
        total: item.SONGNUM,
        songCount: item.SONGNUM,
        albumCount: item.ALBUMNUM,
        country: decodeName(item.COUNTRY ?? ''),
        play_count: '',
        desc: null,
        source: 'kw',
      })),
      limit,
      total: parseInt(body.TOTAL) || 0,
      source: 'kw',
    }
  },

  async getInfo(id, name) {
    // 有歌手名就直接走搜索，那里的字段最全（地区、歌曲数、专辑数都有）
    if (name) {
      const { list } = await this.search(name, 1, 20)
      const item = list.find(i => i.id == String(id)) ?? list.find(i => i.name == name)
      if (item) {
        return {
          id: item.id,
          source: 'kw',
          info: {
            name: item.name,
            avatar: item.img,
            desc: null,
            country: item.country || null,
            songCount: item.songCount,
            albumCount: item.albumCount,
          },
        }
      }
    }

    // 只有 id 时从专辑列表里反查歌手名与头像
    const albums = await this._getAllAlbums(id)
    const first = albums.raw[0]
    if (!first) throw new Error('get singer info failed.')
    return {
      id: String(id),
      source: 'kw',
      info: {
        name: decodeName(first.artist),
        avatar: first.artistpic ?? '',
        desc: null,
        albumCount: albums.total,
      },
    }
  },

  // kw 没有歌手歌曲接口，这里是近似实现：按歌手名做普通歌曲搜索，
  // 再按歌手精确过滤。搜索结果本来就按热度排，实测 50 条能留下 48 条。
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
      source: 'kw',
    }
  },

  _albumCache: { id: null, promise: null },
  _getAllAlbums(id) {
    const key = String(id)
    if (this._albumCache.id == key && this._albumCache.promise) return this._albumCache.promise

    const promise = (async() => {
      const fetchAlbumPage = (pn) => this._request(`http://search.kuwo.cn/r.s?all=&artistid=${key}&ft=album&itemset=web_2013&client=kt&pn=${pn}&rn=${this.limit_album_fetch}&rformat=json&encoding=utf8`)
      const firstBody = await fetchAlbumPage(0)
      if (!firstBody?.albumlist) throw new Error('get singer album list failed.')

      const all = [...firstBody.albumlist]
      const total = parseInt(firstBody.total) || 0
      if (firstBody.albumlist.length >= this.limit_album_fetch && all.length < total && this.max_album_pages > 1) {
        const totalPages = Math.ceil(total / this.limit_album_fetch)
        const lastPage = Math.min(this.max_album_pages - 1, totalPages - 1)
        const extraPages = await Promise.all(
          Array.from({ length: lastPage }, (_, idx) => fetchAlbumPage(idx + 1).catch(() => null)),
        )
        for (const body of extraPages) {
          if (!body?.albumlist) break
          all.push(...body.albumlist)
        }
      }
      // 这个接口返回的顺序是乱的（2008, 2003, 2004, 2007…），必须自己按发行日期倒序。
      // pub 是 'YYYY-MM-DD'，字符串比较就够；没有日期的排到最后。
      const raw = all.sort((a, b) => String(b.pub ?? '').localeCompare(String(a.pub ?? '')))
      // 触到翻页上限时按实际拿到的条数报总数，免得分页器给出翻不出东西的页
      return { raw, total: Math.min(total || raw.length, raw.length) }
    })().catch(err => {
      if (this._albumCache.id == key) this._albumCache = { id: null, promise: null }
      throw err
    })

    this._albumCache = { id: key, promise }
    return promise
  },

  async getAlbumList(id, page = 1, limit = 20) {
    const { raw, total } = await this._getAllAlbums(id)
    // 排序必须在全量上做，所以分页也在本地切
    const pageList = raw.slice((page - 1) * limit, page * limit)

    return {
      list: pageList.map(item => ({
        id: String(item.albumid),
        ...parseExplicitName(decodeName(item.name)),
        author: decodeName(item.artist),
        img: item.img || item.hts_img,
        time: item.pub ?? '',
        total: item.musiccnt,
        play_count: '',
        desc: decodeName(item.info ?? ''),
        source: 'kw',
      })),
      page,
      limit,
      total,
      source: 'kw',
    }
  },
}
