import { ref } from '@common/utils/vueTools'
import { getAndSetAlbumDetail } from '@renderer/store/album/action'
import { albumDetailInfo } from '@renderer/store/album/state'
import { playAlbumDetail } from './action'

export default () => {
  const listRef = ref<any>(null)

  const getListData = async(
    source: LX.Source,
    id: string,
    page: number,
    refresh: boolean,
    meta?: { albumName?: string, singer?: string },
  ) => {
    await getAndSetAlbumDetail(id, source, page, refresh, meta).then(() => {
      setTimeout(() => {
        const el = listRef.value
        if (!el) return
        if (typeof el.scrollToTop === 'function') el.scrollToTop()
        else if (typeof el.scrollTo === 'function') el.scrollTo({ top: 0 })
      })
    }).catch(_ => _)
  }

  const handlePlayList = (index: number) => {
    void playAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.list, index)
  }

  return {
    listRef,
    albumDetailInfo,
    getListData,
    handlePlayList,
  }
}
