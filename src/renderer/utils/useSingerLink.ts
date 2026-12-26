import { useRoute, useRouter } from '@common/utils/vueRouter'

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
 * 歌手页已接入全局统一源解析（wy → tx → 原生源），因此任何来源（含本地歌曲）
 * 只要有歌手名即可跳转。
 */
export const canOpenSinger = (_source: LX.Music.MusicInfo['source'] | null | undefined, name: string): boolean => {
  return Boolean(name?.trim())
}

export default () => {
  const router = useRouter()
  const route = useRoute()

  const toSinger = (source: LX.Music.MusicInfo['source'], name: string) => {
    if (!canOpenSinger(source, name)) return
    void router.push({
      path: '/singer/detail',
      query: {
        source: source || 'wy',
        name: name.trim(),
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
