import { httpFetch } from '../../request'
import { weapi } from './utils/crypto'
import { dateFormat2 } from '../../index'

const emojis = [
  ['大笑', '😃'],
  ['可爱', '😊'],
  ['憨笑', '☺️'],
  ['色', '😍'],
  ['亲亲', '😙'],
  ['惊恐', '😱'],
  ['流泪', '😭'],
  ['亲', '😚'],
  ['呆', '😳'],
  ['哀伤', '😔'],
  ['呲牙', '😁'],
  ['吐舌', '😝'],
  ['撇嘴', '😒'],
  ['怒', '😡'],
  ['奸笑', '😏'],
  ['汗', '😓'],
  ['痛苦', '😖'],
  ['惶恐', '😰'],
  ['生病', '😨'],
  ['口罩', '😷'],
  ['大哭', '😂'],
  ['晕', '😵'],
  ['发怒', '👿'],
  ['开心', '😄'],
  ['鬼脸', '😜'],
  ['皱眉', '😞'],
  ['流感', '😢'],
  ['爱心', '❤️'],
  ['心碎', '💔'],
  ['钟情', '💘'],
  ['星星', '⭐️'],
  ['生气', '💢'],
  ['便便', '💩'],
  ['强', '👍'],
  ['弱', '👎'],
  ['拜', '🙏'],
  ['牵手', '👫'],
  ['跳舞', '👯‍♀️'],
  ['禁止', '🙅‍♀️'],
  ['这边', '💁‍♀️'],
  ['爱意', '💏'],
  ['示爱', '👩‍❤️‍👨'],
  ['嘴唇', '👄'],
  ['狗', '🐶'],
  ['猫', '🐱'],
  ['猪', '🐷'],
  ['兔子', '🐰'],
  ['小鸡', '🐤'],
  ['公鸡', '🐔'],
  ['幽灵', '👻'],
  ['圣诞', '🎅'],
  ['外星', '👽'],
  ['钻石', '💎'],
  ['礼物', '🎁'],
  ['男孩', '👦'],
  ['女孩', '👧'],
  ['蛋糕', '🎂'],
  ['18', '🔞'],
  ['圈', '⭕'],
  ['叉', '❌'],
]

const applyEmoji = text => {
  for (const e of emojis) text = text.replaceAll(`[${e[0]}]`, e[1])
  return text
}

const MAX_CURSOR_OFFSET = 180
const MAX_CURSOR_CACHE_SIZE = 50

let cursorTools = {
  cache: new Map(),
  getCursor(id, page, limit) {
    const key = String(id)
    const cacheData = this.cache.get(key)
    let orderType = 1
    let cursor = Date.now()
    let offset = 0

    if (page <= 1) {
      cursor = Date.now()
      orderType = 1
      offset = 0
    } else if (cacheData?.page) {
      if (page > cacheData.page) {
        const deltaOffset = (page - cacheData.page - 1) * limit
        if (deltaOffset <= MAX_CURSOR_OFFSET) {
          cursor = cacheData.cursor
          orderType = 1
          offset = deltaOffset
        } else if (cacheData.maxPage && page >= cacheData.maxPage) {
          // 网易云 comments/get 单次 offset >= 200 会返回 400；
          // 传入 cursor=0 + orderType=0 可直接定位最后一页（最早评论），并保持向上翻页游标对称。
          cursor = 0
          orderType = 0
          offset = 0
        } else if (cacheData.maxPage && (cacheData.maxPage - page) * limit <= MAX_CURSOR_OFFSET) {
          cursor = 0
          orderType = 0
          offset = (cacheData.maxPage - page) * limit
        } else if ((page - 1) * limit <= MAX_CURSOR_OFFSET) {
          cursor = Date.now()
          orderType = 1
          offset = (page - 1) * limit
        } else {
          cursor = 0
          orderType = 0
          offset = 0
        }
      } else if (page < cacheData.page) {
        const deltaOffset = (cacheData.page - page - 1) * limit
        if (deltaOffset <= MAX_CURSOR_OFFSET) {
          cursor = cacheData.cursor
          orderType = 0
          offset = deltaOffset
        } else if ((page - 1) * limit <= MAX_CURSOR_OFFSET) {
          cursor = Date.now()
          orderType = 1
          offset = (page - 1) * limit
        } else if (cacheData.maxPage && (cacheData.maxPage - page) * limit <= MAX_CURSOR_OFFSET) {
          cursor = 0
          orderType = 0
          offset = (cacheData.maxPage - page) * limit
        } else {
          cursor = Date.now()
          orderType = 1
          offset = 0
        }
      } else {
        cursor = cacheData.requestCursor ?? Date.now()
        offset = cacheData.offset ?? 0
        orderType = cacheData.orderType ?? 1
      }
    } else if ((page - 1) * limit <= MAX_CURSOR_OFFSET) {
      cursor = Date.now()
      orderType = 1
      offset = (page - 1) * limit
    } else {
      cursor = 0
      orderType = 0
      offset = 0
    }
    return {
      orderType,
      cursor,
      offset,
    }
  },
  setCursor(id, cursor, requestCursor, orderType, offset, page, maxPage) {
    const key = String(id)
    const prev = this.cache.get(key)
    if (prev) this.cache.delete(key)
    this.cache.set(key, {
      cursor,
      requestCursor,
      orderType,
      offset,
      page,
      maxPage: maxPage || prev?.maxPage || 1,
    })
    while (this.cache.size > MAX_CURSOR_CACHE_SIZE) {
      const oldestKey = this.cache.keys().next().value
      if (oldestKey === undefined) break
      this.cache.delete(oldestKey)
    }
  },
}

