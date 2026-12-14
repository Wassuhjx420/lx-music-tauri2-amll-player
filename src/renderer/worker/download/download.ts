import { createDownloadInfo } from './utils'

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

export const updateUrl = (_id: string, _url: string) => {}

export const startTask = async(
  downloadInfo: LX.Download.ListItem,
  _savePath: string,
  _skipExistFile: boolean,
  callback: (action: LX.Download.DownloadTaskActions) => void,
  _proxy?: { host: string, port: number },
) => {
  callback({
    action: 'error',
    data: {
      message: 'Rust native downloader will be enabled in Phase 3',
    },
  })
  void downloadInfo
}

export const pauseTask = async(_id: string) => {}

export const removeTask = async(_id: string) => {}
