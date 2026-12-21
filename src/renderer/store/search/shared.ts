const AGGREGATED_SOURCE_TIMEOUT = 6000
const PARTIAL_FLUSH_DELAY = 150

/**
 * 为聚合搜索的每个音源添加超时期限与兜底，并在首批结果到达后合并节流刷入视图，
 * 避免单个慢源或挂死接口长时间阻塞整页搜索结果与 loading 状态。
 */
export const runAggregatedTasks = async<T extends { list: unknown[] }>({
  tasks,
  fallback,
  onFlush,
  isStale,
  timeoutMs = AGGREGATED_SOURCE_TIMEOUT,
}: {
  tasks: Array<{ source: LX.OnlineSource, promise: Promise<T> }>
  fallback: (source: LX.OnlineSource) => T
  onFlush: (results: T[], isFinal: boolean) => void
  isStale: () => boolean
  timeoutMs?: number
}): Promise<T[]> => {
  const results = new Array<T>(tasks.length)
  let remaining = tasks.length
  let flushTimer: ReturnType<typeof setTimeout> | null = null

  const clearFlushTimer = () => {
    if (flushTimer != null) {
      clearTimeout(flushTimer)
      flushTimer = null
    }
  }

  const collectReady = (): T[] => results.filter((r): r is T => r !== undefined)

  return new Promise(resolve => {
    if (remaining === 0) {
      if (!isStale()) onFlush([], true)
      resolve([])
      return
    }

    const schedulePartial = () => {
      if (flushTimer != null || remaining <= 0) return
      flushTimer = setTimeout(() => {
        flushTimer = null
        if (isStale()) return
        const ready = collectReady()
        if (ready.some(item => item.list.length > 0)) {
          onFlush(ready, false)
        }
      }, PARTIAL_FLUSH_DELAY)
    }

    tasks.forEach(({ source, promise }, index) => {
      let settled = false
      const finish = (value: T) => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        results[index] = value
        remaining--

        if (remaining === 0) {
          clearFlushTimer()
          if (isStale()) {
            resolve([])
            return
          }
          const finalResults = collectReady()
          onFlush(finalResults, true)
          resolve(finalResults)
          return
        }

        if (value.list.length > 0 && !isStale()) {
          schedulePartial()
        }
      }

      const timer = setTimeout(() => {
        finish(fallback(source))
      }, timeoutMs)

      void promise.then(finish).catch(error => {
        console.log(error)
        finish(fallback(source))
      })
    })
  })
}
