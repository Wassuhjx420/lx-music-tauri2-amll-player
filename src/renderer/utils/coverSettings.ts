import { appSetting, updateSetting } from '@renderer/store/setting'

export interface CoverOverride {
  staticUrl: string | null
  motionUrl: string | null
  provider: string
}

type PlayableMusicInfo = LX.Music.MusicInfo | LX.Download.ListItem

const maxCoverOverrides = 100

const unwrapMusicInfo = (musicInfo: PlayableMusicInfo): LX.Music.MusicInfo => {
  return 'progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo
}

const normalizeUrl = (value: unknown) => {
  if (typeof value != 'string' || !value) return null
  try {
    const url = new URL(value)
    return url.protocol == 'http:' || url.protocol == 'https:' ? url.href : null
  } catch {
    return null
  }
}

export const getCoverOverrideKey = (musicInfo: PlayableMusicInfo) => {
  const currentMusicInfo = unwrapMusicInfo(musicInfo)
  return `${currentMusicInfo.source}:${currentMusicInfo.id}`
}

export const getOriginalCoverUrl = (musicInfo: PlayableMusicInfo) => {
  return unwrapMusicInfo(musicInfo).meta.picUrl ?? null
}

export const getCoverOverrides = (): Record<string, CoverOverride> => {
  try {
    const parsed = JSON.parse(appSetting['player.coverOverrides'])
    if (!parsed || typeof parsed != 'object' || Array.isArray(parsed)) return {}

    const overrides: Record<string, CoverOverride> = {}
    for (const [key, value] of Object.entries(parsed)) {
      if (!value || typeof value != 'object' || Array.isArray(value)) continue
      const record = value as Record<string, unknown>
      const staticUrl = normalizeUrl(record.staticUrl)
      const motionUrl = normalizeUrl(record.motionUrl)
      const provider = typeof record.provider == 'string' ? record.provider : 'manual'
      if (!staticUrl && !motionUrl && provider != 'source') continue
      overrides[key] = { staticUrl, motionUrl, provider }
    }
    return overrides
  } catch {
    return {}
  }
}

export const getCoverOverride = (musicInfo: PlayableMusicInfo) => {
  return getCoverOverrides()[getCoverOverrideKey(musicInfo)] ?? null
}

const saveCoverOverrides = (overrides: Record<string, CoverOverride>) => {
  const entries = Object.entries(overrides)
  const limitedOverrides = Object.fromEntries(entries.slice(-maxCoverOverrides))
  const value = JSON.stringify(limitedOverrides)
  appSetting['player.coverOverrides'] = value
  updateSetting({ 'player.coverOverrides': value })
}

export const saveCoverOverride = (musicInfo: PlayableMusicInfo, override: CoverOverride) => {
  const overrides = getCoverOverrides()
  const key = getCoverOverrideKey(musicInfo)
  Reflect.deleteProperty(overrides, key)
  overrides[key] = {
    staticUrl: normalizeUrl(override.staticUrl),
    motionUrl: normalizeUrl(override.motionUrl),
    provider: override.provider || 'manual',
  }
  saveCoverOverrides(overrides)
}

export const removeCoverOverride = (musicInfo: PlayableMusicInfo) => {
  const overrides = getCoverOverrides()
  Reflect.deleteProperty(overrides, getCoverOverrideKey(musicInfo))
  saveCoverOverrides(overrides)
}
