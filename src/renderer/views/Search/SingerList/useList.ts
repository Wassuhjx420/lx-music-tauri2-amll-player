import { onBeforeRouteLeave } from '@common/utils/vueRouter'
import { ref, nextTick } from '@common/utils/vueTools'
import { addHistoryWord } from '@renderer/store/search/action'
import type { SearchListInfo, ListInfoItem } from '@renderer/store/search/singer'
import { search as searchSinger, listInfos } from '@renderer/store/search/singer'

export type SearchSource = LX.OnlineSource | 'all'

export default () => {
  const listRef = ref<any>(null)

  const listInfo = ref<SearchListInfo>({
    page: 1,
    limit: 30,
    total: 0,
    list: [],
    key: null,
    noItemLabel: '',
    tagId: '',
    sortId: '',
  })

  const search = (text: string, source: SearchSource, page: number) => {
    // 初始值只是占位，每次搜索都重新指向 store 里对应源的那个响应式桶
    listInfo.value = listInfos[source] as SearchListInfo
    if (text.length) void addHistoryWord(text)
    void searchSinger(text, page, source).then((list: ListInfoItem[]) => {
      if (list.length && listRef.value) {
        void nextTick(() => {
          listRef.value.scrollTo(0)
        })
      }
    }).catch(_ => _)
  }

  onBeforeRouteLeave(() => {
    if (listRef.value) window.lx.songListInfo.searchPosition = listRef.value.getScrollTop()
  })

  return {
    listRef,
    listInfo,
    search,
  }
}
