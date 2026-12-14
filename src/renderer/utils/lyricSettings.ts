import { appSetting } from '@renderer/store/setting'

export const appleMusicCredentialSettingKeys: Array<keyof LX.AppSetting> = [
  'lyric.apple.authorization',
  'lyric.apple.mediaUserToken',
]

export const stripAppleMusicCredentials = (setting: Partial<LX.AppSetting>) => {
  const {
    'lyric.apple.authorization': _authorization,
    'lyric.apple.mediaUserToken': _mediaUserToken,
    ...result
  } = setting
  return result
}

export const getLyricArtistMappingKey = (musicInfo: LX.Music.MusicInfo) => {
  return `${musicInfo.source}:${musicInfo.id}`
}

export const getLyricArtistMappings = (): Record<string, string> => {
  try {
    const parsed = JSON.parse(appSetting['lyric.artistMappings'])
    if (!parsed || typeof parsed != 'object' || Array.isArray(parsed)) return {}
    const mappings: Record<string, string> = {}
    for (const [key, value] of Object.entries(parsed)) {
      if (typeof value == 'string') mappings[key] = value
    }
    return mappings
  } catch {
    return {}
  }
}

export const getLyricArtistMapping = (musicInfo: LX.Music.MusicInfo) => {
  return getLyricArtistMappings()[getLyricArtistMappingKey(musicInfo)]?.trim() || ''
}
