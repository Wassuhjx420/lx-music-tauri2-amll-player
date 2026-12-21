import { invoke } from '@tauri-apps/api/core'
import { buildLyrics } from './lrcTool'

interface WriteMetaInfo {
  filePath: string
  title?: string
  artist?: string
  album?: string
  APIC?: string | null
  isEmbedLyricLx?: boolean
  isEmbedLyricT?: boolean
  isEmbedLyricR?: boolean
}

export const writeMeta = async(
  info: WriteMetaInfo,
  lyric: LX.Music.LyricInfo,
  proxy?: { host: string, port: number },
) => {
  let embeddedLyric = ''
  if (lyric?.lyric) {
    embeddedLyric = buildLyrics(
      lyric,
      Boolean(info.isEmbedLyricLx),
      Boolean(info.isEmbedLyricT),
      Boolean(info.isEmbedLyricR),
    )
  }

  await invoke('download_write_meta', {
    req: {
      filePath: info.filePath,
      title: info.title ?? null,
      artist: info.artist ?? null,
      album: info.album ?? null,
      lyric: embeddedLyric || null,
      apicUrl: info.APIC ?? null,
      proxy: proxy ? { host: proxy.host, port: String(proxy.port) } : null,
    },
  }).catch(err => {
    console.warn('[download] writeMeta failed:', err)
  })
}

export { saveLrc } from './utils'
