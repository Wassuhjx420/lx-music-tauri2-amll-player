<template>
  <component
    :is="containerEl"
    ref="dom_scrollContainer"
    v-scroll-edge-fade="edgeFade"
    :class="containerClass"
    tabindex="0"
    style="outline: none; height: 100%; overflow-y: auto; scrollbar-gutter: stable; position: relative; display: block; contain: strict;"
  >
    <component :is="contentEl" :class="contentClass" :style="contentStyle">
      <div v-for="item in views" :key="item.key" :style="item.style">
        <slot name="default" v-bind="{ item: item.item, index: item.index }" />
      </div>
    </component>
    <slot name="footer" />
  </component>
</template>

<script>
import {
  computed,
  ref,
  shallowRef,
  nextTick,
  watch,
  onMounted,
  onBeforeUnmount,
} from 'vue'

/**
 * 生成防抖函数
 * @param {*} fn
 * @param {*} delay
 */
export const debounce = (fn, delay = 100) => {
  let timer = null
  let _args = null
  return function(...args) {
    _args = args
    if (timer) clearTimeout(timer)
    timer = setTimeout(() => {
      timer = null
      fn.apply(this, _args)
    }, delay)
  }
}

const easeInOutQuad = (t, b, c, d) => {
  t /= d / 2
  if (t < 1) return (c / 2) * t * t + b
  t--
  return (-c / 2) * (t * (t - 2) - 1) + b
}
const handleScroll = (element, to, duration = 300, callback = () => {}, onCancel = () => {}) => {
  if (!element) { callback(); return }
  const start = element.scrollTop || element.scrollY || 0
  let cancel = false
  if (to > start) {
    let maxScrollTop = element.scrollHeight - element.clientHeight
    if (to > maxScrollTop) to = maxScrollTop
  } else if (to < start) {
    if (to < 0) to = 0
  } else { callback(); return }
  const change = to - start
  if (!change) { callback(); return }

  let startTime = null
  let rafId = null
  let cancelCallback

  const animateScroll = (timestamp) => {
    if (cancel) {
      cancelCallback?.()
      onCancel()
      return
    }
    if (startTime == null) startTime = timestamp
    const currentTime = Math.min(timestamp - startTime, duration)
    const val = parseInt(easeInOutQuad(currentTime, start, change, duration))
    if (element.scrollTo) {
      element.scrollTo(0, val)
    } else {
      element.scrollTop = val
    }
    if (currentTime < duration) {
      rafId = window.requestAnimationFrame(animateScroll)
    } else {
      rafId = null
      callback()
    }
  }
  rafId = window.requestAnimationFrame(animateScroll)
  return (callback) => {
    cancelCallback = callback
    cancel = true
    if (rafId != null) {
      window.cancelAnimationFrame(rafId)
      rafId = null
      cancelCallback?.()
      onCancel()
    }
  }
}

