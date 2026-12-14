import { invoke } from '@tauri-apps/api/core'

export const decodeKrc = async(data) => {
  const base64Data = typeof data === 'string'
    ? data
    : Buffer.from(data).toString('base64')
  return invoke('decode_krc', { data: base64Data })
}
