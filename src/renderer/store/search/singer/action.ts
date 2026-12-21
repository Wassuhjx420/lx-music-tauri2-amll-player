import { markRawList } from '@common/utils/vueTools'
import music from '@renderer/utils/musicSdk'
import { sortInsert, similar } from '@common/utils/common'

import type { ListInfoItem } from './state'
import { sources, maxPages, listInfos } from './state'
import { runAggregatedTasks } from '../shared'
import { onForegroundMemoryTrim, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import router from '@renderer/router'

interface SearchResult {
  list: ListInfoItem[]
  limit: number
  total: number
  source: LX.OnlineSource
}


/**
 * 按搜索关键词重新排序列表
 * @param list 歌手列表
 * @param keyword 搜索关键词
 * @returns 排序后的列表
 */
const handleSortList = (list: ListInfoItem[], keyword: string) => {
  let arr: any[] = []
  for (const item of list) {
    sortInsert(arr, {
      num: similar(keyword, item.name),
      data: item,
    })
  }
  return arr.map(item => item.data).reverse()
}


let maxTotals: Partial<Record<LX.OnlineSource, number>> = {

}
const setLists = (results: SearchResult[], page: number, text: string): ListInfoItem[] => {
  let totals = []
  let limit = 0
  let list = []
  for (const source of results) {
    list.push(...source.list)
    totals.push(source.total)
    maxTotals[source.source] = source.total
    maxPages[source.source] = Math.ceil(source.total / source.limit)
    limit = Math.max(source.limit, limit)
  }
  markRawList(list)

  let listInfo = listInfos.all
  const total = Math.max(0, ...totals)
  if (page == 1 || (total && list.length)) listInfo.total = total
  else listInfo.total = limit * page
  listInfo.page = page
  listInfo.list = handleSortList(list, text)
  if (text && !list.length && page == 1) listInfo.noItemLabel = window.i18n.t('no_item')
  else listInfo.noItemLabel = ''
  return listInfo.list
}

const setList = (datas: SearchResult, page: number, text: string): ListInfoItem[] => {
  let listInfo = listInfos[datas.source]!
  listInfo.list = markRawList(datas.list)
  if (page == 1 || (datas.total && datas.list.length)) listInfo.total = datas.total
  else listInfo.total = datas.limit * page
  listInfo.page = page
  listInfo.limit = datas.limit
  if (text && !datas.list.length && page == 1) listInfo.noItemLabel = window.i18n.t('no_item')
  else listInfo.noItemLabel = ''
  return listInfo.list
}

export const resetListInfo = (sourceId: LX.OnlineSource | 'all'): [] => {
  let listInfo = listInfos[sourceId]
  if (!listInfo) return []
  listInfo.page = 1
  listInfo.limit = 20
  listInfo.total = 0
  listInfo.list = []
  listInfo.key = null
  listInfo.noItemLabel = ''
  listInfo.tagId = ''
  listInfo.sortId = ''
  return []
}

const clearInactiveSearchSinger = () => {
  if (router.currentRoute.value.path === '/search') return
  for (const src of sources) resetListInfo(src)
}
onForegroundMemoryTrim(clearInactiveSearchSinger)
onWindowDeepSleep(clearInactiveSearchSinger)

export const search = async(text: string, page: number, sourceId: LX.OnlineSource | 'all'): Promise<ListInfoItem[]> => {
  const listInfo = listInfos[sourceId]!
  if (!text) return resetListInfo(sourceId)
  const key = `${page}__${sourceId}__${text}`
  if (listInfo.key == key && listInfo.list.length) return listInfo.list
  if (sourceId == 'all') {
    listInfo.noItemLabel = window.i18n.t('list__loading')
    listInfo.key = key
    const tasks: Array<{ source: LX.OnlineSource, promise: Promise<SearchResult> }> = []
    for (const source of sources) {
      if (source == 'all' || (page > 1 && page > (maxPages[source]!))) continue
      // singer.js 是 async 函数直接返回对象字面量，TS 能推出具体形状，
      // 于是 source 被推成 string 而不是 OnlineSource，这里显式收敛一下
      const req = music[source]?.singer.search(text, page, listInfos.all.limit) as Promise<SearchResult> | undefined
      tasks.push({
        source,
        promise: req ?? Promise.reject(new Error('source not found: ' + source)),
      })
    }
    let latestList: ListInfoItem[] = []
    await runAggregatedTasks<SearchResult>({
      tasks,
      fallback: source => ({
        list: [],
        total: 0,
        limit: listInfos.all.limit,
        source,
      }),
      isStale: () => key != listInfo.key,
      onFlush: results => {
        latestList = setLists(results, page, text)
      },
    })
    return key == listInfo.key ? latestList : []
  } else {
    if (listInfo?.key == key && listInfo?.list.length) return listInfo?.list
    listInfo.noItemLabel = window.i18n.t('list__loading')
    listInfo.key = key
    const req = music[sourceId]?.singer.search(text, page, listInfo.limit) as Promise<SearchResult> | undefined
    return (req?.then((data: SearchResult) => {
      if (key != listInfo.key) return []
      return setList(data, page, text)
    }) ?? Promise.reject(new Error('source not found: ' + sourceId))).catch((error: any) => {
      resetListInfo(sourceId)
      listInfo.noItemLabel = window.i18n.t('list__load_failed')
      console.log(error)
      throw error
    })
  }
}
