import { onMounted, onBeforeUnmount, watch, nextTick } from '@common/utils/vueTools'
import { useRoute } from '@common/utils/vueRouter'
import { setListPosition, getListPosition } from '@renderer/utils/data'
import { appSetting } from '@renderer/store/setting'

export default ({ props, listRef, list, handleRestoreScroll }) => {
  const route = useRoute()
  let lastHandledLocateKey = ''

  const saveListPosition = () => {
    setListPosition(props.listId, listRef.value?.getScrollTop() || 0)
  }

  const handleScrollList = (index, isAnimation, callback = () => {}) => {
    listRef.value?.scrollToIndex?.(index, -150, isAnimation, callback)
  }

  const getLocateTargetIndex = () => {
    const locateTrackId = typeof route.query.locateTrackId === 'string' ? route.query.locateTrackId : ''
    const rawIdx = route.query.scrollIndex
    if (locateTrackId) {
      const idx = list.value.findIndex(m => m.id === locateTrackId)
      if (idx >= 0) return idx
    } else if (rawIdx != null && !Number.isNaN(Number(rawIdx))) {
      const idx = Number(rawIdx)
      if (idx >= 0 && idx < list.value.length) return idx
    }
    return -1
  }

  const tryLocateFromRoute = (isAnimation = true) => {
    if (!list.value.length || !listRef.value) return false
    const locateTrackId = typeof route.query.locateTrackId === 'string' ? route.query.locateTrackId : ''
    const rawIdx = route.query.scrollIndex
    const token = String(route.query.locateToken ?? '')
    if (!locateTrackId && rawIdx == null) return false
    const key = `${props.listId}|${token}|${locateTrackId}|${rawIdx ?? ''}`
    if (key === lastHandledLocateKey) return false
    const idx = getLocateTargetIndex()
    if (idx < 0) return false
    lastHandledLocateKey = key
    handleScrollList(idx, isAnimation)
    return true
  }

  const restoreScroll = async(index, isAnimation) => {
    // console.log(index, isAnimation)
    if (!list.value.length) return
    if (tryLocateFromRoute(true)) return
    if (index == null) {
      let location = await getListPosition(props.listId) || 0
      if (appSetting['list.isSaveScrollLocation'] && location != null) {
        listRef.value?.scrollTo(location)
      }
      return
    }

    handleScrollList(index, isAnimation)
  }

  onMounted(() => {
    handleRestoreScroll(route.query.scrollIndex, false)
  })
  onBeforeUnmount(() => {
    saveListPosition()
  })

  watch([
    () => route.query.locateToken,
    () => route.query.locateTrackId,
    () => route.query.scrollIndex,
    () => list.value.length,
  ], () => {
    nextTick(() => {
      tryLocateFromRoute(true)
    })
  })

  return {
    saveListPosition,
    restoreScroll,
  }
}