export default {
  _requestObj: null,
  _requestObj2: null,
  async getComment({ songmid }, page = 1, limit = 20) {
    if (this._requestObj) this._requestObj.cancelHttp()

    const id = 'R_SO_4_' + songmid

    const cursorInfo = cursorTools.getCursor(songmid, page, limit)

    const _requestObj = httpFetch('https://music.163.com/weapi/comment/resource/comments/get', {
      method: 'post',
      headers: {
        'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/60.0.3112.90 Safari/537.36',
        origin: 'https://music.163.com',
        Referer: 'https://music.163.com/',
      },
      form: weapi({
        cursor: cursorInfo.cursor,
        offset: cursorInfo.offset,
        orderType: cursorInfo.orderType,
        pageNo: page,
        pageSize: limit,
        rid: id,
        threadId: id,
      }),
    })
    this._requestObj = _requestObj
    const { body, statusCode } = await _requestObj.promise
    // console.log(body)
    if (statusCode != 200 || body.code !== 200) throw new Error('获取评论失败')
    const total = body.data?.totalCount ?? 0
    const maxPage = Math.ceil(total / limit) || 1
    cursorTools.setCursor(songmid, body.data.cursor, cursorInfo.cursor, cursorInfo.orderType, cursorInfo.offset, page, maxPage)
    return { source: 'wy', comments: this.filterComment(body.data?.comments ?? []), total, page, limit, maxPage }
  },
  async getHotComment({ songmid }, page = 1, limit = 100) {
    if (this._requestObj2) this._requestObj2.cancelHttp()

    const id = 'R_SO_4_' + songmid
    page = page - 1

    const _requestObj2 = httpFetch(`https://music.163.com/weapi/v1/resource/hotcomments/${id}`, {
      method: 'post',
      headers: {
        'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/60.0.3112.90 Safari/537.36',
        origin: 'https://music.163.com',
        Referer: 'https://music.163.com/',
      },
      form: weapi({
        rid: id,
        limit,
        offset: limit * page,
        beforeTime: Date.now().toString(),
      }),
    })
    this._requestObj2 = _requestObj2
    const { body, statusCode } = await _requestObj2.promise
    if (statusCode != 200 || body.code !== 200) throw new Error('获取热门评论失败')
    const total = body.total ?? 0
    return { source: 'wy', comments: this.filterComment(body.hotComments ?? []), total, page, limit, maxPage: Math.ceil(total / limit) || 1 }
  },
  filterComment(rawList) {
    if (!Array.isArray(rawList)) return []
    return rawList.map(item => {
      let data = {
        id: item.commentId,
        text: item.content ? applyEmoji(item.content) : '',
        time: item.time ? item.time : '',
        timeStr: item.time ? dateFormat2(item.time) : '',
        location: item.ipLocation?.location,
        userName: item.user.nickname,
        avatar: item.user.avatarUrl,
        userId: item.user.userId,
        likedCount: item.likedCount,
        reply: [],
      }

      let replyData = item.beReplied && item.beReplied[0]
      return replyData
        ? {
            id: item.commentId,
            rootId: replyData.beRepliedCommentId,
            text: replyData.content ? applyEmoji(replyData.content) : '',
            time: item.time,
            timeStr: null,
            location: replyData.ipLocation?.location,
            userName: replyData.user.nickname,
            avatar: replyData.user.avatarUrl,
            userId: replyData.user.userId,
            likedCount: null,
            reply: [data],
          }
        : data
    })
  },
}
