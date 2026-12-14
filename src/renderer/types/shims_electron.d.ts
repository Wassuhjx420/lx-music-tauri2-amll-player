declare namespace Electron {
  interface Size {
    width: number
    height: number
  }
  interface Rectangle {
    x: number
    y: number
    width: number
    height: number
  }
  interface IpcRendererEvent {
    ports: MessagePort[]
    [key: string]: any
  }
  interface IpcMainEvent {
    [key: string]: any
  }
  interface IpcMainInvokeEvent {
    [key: string]: any
  }
  interface BrowserWindow {
    [key: string]: any
  }
  interface ProgressBarOptions {
    mode: 'none' | 'normal' | 'indeterminate' | 'error' | 'paused'
  }
  interface FileFilter {
    extensions: string[]
    name: string
  }
  interface OpenDialogOptions {
    title?: string
    defaultPath?: string
    buttonLabel?: string
    filters?: FileFilter[]
    properties?: string[]
  }
  interface OpenDialogReturnValue {
    canceled: boolean
    filePaths: string[]
  }
  interface SaveDialogOptions {
    title?: string
    defaultPath?: string
    buttonLabel?: string
    filters?: FileFilter[]
    properties?: string[]
  }
  interface SaveDialogReturnValue {
    canceled: boolean
    filePath?: string
  }
}

declare module 'electron-updater' {
  export interface ProgressInfo {
    total: number
    delta: number
    transferred: number
    percent: number
    bytesPerSecond: number
  }
  export interface UpdateInfo {
    version: string
    files?: unknown[]
    releaseName?: string | null
    releaseNotes?: string | null
    releaseDate?: string
  }
  export interface UpdateDownloadedEvent extends UpdateInfo {
    downloadedFile?: string
  }
}

declare var staticPath: string
