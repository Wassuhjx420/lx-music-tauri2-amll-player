import { invoke } from '@tauri-apps/api/core'
import { openUrl as openerOpenUrl } from '@tauri-apps/plugin-opener'
import { readText as clipboardReadTextAsync, writeText as clipboardWriteTextAsync } from '@tauri-apps/plugin-clipboard-manager'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

/**
 * 在资源管理器中打开目录
 * @param {string} dir
 */
export const openDirInExplorer = (dir: string) => {
  if (!hasTauri() || !dir) return
  void invoke('show_item_in_folder', { path: dir }).catch(err => {
    console.error('[openDirInExplorer] failed:', err)
  })
}

/**
 * 在浏览器打开URL
 * @param {*} url
 */
export const openUrl = async(url: string) => {
  if (!/^https?:\/\//.test(url)) return
  if (hasTauri()) {
    await openerOpenUrl(url)
  } else {
    window.open(url, '_blank', 'noopener')
  }
}

/**
 * 复制文本到剪贴板
 * @param str
 */
export const clipboardWriteText = (str: string) => {
  if (hasTauri()) {
    void clipboardWriteTextAsync(str).catch(err => {
      console.error('[clipboardWriteText] failed:', err)
    })
  } else if (navigator.clipboard?.writeText) {
    void navigator.clipboard.writeText(str).catch(() => {})
  }
}

/**
 * 从剪贴板读取文本
 * @returns
 */
export const clipboardReadText = async(): Promise<string> => {
  if (hasTauri()) {
    try {
      return (await clipboardReadTextAsync()) ?? ''
    } catch (err) {
      console.error('[clipboardReadText] failed:', err)
      return ''
    }
  }
  if (navigator.clipboard?.readText) {
    try {
      return await navigator.clipboard.readText()
    } catch {
      return ''
    }
  }
  return ''
}

export const encodePath = (path: string) => {
  // https://github.com/lyswhut/lx-music-desktop/issues/963
  // https://github.com/lyswhut/lx-music-desktop/issues/1461
  return path.replaceAll('%', '%25').replaceAll('#', '%23')
}
