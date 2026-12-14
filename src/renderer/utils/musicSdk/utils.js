import CryptoJS from 'crypto-js'
import { decodeName } from '@renderer/utils'

export const toMD5 = str => CryptoJS.MD5(str).toString()

export const getHostIp = () => undefined

export const dnsLookup = () => {}

/**
 * 格式化歌手
 * @param singers 歌手数组
 * @param nameKey 歌手名键值
 * @param join 歌手分割字符
 */
export const formatSingerName = (singers, nameKey = 'name', join = '、') => {
  if (Array.isArray(singers)) {
    const singer = []
    singers.forEach(item => {
      let name = item[nameKey]
      if (!name) return
      singer.push(name)
    })
    return decodeName(singer.join(join))
  }
  return decodeName(String(singers ?? ''))
}
