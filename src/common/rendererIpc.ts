import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { DISLIKE_EVENT_NAME, HOTKEY_RENDERER_EVENT_NAME } from './ipcNames'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

interface ListenerEntry {
  cancelled: boolean
  unlisten: UnlistenFn | null
}

const listenerMap = new Map<string, Map<(...args: any[]) => any, ListenerEntry>>()

export function rendererSend(name: string): void
export function rendererSend<T>(name: string, params: T): void
export function rendererSend<T>(name: string, params?: T): void {
  if (!hasTauri()) return
  void invoke('lx_ipc_send', { channel: name, payload: params ?? null }).catch(err => {
    console.error(`[ipc send] ${name} failed:`, err)
  })
}

export function rendererSendSync(name: string): void
export function rendererSendSync<T>(name: string, params: T): void
export function rendererSendSync<T>(name: string, params?: T): void {
  rendererSend(name, params)
}

export async function rendererInvoke(name: string): Promise<void>
export async function rendererInvoke<V>(name: string): Promise<V>
export async function rendererInvoke<T>(name: string, params: T): Promise<void>
export async function rendererInvoke<T, V>(name: string, params: T): Promise<V>
export async function rendererInvoke<T, V>(name: string, params?: T): Promise<V> {
  if (!hasTauri()) {
    throw new Error(`Tauri runtime unavailable for ipc channel: ${name}`)
  }
  const result = await invoke<unknown>('lx_ipc_invoke', { channel: name, payload: params ?? null })

  if (name === DISLIKE_EVENT_NAME.get_dislike_music_infos && result != null && typeof result === 'object') {
    const data = result as {
      names?: string[] | Set<string>
      singerNames?: string[] | Set<string>
      musicNames?: string[] | Set<string>
      rules?: string
    }
    return {
      names: data.names instanceof Set ? data.names : new Set(Array.isArray(data.names) ? data.names : []),
      singerNames: data.singerNames instanceof Set ? data.singerNames : new Set(Array.isArray(data.singerNames) ? data.singerNames : []),
      musicNames: data.musicNames instanceof Set ? data.musicNames : new Set(Array.isArray(data.musicNames) ? data.musicNames : []),
      rules: typeof data.rules === 'string' ? data.rules : '',
    } as V
  }

  if (name === HOTKEY_RENDERER_EVENT_NAME.status && result != null && !(result instanceof Map)) {
    if (Array.isArray(result)) {
      return new Map(result as Array<[string, any]>) as V
    }
    if (typeof result === 'object') {
      return new Map(Object.entries(result as Record<string, any>)) as V
    }
  }

  return result as V
}

export function rendererOn(name: string, listener: LX.IpcRendererEventListener): void
export function rendererOn<T>(name: string, listener: LX.IpcRendererEventListenerParams<T>): void
export function rendererOn<T>(name: string, listener: LX.IpcRendererEventListenerParams<T>): void {
  if (!hasTauri()) return
  let channelListeners = listenerMap.get(name)
  if (!channelListeners) {
    channelListeners = new Map()
    listenerMap.set(name, channelListeners)
  }
  if (channelListeners.has(listener)) return

  const entry: ListenerEntry = {
    cancelled: false,
    unlisten: null,
  }
  channelListeners.set(listener, entry)

  void listen<T>(name, event => {
    if (entry.cancelled) return
    listener({ event: event as unknown as Electron.IpcRendererEvent, params: event.payload })
  }).then(unlisten => {
    if (entry.cancelled) {
      unlisten()
    } else {
      entry.unlisten = unlisten
    }
  }).catch(err => {
    console.error(`[ipc listen] ${name} failed:`, err)
  })
}

export function rendererOnce(name: string, listener: LX.IpcRendererEventListener): void
export function rendererOnce<T>(name: string, listener: LX.IpcRendererEventListenerParams<T>): void
export function rendererOnce<T>(name: string, listener: LX.IpcRendererEventListenerParams<T>): void {
  const wrapper: LX.IpcRendererEventListenerParams<T> = (payload) => {
    rendererOff(name, wrapper)
    listener(payload)
  }
  rendererOn(name, wrapper)
}

export const rendererOff = (name: string, listener: (...args: any[]) => any) => {
  const channelListeners = listenerMap.get(name)
  if (!channelListeners) return
  const entry = channelListeners.get(listener)
  if (!entry) return
  entry.cancelled = true
  if (entry.unlisten) {
    try { entry.unlisten() } catch {}
  }
  channelListeners.delete(listener)
  if (channelListeners.size === 0) listenerMap.delete(name)
}

export const rendererOffAll = (name: string) => {
  const channelListeners = listenerMap.get(name)
  if (!channelListeners) return
  for (const entry of channelListeners.values()) {
    entry.cancelled = true
    if (entry.unlisten) {
      try { entry.unlisten() } catch {}
    }
  }
  channelListeners.clear()
  listenerMap.delete(name)
}