export default {
  name: 'VirtualizedList',
  props: {
    containerEl: {
      type: String,
      default: 'div',
    },
    containerClass: {
      type: String,
      default: 'virtualized-list',
    },
    contentEl: {
      type: String,
      default: 'div',
    },
    contentClass: {
      type: String,
      default: 'virtualized-list-content',
    },
    itemHeight: {
      type: Number,
      required: true,
    },
    keyName: {
      type: String,
      required: true,
    },
    list: {
      type: Array,
      required: true,
    },
    edgeFade: {
      type: [Boolean, Object],
      default: true,
    },
  },
  emits: ['scroll'],
  setup(props, { emit }) {
    const OVERSCAN = 2
    const views = shallowRef([])
    const dom_scrollContainer = ref(null)
    let isListScrolling = false
    const isListScrollingRef = ref(false)
    let renderedStartIndex = -1
    let renderedEndIndex = -1
    let pendingStartRenderIndex = -1
    let pendingEndRenderIndex = -1
    let pendingFrameId = null
    let cachedList = []
    let cancelScroll = null
    let isAutoScrolling = false
    let scrollToValue = 0
    let isUnmounted = false
    let resizeRafId = null
    const frameIds = new Set()

    const scheduleFrame = callback => {
      const frameId = requestAnimationFrame(() => {
        frameIds.delete(frameId)
        if (isUnmounted) return
        callback()
      })
      frameIds.add(frameId)
    }

    const createList = (startIndex, endIndex) => {
      const cache = cachedList.slice(startIndex, endIndex)
      const list = props.list.slice(startIndex, endIndex).map((item, i) => {
        if (cache[i]) return cache[i]
        const top = (startIndex + i) * props.itemHeight
        const index = startIndex + i
        return cachedList[index] = {
          item,
          top,
          style: {
            position: 'absolute',
            left: 0,
            right: 0,
            top: top + 'px',
            height: props.itemHeight + 'px',
            contain: 'layout style paint',
          },
          index,
          key: item[props.keyName],
        }
      })
      return list
    }

    const updateView = (currentScrollTop) => {
      if (isUnmounted || !dom_scrollContainer.value) return
      currentScrollTop ??= dom_scrollContainer.value.scrollTop
      const itemHeight = props.itemHeight
      const currentStartIndex = Math.floor(currentScrollTop / itemHeight)
      const scrollContainerHeight = dom_scrollContainer.value.clientHeight
      const currentEndIndex = currentStartIndex + Math.ceil(scrollContainerHeight / itemHeight)
      const currentStartRenderIndex = Math.max(currentStartIndex - OVERSCAN, 0)
      const currentEndRenderIndex = Math.min(currentEndIndex + 1 + OVERSCAN, props.list.length)

      if (currentStartRenderIndex !== renderedStartIndex || currentEndRenderIndex !== renderedEndIndex) {
        pendingStartRenderIndex = currentStartRenderIndex
        pendingEndRenderIndex = currentEndRenderIndex
        if (pendingFrameId == null) {
          pendingFrameId = requestAnimationFrame(() => {
            pendingFrameId = null
            if (isUnmounted) return
            renderedStartIndex = pendingStartRenderIndex
            renderedEndIndex = pendingEndRenderIndex
            views.value = createList(pendingStartRenderIndex, pendingEndRenderIndex)
          })
        }
      }
    }

    const setStopScrollStatus = debounce(() => {
      isListScrolling = false
      isListScrollingRef.value = false
    }, 200)
    const onScroll = event => {
      if (!isListScrolling) isListScrolling = isListScrollingRef.value = true
      setStopScrollStatus()

      const currentScrollTop = dom_scrollContainer.value.scrollTop
      updateView(currentScrollTop)
      emit('scroll', event)
    }

    const scrollTo = (scrollTop, animate = false, onScrollEnd) => {
      if (onScrollEnd) {
        void new Promise(resolve => {
          if (cancelScroll) {
            cancelScroll(resolve)
          } else {
            resolve()
          }
        }).then(() => {
          if (animate) {
            isAutoScrolling = true
            scrollToValue = scrollTop
            cancelScroll = handleScroll(dom_scrollContainer.value, scrollTop, 300, () => {
              cancelScroll = null
              isAutoScrolling = false
              onScrollEnd(true)
            }, () => {
              cancelScroll = null
              isAutoScrolling = false
              onScrollEnd('canceled')
            })
          } else {
            dom_scrollContainer.value.scrollTop = scrollTop
          }
        })
      } else {
        dom_scrollContainer.value.scrollTo({
          top: scrollTop,
          behavior: animate ? 'smooth' : 'instant',
        })
      }
    }

    const scrollToIndex = (index, offset = 0, animate = false, onScrollEnd) => {
      scrollTo(Math.max(index * props.itemHeight + offset, 0), animate, onScrollEnd)
    }

    const getScrollTop = () => {
      return isAutoScrolling ? scrollToValue : dom_scrollContainer.value.scrollTop
    }

    const handleResize = () => {
      if (resizeRafId != null) return
      resizeRafId = window.requestAnimationFrame(() => {
        resizeRafId = null
        if (!isUnmounted) updateView()
      })
    }

    const contentStyle = computed(() => {
      const style = {
        display: 'block',
        height: props.list.length * props.itemHeight + 'px',
      }
      if (isListScrollingRef.value) style['pointer-events'] = 'none'
      return style
    })

    const handleReset = list => {
      cachedList = Array(list.length)
      renderedStartIndex = -1
      renderedEndIndex = -1
      if (pendingFrameId != null) {
        window.cancelAnimationFrame(pendingFrameId)
        pendingFrameId = null
      }
      if (cachedList.length) {
        void nextTick(() => {
          scheduleFrame(() => {
            updateView()
          })
        })
      } else {
        views.value = []
      }
    }
    watch(() => props.itemHeight, () => {
      handleReset(props.list)
    })
    watch(() => props.list, (list) => {
      handleReset(list)
    })

    onMounted(() => {
      dom_scrollContainer.value.addEventListener('scroll', onScroll, {
        capture: false,
        passive: true,
      })
      cachedList = Array(props.list.length)
      renderedStartIndex = -1
      renderedEndIndex = -1

      if (props.list.length) {
        void nextTick(() => {
          scheduleFrame(() => {
            updateView()
          })
        })
      }
      window.addEventListener('resize', handleResize)
    })
    onBeforeUnmount(() => {
      isUnmounted = true
      if (resizeRafId != null) {
        window.cancelAnimationFrame(resizeRafId)
        resizeRafId = null
      }
      if (pendingFrameId != null) {
        window.cancelAnimationFrame(pendingFrameId)
        pendingFrameId = null
      }
      frameIds.forEach(frameId => {
        window.cancelAnimationFrame(frameId)
      })
      frameIds.clear()
      dom_scrollContainer.value?.removeEventListener('scroll', onScroll)
      window.removeEventListener('resize', handleResize)
      if (cancelScroll) cancelScroll()
      cachedList = []
      views.value = []
    })

    return {
      views,
      dom_scrollContainer,
      contentStyle,
      scrollTo,
      scrollToIndex,
      getScrollTop,
    }
  },
}
</script>
