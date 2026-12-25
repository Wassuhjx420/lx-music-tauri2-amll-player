import { ref } from '@common/utils/vueTools'
import { appendSingerAlbumPage, getAndSetSingerDetail, setSingerAlbumList } from '@renderer/store/singer/action'
import { singerDetailInfo } from '@renderer/store/singer/state'
import { playSingerDetail } from './action'

export default () => {
  const listRef = ref<any>(null)
  const albumListRef = ref<any>(null)

  const getListData = async(source: LX.OnlineSource, name: string, id: string, refresh: boolean) => {
    await getAndSetSingerDetail(source, name, id || undefined, refresh).then(() => {
      setTimeout(() => {
        if (listRef.value) listRef.value.scrollToTop()
        if (albumListRef.value) albumListRef.value.scrollTo(0)
      })
    }).catch(_ => _)
  }

  const getAlbumPage = async(page: number) => {
    await setSingerAlbumList(singerDetailInfo.source, singerDetailInfo.id, singerDetailInfo.name, page).then(() => {
      setTimeout(() => {
        if (albumListRef.value) albumListRef.value.scrollTo(0)
      })
    }).catch(_ => _)
  }

  const loadMoreAlbums = async() => {
    return appendSingerAlbumPage(singerDetailInfo.source, singerDetailInfo.id, singerDetailInfo.name)
  }

  const handlePlayList = (index: number) => {
    void playSingerDetail(singerDetailInfo.id, singerDetailInfo.source, singerDetailInfo.songList, index)
  }

  return {
    listRef,
    albumListRef,
    singerDetailInfo,
    getListData,
    getAlbumPage,
    loadMoreAlbums,
    handlePlayList,
  }
}
