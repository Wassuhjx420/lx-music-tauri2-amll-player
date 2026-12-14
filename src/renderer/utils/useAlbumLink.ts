import { useRoute, useRouter } from '@common/utils/vueRouter'
import musicSdk from '@renderer/utils/musicSdk'

/**
 * 这首歌能不能跳转到专辑页。
 *
 * 三个条件缺一不可：不是本地歌曲、拿得到 albumId、且该源实现了专辑详情。
 * 单曲的 albumId 在 kw 常是空串、kg 常是 0，必须挡掉，否则会跳进一个查不到东西的页面。
 */
export const canOpenAlbum = (musicInfo: LX.Music.MusicInfo): boolean => {
  if (!musicInfo || musicInfo.source == 'local') return false
  const albumId = (musicInfo.meta as LX.Music.MusicInfoMeta_online).albumId
  if (!albumId) return false
  return !!musicSdk[musicInfo.source]?.album?.getAlbumDetail
}

export default () => {
  const router = useRouter()
  const route = useRoute()

  const canOpenAlbumFromRoute = (musicInfo: LX.Music.MusicInfo): boolean => {
    // 已经在专辑页里了，再点专辑名就套娃了，直接禁止
    if (route.name == 'AlbumDetail') return false
    return canOpenAlbum(musicInfo)
  }

  const toAlbum = (musicInfo: LX.Music.MusicInfo) => {
    if (!canOpenAlbumFromRoute(musicInfo)) return
    const meta = musicInfo.meta as LX.Music.MusicInfoMeta_online
    // 顺手把歌曲封面带过去，专辑页就能在请求回来之前先把图画出来。
    // 只带 http 链接：本地歌曲的 picUrl 可能是几百 KB 的 data URI。
    const picUrl = meta.picUrl && /^https?:\/\//.test(meta.picUrl) ? meta.picUrl : ''
    void router.push({
      path: '/album/detail',
      query: {
        source: musicInfo.source,
        id: String(meta.albumId),
        picUrl,
        fromName: route.name as string,
      },
    })
  }

  return {
    canOpenAlbum: canOpenAlbumFromRoute,
    toAlbum,
  }
}
