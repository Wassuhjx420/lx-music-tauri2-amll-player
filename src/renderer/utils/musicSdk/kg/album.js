import { getMusicInfosByList } from './musicInfo'
import { createHttpFetch } from './util'
import { parseExplicitName } from '../../explicit'

export default {
  /**
   * 通过AlbumId获取专辑信息
   * @param {*} id
   */
  async getAlbumInfo(id) {
    const albumInfoRequest = await createHttpFetch('http://kmrserviceretry.kugou.com/container/v1/album?dfid=1tT5He3kxrNC4D29ad1MMb6F&mid=22945702112173152889429073101964063697&userid=0&appid=1005&clientver=11589', {
      method: 'POST',
      body: {
        appid: 1005,
        clienttime: 1681833686,
        clientver: 11589,
        data: [{ album_id: id }],
        fields: 'language,grade_count,intro,mix_intro,heat,category,sizable_cover,cover,album_name,type,quality,publish_company,grade,special_tag,author_name,publish_date,language_id,album_id,exclusive,is_publish,trans_param,authors,album_tag',
        isBuy: 0,
        key: 'e6f3306ff7e2afb494e89fbbda0becbf',
        mid: '22945702112173152889429073101964063697',
        show_album_tag: 0,
      },
    })
    if (!albumInfoRequest) return Promise.reject(new Error('get album info failed.'))
    const albumInfo = albumInfoRequest[0]

    return {
      name: albumInfo.album_name,
      image: albumInfo.sizable_cover ? albumInfo.sizable_cover.replace('{size}', 240) : '',
      desc: albumInfo.intro,
      authorName: albumInfo.author_name,
      publishDate: albumInfo.publish_date,
      publishCompany: albumInfo.publish_company,
      language: albumInfo.language,
      // play_count: this.formatPlayCount(info.count),
    }
  },
  /**
   * 通过AlbumId获取专辑
   * @param {*} id
   * @param {*} page
   */
  async getAlbumDetail(id, page = 1, limit = 200) {
    // getAlbumInfo 依赖硬编码的 key/clienttime，是这条链路上最脆的一环；
    // 与曲目列表并行请求，拿不到元信息时降级成只渲染曲目列表，不要让整个专辑页失败或串行等待。
    const infoPromise = this.getAlbumInfo(id).catch(err => {
      console.log(err)
      return null
    })
    const albumList = await createHttpFetch(`http://mobiles.kugou.com/api/v3/album/song?version=9108&albumid=${id}&plat=0&pagesize=${limit}&area_code=0&page=${page}&with_res_tag=0`)
    if (!albumList.info) return Promise.reject(new Error('Get album list failed.'))

    // 曲目归一化走的是共用的 musicInfo filter，那里不能剥 explicit 文字
    // （搜索/歌单也用它，剥了就只丢信息不给小标），所以在专辑这一层补一刀
    const [rawResult, info] = await Promise.all([
      getMusicInfosByList(albumList.info),
      infoPromise,
    ])
    let result = (rawResult ?? []).map(item => ({ ...item, ...parseExplicitName(item.name) }))

    return {
      list: result || [],
      page,
      limit,
      total: albumList.total,
      source: 'kg',
      info: {
        // kg 没有 explicit 字段，标记写在专辑名里（'The Marshall Mathers LP (Explicit)'）
        ...parseExplicitName(info?.name),
        img: info?.image,
        desc: info?.desc,
        author: info?.authorName,
        publishTime: info?.publishDate,
        company: info?.publishCompany,
        songCount: albumList.total,
        lan: info?.language,
        // play_count: this.formatPlayCount(info.count),
      },
    }
  },

  async search(text, page = 1, limit = 20) {
    const data = await createHttpFetch(`http://mobilecdn.kugou.com/api/v3/search/album?keyword=${encodeURIComponent(text)}&page=${page}&pagesize=${limit}&format=json`)
    if (!data.info) return Promise.reject(new Error('Get album search list failed.'))

    return {
      list: data.info.map(item => ({
        id: String(item.albumid),
        ...parseExplicitName(item.albumname),
        author: item.singername,
        // imgurl 带 {size} 占位符，不替换拿不到图
        img: item.imgurl ? item.imgurl.replace('{size}', 240) : '',
        time: item.publishtime ? item.publishtime.split(' ')[0] : '',
        total: item.songcount,
        play_count: '',
        desc: item.intro || null,
        source: 'kg',
      })),
      limit,
      total: data.total,
      source: 'kg',
    }
  },
}
