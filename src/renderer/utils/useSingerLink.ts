import { useRoute, useRouter } from '@common/utils/vueRouter'
import musicSdk from '@renderer/utils/musicSdk'

// 多歌手分隔符：顿号、斜杠、逗号+空格。故意不拆 '&'，避免把「Above & Beyond」这类乐队名拆散
const SINGER_SEPARATOR = /[、/]|,\s+/

/**
 * 把「周杰伦、费玉清」拆成单个歌手。
 * 合唱曲很常见，整串拿去搜是搜不到的，必须逐个处理。
 */
export const splitSingers = (singer: string): string[] => {
  if (!singer) return []
  return singer.split(SINGER_SEPARATOR).map(s => s.trim()).filter(s => s.length > 0)
}

/**
 * 这个歌手能不能跳转到歌手页。
 *
 * music info 里没有歌手 id，只有名字，所以这里只能判断「源支持不支持」，
 * 具体名字能不能解析出歌手要等页面里搜过才知道（解析不到会显示 singer__not_found）。
 */
export const canOpenSinger = (source: LX.Music.MusicInfo['source'], name: string): boolean => {
  if (!source || source == 'local') return false
  if (!name) return false
  return !!musicSdk[source]?.singer?.getSongList
}

export default () => {
  const router = useRouter()
  const route = useRoute()

  const toSinger = (source: LX.Music.MusicInfo['source'], name: string) => {
    if (!canOpenSinger(source, name)) return
    void router.push({
      path: '/singer/detail',
      query: {
        source,
        name,
        fromName: route.name as string,
      },
    })
  }

  return {
    canOpenSinger,
    splitSingers,
    toSinger,
  }
}
