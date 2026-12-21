// import { getListFromState } from './list'
// import { downloadList } from './download'


// export const getList = (listId: string | null): LX.Download.ListItem[] | LX.Music.MusicInfo[] => {
//   return listId == 'download' ? downloadList : getListFromState(listId)
// }
import { convertFileSrc } from '@tauri-apps/api/core'
import { encodePath, isUrl } from '@common/utils/common'
import { joinPath } from '@common/utils/nodejs'
import { markRaw, shallowReactive } from '@common/utils/vueTools'
import { getThemes as getTheme } from '@renderer/utils/ipc'
import { qualityList, themeInfo } from './index'
import { applyYmTheme } from '@renderer/utils/ymTheme'

export const assertApiSupport = (source: LX.Source): boolean => {
  return source == 'local' || qualityList.value[source] != null
}

export const buildBgUrl = (originUrl: string, dataPath: string): string => {
  if (isUrl(originUrl)) return `url(${originUrl})`
  const fullPath = joinPath(dataPath, originUrl)
  if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
    return `url(${convertFileSrc(fullPath)})`
  }
  return `url(file:///${encodePath(fullPath.replaceAll('\\', '/'))})`
}

export const getThemes = (callback: (themeInfo: LX.ThemeInfo) => void) => {
  if (themeInfo.themes.length) {
    callback(themeInfo)
    return
  }
  void getTheme().then(info => {
    themeInfo.themes = markRaw(info.themes)
    themeInfo.userThemes = shallowReactive(info.userThemes)
    themeInfo.dataPath = info.dataPath
    callback(themeInfo)
  })
}
export const buildThemeColors = (theme: LX.Theme, dataPath: string) => {
  const rawBg = theme.config.extInfo['--background-image']
  const isSolidBlackTheme = theme.id === 'black'
  const hasBg = !isSolidBlackTheme && Boolean(rawBg && rawBg != 'none')
  if (theme.isCustom && hasBg) {
    theme = copyTheme(theme)
    theme.config.extInfo['--background-image'] = buildBgUrl(theme.config.extInfo['--background-image'], dataPath)
  }
  const colors: Record<string, string> = {
    ...theme.config.themeColors,
    ...theme.config.extInfo,
    ...(isSolidBlackTheme ? { '--background-image': 'none' } : null),
    '--ui-is-dark': theme.isDark ? '1' : '0',
    '--ui-has-bg': hasBg ? '1' : '0',
  }

  return colors
}

export const copyTheme = (theme: LX.Theme): LX.Theme => {
  return {
    ...theme,
    config: {
      ...theme.config,
      extInfo: { ...theme.config.extInfo },
      themeColors: { ...theme.config.themeColors },
    },
  }
}

export const findTheme = (themeInfo: LX.ThemeInfo, id: string): LX.Theme | undefined => {
  let theme = themeInfo.themes.find(theme => theme.id == id)
  if (theme) return theme
  theme = themeInfo.userThemes.find(theme => theme.id == id)
  return theme
}

export const applyTheme = (_id?: string, _lightId?: string, _darkId?: string, _dataPath?: string) => {
  applyYmTheme()
}
