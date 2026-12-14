import { invoke } from '@tauri-apps/api/core'
import { proxy } from '@renderer/store'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export const isRemoteAudioUrl = (url: string) =>
  /^https?:\/\//i.test(url) &&
  !/^https?:\/\/(?:127\.0\.0\.1|localhost|asset\.localhost|lxaudio\.localhost)(?::|\/|$)/i.test(url)

const getAudioProxyConfig = () => {
  if (proxy.enable && proxy.host) {
    return {
      host: proxy.host,
      port: String(proxy.port ?? ''),
    }
  }
  if (proxy.envProxy?.host) {
    return {
      host: proxy.envProxy.host,
      port: String(proxy.envProxy.port ?? ''),
    }
  }
  return null
}

export const resolveAudioProxyUrl = async(url: string): Promise<string> => {
  if (!url || !hasTauri() || !isRemoteAudioUrl(url)) return url
  try {
    return await invoke<string>('audio_register_source', {
      url,
      proxy: getAudioProxyConfig(),
      headers: null,
    })
  } catch (err) {
    console.warn('[audioProxy] register failed, fallback to direct url:', err)
    return url
  }
}

export const prefetchAudioProxyUrl = async(url: string): Promise<boolean> => {
  if (!url || !hasTauri() || !isRemoteAudioUrl(url)) return false
  try {
    return await invoke<boolean>('audio_prefetch_source', {
      url,
      proxy: getAudioProxyConfig(),
      headers: null,
    })
  } catch (err) {
    console.warn('[audioProxy] prefetch failed:', err)
    return false
  }
}
