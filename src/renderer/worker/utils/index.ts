import type * as Comlink from 'comlink'
import * as mainCommon from '../main/common'
import * as mainList from '../main/list'
import * as mainMusic from '../main/music'
import * as downloadCommon from '../download/common'
import * as downloadTask from '../download/download'

export type MainTypes = Comlink.Remote<LX.WorkerMainTypes>
export type DownloadTypes = Comlink.Remote<LX.WorkerDownloadTypes>

export interface ManagedWorker<T> {
  remote: Comlink.Remote<T>
  terminate: () => void
}

const createInProcessRemote = <T extends Record<string, any>>(targetObj: T): Comlink.Remote<T> => {
  return new Proxy({} as Comlink.Remote<T>, {
    get(_target, prop) {
      if (prop === 'then') return undefined
      const fn = targetObj[prop as keyof T]
      if (typeof fn !== 'function') return fn
      return async(...args: unknown[]) => (fn as (...fnArgs: unknown[]) => unknown)(...args)
    },
  })
}

export const createMainWorker = (): ManagedWorker<LX.WorkerMainTypes> => {
  const remote = createInProcessRemote(Object.assign({}, mainCommon, mainList, mainMusic)) as unknown as Comlink.Remote<LX.WorkerMainTypes>
  return {
    remote,
    terminate: () => {},
  }
}

export const createDownloadWorker = (): ManagedWorker<LX.WorkerDownloadTypes> => {
  const remote = createInProcessRemote(Object.assign({}, downloadCommon, downloadTask)) as unknown as Comlink.Remote<LX.WorkerDownloadTypes>
  return {
    remote,
    terminate: () => {},
  }
}

export const proxyCallback = <Args extends any[]>(callback: (...T: Args) => void) => {
  return callback
}
