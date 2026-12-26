import { useRoute, useRouter } from '@common/utils/vueRouter'

/**
 * 这首歌能不能跳转到专辑页。
 *
 * 专辑页已接入全局统一源解析（wy → tx → 原生源）：
 * 只要歌曲有 albumName，或拥有有效的在线 albumId，即可跳转（含本地歌曲）。
 */
export const canOpenAlbum = (musicInfo: LX.Music.MusicInfo): boolean => {
  if (!musicInfo) return false
  const meta = musicInfo.meta as Partial<LX.Music.MusicInfoMeta_online>
  const albumName = (meta?.albumName ?? '').trim()
  if (albumName) return true
  if (musicInfo.source == 'local') return false
  const albumId = meta?.albumId != null ? String(meta.albumId).trim() : ''
  return Boolean(albumId && albumId !== '0')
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
    const meta = musicInfo.meta as Partial<LX.Music.MusicInfoMeta_online>
    const rawId = meta?.albumId != null ? String(meta.albumId).trim() : ''
    const albumId = rawId && rawId !== '0' ? rawId : ''
    const albumName = (meta?.albumName ?? '').trim()
    // 顺手把歌曲封面带过去，专辑页就能在请求回来之前先把图画出来。
    // 只带 http 链接：本地歌曲的 picUrl 可能是几百 KB 的 data URI。
    const picUrl = meta?.picUrl && /^https?:\/\//.test(meta.picUrl) ? meta.picUrl : ''
    void router.push({
      path: '/album/detail',
      query: {
        source: musicInfo.source,
        ...(albumId ? { id: albumId } : {}),
        ...(albumName ? { name: albumName } : {}),
        ...(musicInfo.singer ? { singer: musicInfo.singer } : {}),
        ...(picUrl ? { picUrl } : {}),
        fromName: route.name as string,
      },
    })
  }

  return {
    canOpenAlbum: canOpenAlbumFromRoute,
    toAlbum,
  }
}
