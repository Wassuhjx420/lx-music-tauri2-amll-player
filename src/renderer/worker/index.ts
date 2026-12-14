import type * as Comlink from 'comlink'
import { isDeepSleeping, onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import {
  createMainWorker,
  createDownloadWorker,
  type ManagedWorker,
} from './utils'

const WORKER_IDLE_TIMEOUT = 20_000

let downloadWorkerBusy = false
let downloadWorkerController: { scheduleIdleTerminate: () => void } | null = null

export const setDownloadWorkerBusy = (busy: boolean) => {
  downloadWorkerBusy = busy
  if (!busy) {
    downloadWorkerController?.scheduleIdleTerminate()
  }
}

interface LazyWorkerOptions {
  idleTimeoutMs?: number
  canTerminate?: () => boolean
}

const createManagedLazyWorker = <T>(
  factory: () => ManagedWorker<T>,
  { idleTimeoutMs = WORKER_IDLE_TIMEOUT, canTerminate }: LazyWorkerOptions = {},
) => {
  let instance: ManagedWorker<T> | null = null
  let inFlight = 0
  let idleTimer: ReturnType<typeof setTimeout> | null = null

  const clearIdleTimer = () => {
    if (idleTimer != null) {
      clearTimeout(idleTimer)
      idleTimer = null
    }
  }

  const terminateIfIdle = () => {
    clearIdleTimer()
    if (!instance || inFlight > 0) return
    if (canTerminate && !canTerminate()) return
    const current = instance
    instance = null
    current.terminate()
  }

  const scheduleIdleTerminate = () => {
    clearIdleTimer()
    if (!instance || inFlight > 0) return
    if (canTerminate && !canTerminate()) return
    if (isDeepSleeping.value) {
      terminateIfIdle()
      return
    }
    idleTimer = setTimeout(() => {
      idleTimer = null
      terminateIfIdle()
    }, idleTimeoutMs)
  }

  onWindowDeepSleep(() => {
    terminateIfIdle()
  })

  const ensure = () => {
    instance ??= factory()
    return instance
  }

  const target: Comlink.Remote<T> = Object.create(Object.prototype)
  const proxy = new Proxy(target, {
    get(_target, prop) {
      if (prop === 'then') return undefined
      const current = ensure()
      const value = Reflect.get(current.remote, prop)
      if (typeof value !== 'function') return value

      return (...args: unknown[]) => {
        clearIdleTimer()
        inFlight++
        let settled = false
        const finish = () => {
          if (settled) return
          settled = true
          inFlight = Math.max(0, inFlight - 1)
          if (inFlight === 0) scheduleIdleTerminate()
        }
        try {
          const result = (value as (...fnArgs: unknown[]) => unknown)(...args)
          if (result != null && typeof (result as PromiseLike<unknown>).then === 'function') {
            return (result as Promise<unknown>).finally(finish)
          }
          finish()
          return result
        } catch (err) {
          finish()
          throw err
        }
      }
    },
  })

  return {
    proxy,
    scheduleIdleTerminate,
  }
}

export default () => {
  const mainWorker = createManagedLazyWorker<LX.WorkerMainTypes>(createMainWorker)
  const downloadWorker = createManagedLazyWorker<LX.WorkerDownloadTypes>(createDownloadWorker, {
    canTerminate: () => !downloadWorkerBusy,
  })
  downloadWorkerController = {
    scheduleIdleTerminate: downloadWorker.scheduleIdleTerminate,
  }

  return {
    main: mainWorker.proxy,
    download: downloadWorker.proxy,
  }
}
