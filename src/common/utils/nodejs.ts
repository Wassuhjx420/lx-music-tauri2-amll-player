import CryptoJS from 'crypto-js'
import { invoke } from '@tauri-apps/api/core'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

const normalizeWinPath = (p: string): string => {
  if (!p) return ''
  return p.replace(/\//g, '\\')
}

export const joinPath = (...paths: string[]): string => {
  const valid = paths.filter(Boolean)
  if (!valid.length) return ''
  const useBackslash = valid.some(p => p.includes('\\') || /^[a-zA-Z]:/.test(p))
  const sep = useBackslash ? '\\' : '/'
  const parts: string[] = []
  let prefix = ''

  for (let i = 0; i < valid.length; i++) {
    let seg = valid[i]
    if (i === 0) {
      if (seg.startsWith('\\\\')) {
        prefix = '\\\\'
        seg = seg.slice(2)
      } else if (/^[a-zA-Z]:[\\/]/.test(seg)) {
        prefix = seg.slice(0, 2) + sep
        seg = seg.slice(3)
      } else if (seg.startsWith('/') || seg.startsWith('\\')) {
        prefix = sep
        seg = seg.slice(1)
      }
    }
    for (const part of seg.split(/[\\/]+/)) {
      if (!part || part === '.') continue
      if (part === '..') {
        if (parts.length > 0 && parts[parts.length - 1] !== '..') {
          parts.pop()
        } else if (!prefix) {
          parts.push('..')
        }
      } else {
        parts.push(part)
      }
    }
  }
  return prefix + parts.join(sep)
}

export const extname = (p: string): string => {
  if (!p) return ''
  const base = basename(p)
  const idx = base.lastIndexOf('.')
  if (idx <= 0) return ''
  return base.slice(idx)
}

export const basename = (p: string, ext?: string): string => {
  if (!p) return ''
  const cleaned = p.replace(/[\\/]+$/, '')
  const idx = Math.max(cleaned.lastIndexOf('/'), cleaned.lastIndexOf('\\'))
  let base = idx >= 0 ? cleaned.slice(idx + 1) : cleaned
  if (ext && base.endsWith(ext)) {
    base = base.slice(0, base.length - ext.length)
  }
  return base
}

export const dirname = (p: string): string => {
  if (!p) return '.'
  const cleaned = p.replace(/[\\/]+$/, '')
  const idx = Math.max(cleaned.lastIndexOf('/'), cleaned.lastIndexOf('\\'))
  if (idx < 0) return '.'
  if (idx === 0) return cleaned[0]
  if (idx === 2 && /^[a-zA-Z]:/.test(cleaned)) return cleaned.slice(0, 3)
  return cleaned.slice(0, idx)
}

export interface FileStatsLike {
  size: number
  isFile: () => boolean
  isDirectory: () => boolean
  mtimeMs: number
}

/**
 * 检查路径是否存在
 * @param {*} path 路径
 */
export const checkPath = async(path: string): Promise<boolean> => {
  if (!path || !hasTauri()) return false
  return invoke<boolean>('fs_check_path', { path }).catch(() => false)
}

/**
 * 检查路径并创建目录
 * @param path
 * @returns
 */
export const checkAndCreateDir = async(path: string): Promise<boolean> => {
  if (!path || !hasTauri()) return false
  return invoke<boolean>('fs_check_and_create_dir', { path }).catch(() => false)
}

export const getFileStats = async(path: string): Promise<FileStatsLike | null> => {
  if (!path || !hasTauri()) return null
  const stats = await invoke<{ size: number, isFile: boolean, isDir: boolean, mtimeMs: number } | null>('fs_get_file_stats', { path }).catch(() => null)
  if (!stats) return null
  return {
    size: stats.size,
    mtimeMs: stats.mtimeMs,
    isFile: () => stats.isFile,
    isDirectory: () => stats.isDir,
  }
}

/**
 * 检查路径并创建目录
 * @param path
 * @returns
 */
export const createDir = async(path: string): Promise<void> => {
  if (!hasTauri()) return
  await invoke('fs_create_dir', { path })
}

export const removeFile = async(path: string): Promise<void> => {
  if (!hasTauri()) return
  await invoke('fs_remove_file', { path })
}

export const readFile = async(path: string): Promise<Buffer> => {
  if (!hasTauri()) throw new Error('Tauri unavailable')
  const bytes = await invoke<number[]>('fs_read_file', { path })
  return Buffer.from(bytes)
}

/**
 * 创建 MD5 hash
 * @param {*} str
 */
export const toMD5 = (str: string) => CryptoJS.MD5(str).toString()

export const gzipData = async(str: string): Promise<Buffer> => {
  if (!hasTauri()) throw new Error('Tauri unavailable')
  const bytes = await invoke<number[]>('fs_gzip', { data: str })
  return Buffer.from(bytes)
}

export const gunzipData = async(buf: Buffer): Promise<string> => {
  if (!hasTauri()) throw new Error('Tauri unavailable')
  return invoke<string>('fs_gunzip', { data: Array.from(buf) })
}

/**
 * 保存lx配置文件
 * @param path 保存路径
 * @param data 数据
 */
export const saveLxConfigFile = async(path: string, data: any) => {
  if (!hasTauri()) return
  if (!path.endsWith('.lxmc')) path += '.lxmc'
  await invoke('fs_save_lx_config', { path, jsonStr: JSON.stringify(data) })
}

/**
 * 读取lx配置文件
 * @param path 文件路径
 * @returns 数据
 */
export const readLxConfigFile = async(path: string): Promise<any> => {
  if (!hasTauri()) return null
  const text = await invoke<string>('fs_read_lx_config', { path })
  if (!text) return text
  let data = JSON.parse(text)

  // 修复v1.14.0出现的导出数据被序列化两次的问题
  if (typeof data != 'object') {
    try {
      data = JSON.parse(data)
    } catch {
      return data
    }
  }
  return data
}

export const saveStrToFile = async(path: string, str: string | Buffer): Promise<void> => {
  if (!hasTauri()) return
  const bytes = typeof str === 'string'
    ? Array.from(Buffer.from(str, 'utf8'))
    : Array.from(str)
  await invoke('fs_write_file', { path: normalizeWinPath(path), data: bytes })
}

export const b64DecodeUnicode = (str: string): string => {
  return Buffer.from(str, 'base64').toString()
}

export const copyFile = async(sourcePath: string, distPath: string) => {
  if (!hasTauri()) return
  await invoke('fs_copy_file', { sourcePath, distPath })
}

export const moveFile = async(sourcePath: string, distPath: string) => {
  if (!hasTauri()) return
  await invoke('fs_move_file', { sourcePath, distPath })
}

export const getAddress = (): string[] => {
  return []
}

export const triggerNodeGc = () => {
  if (!hasTauri()) return
  void invoke('trim_backend_memory').catch(() => {})
}
