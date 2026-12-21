import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { joinPath } from '@common/utils/nodejs'
import { createDownloadInfo } from './utils'

interface DownloadTaskEventPayload {
  id: string
  action: 'start' | 'progress' | 'complete' | 'refreshUrl' | 'error'
  data: any
}

interface RustProxyConfig {
  host: string
  port: string
}

const taskCallbacks = new Map<string, (action: LX.Download.DownloadTaskActions) => void>()
const unlistenFns: UnlistenFn[] = []
let downloadEventListenerPromise: Promise<void> | null = null

const toRustProxy = (proxy?: { host: string, port: number }): RustProxyConfig | null => {
  return proxy ? { host: proxy.host, port: String(proxy.port) } : null
}

const getErrorMessage = (err: unknown, fallback: string): string => {
  if (err instanceof Error && err.message) return err.message
  if (typeof err === 'string' && err) return err
  if (err && typeof err === 'object' && 'message' in err) {
    const message = (err as { message?: unknown }).message
    if (typeof message === 'string' && message) return message
  }
  return fallback
}

const handleDownloadTaskEvent = (payload: DownloadTaskEventPayload) => {
  if (!payload) return
  const callback = taskCallbacks.get(payload.id)
  if (!callback) return

  switch (payload.action) {
    case 'start':
      callback({ action: 'start' })
      break
    case 'complete':
      taskCallbacks.delete(payload.id)
      callback({ action: 'complete' })
      break
    case 'refreshUrl':
      callback({ action: 'refreshUrl' })
      break
    case 'progress':
      callback({ action: 'progress', data: payload.data as LX.Download.ProgressInfo })
      break
    case 'error': {
      taskCallbacks.delete(payload.id)
      const message = payload.data && typeof payload.data === 'object' && typeof payload.data.message === 'string'
        ? payload.data.message
        : String(payload.data ?? 'Download failed')
      callback({ action: 'error', data: { message } })
      break
    }
  }
}

const ensureDownloadEventListener = async(): Promise<void> => {
  if (!downloadEventListenerPromise) {
    downloadEventListenerPromise = listen<DownloadTaskEventPayload>('download_task_event', event => {
      handleDownloadTaskEvent(event.payload)
    }).then(unlisten => {
      unlistenFns.push(unlisten)
    }).catch(err => {
      downloadEventListenerPromise = null
      throw err
    })
  }
  return downloadEventListenerPromise
}

export const checkList = (list: LX.Download.ListItem[], musicInfo: LX.Music.MusicInfo, quality: LX.Quality, ext: string): boolean => {
  return list.some(s => s.id === musicInfo.id && (s.metadata.quality === quality || s.metadata.ext === ext))
}

export const createDownloadTasks = (
  list: LX.Music.MusicInfoOnline[],
  quality: LX.Quality,
  fileNameFormat: string,
  qualityList: LX.QualityList,
  listId?: string,
): LX.Download.ListItem[] => {
  return list.map(musicInfo => {
    return createDownloadInfo(musicInfo, quality, fileNameFormat, qualityList, listId)
  }).filter(Boolean)
}

export const updateUrl = (id: string, url: string) => {
  void invoke('download_update_url', { id, url }).catch(() => {})
}

export const startTask = async(
  downloadInfo: LX.Download.ListItem,
  savePath: string,
  skipExistFile: boolean,
  callback: (action: LX.Download.DownloadTaskActions) => void,
  proxy?: { host: string, port: number },
) => {
  const url = downloadInfo.metadata.url
  if (!url) {
    callback({ action: 'error', data: { message: 'Download URL is empty' } })
    return
  }

  try {
    await ensureDownloadEventListener()
    taskCallbacks.set(downloadInfo.id, callback)
    const filePath = downloadInfo.metadata.filePath || joinPath(savePath, downloadInfo.metadata.fileName)
    await invoke('download_start', {
      req: {
        id: downloadInfo.id,
        url,
        savePath,
        filePath,
        skipExistFile,
        proxy: toRustProxy(proxy),
      },
    })
  } catch (err) {
    taskCallbacks.delete(downloadInfo.id)
    callback({ action: 'error', data: { message: getErrorMessage(err, 'Download start failed') } })
  }
}

export const pauseTask = async(id: string) => {
  taskCallbacks.delete(id)
  await invoke('download_pause', { id }).catch(() => {})
}

export const removeTask = async(id: string) => {
  taskCallbacks.delete(id)
  await invoke('download_remove', { id, removePart: false }).catch(() => {})
}
