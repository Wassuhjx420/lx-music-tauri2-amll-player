import { checkPath, joinPath, extname, basename, readFile, getFileStats } from '@common/utils/nodejs'
import { decodeKrc } from '@common/utils/lyricUtils/kg'

export const checkDownloadFileAvailable = async(musicInfo: LX.Download.ListItem, savePath: string): Promise<boolean> => {
  return musicInfo.isComplate && !/\.ape$/.test(musicInfo.metadata.fileName) &&
    (await checkPath(musicInfo.metadata.filePath) || await checkPath(joinPath(savePath, musicInfo.metadata.fileName)))
}

export const checkLocalFileAvailable = async(musicInfo: LX.Music.MusicInfoLocal): Promise<boolean> => {
  return checkPath(musicInfo.meta.filePath)
}

export const checkMusicFileAvailable = async(musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, savePath: string): Promise<boolean> => {
  if ('progress' in musicInfo) {
    return checkDownloadFileAvailable(musicInfo, savePath)
  } else if (musicInfo.source == 'local') {
    return checkLocalFileAvailable(musicInfo)
  } else return true
}

export const getDownloadFilePath = async(musicInfo: LX.Download.ListItem, savePath: string): Promise<string> => {
  if (musicInfo.isComplate && !/\.ape$/.test(musicInfo.metadata.fileName)) {
    if (await checkPath(musicInfo.metadata.filePath)) return musicInfo.metadata.filePath
    const path = joinPath(savePath, musicInfo.metadata.fileName)
    if (await checkPath(path)) return path
  }
  return ''
}

export const getLocalFilePath = async(musicInfo: LX.Music.MusicInfoLocal): Promise<string> => {
  return (await checkPath(musicInfo.meta.filePath)) ? musicInfo.meta.filePath : ''
}

export const getMusicFilePath = async(musicInfo: LX.Music.MusicInfo | LX.Download.ListItem, savePath: string): Promise<string> => {
  if ('progress' in musicInfo) {
    return getDownloadFilePath(musicInfo, savePath)
  } else if (musicInfo.source == 'local') {
    return getLocalFilePath(musicInfo)
  }
  return ''
}

export const createLocalMusicInfo = async(path: string): Promise<LX.Music.MusicInfoLocal | null> => {
  if (!await checkPath(path)) return null
  const ext = extname(path)
  const name = basename(path, ext).trim()

  return {
    id: path,
    name,
    singer: '',
    source: 'local',
    interval: '',
    meta: {
      albumName: '',
      filePath: path,
      songId: path,
      picUrl: '',
      ext: ext.replace(/^\./, ''),
    },
  }
}

export const getLocalMusicFilePic = async(path: string): Promise<string | { format: string, data: Buffer } | null> => {
  const filePath = new RegExp('\\' + extname(path) + '$')
  let picPath = path.replace(filePath, '.jpg')
  let stats = await getFileStats(picPath)
  if (stats) return picPath
  picPath = path.replace(filePath, '.png')
  stats = await getFileStats(picPath)
  if (stats) return picPath
  return null
}

const decodeLyricTextFile = async(filePath: string): Promise<string | null> => {
  const stats = await getFileStats(filePath)
  if (!stats || stats.size >= 1024 * 1024 * 10) return null

  const lyricBuf = await readFile(filePath)
  const { detect } = await import('jschardet')
  const { confidence, encoding } = detect(lyricBuf)
  if (encoding && confidence > 0.8) {
    const iconv = (await import('iconv-lite')).default
    if (iconv.encodingExists(encoding)) return iconv.decode(lyricBuf, encoding)
  }
  return lyricBuf.toString('utf-8')
}

export const readLyricTextFile = async(filePath: string): Promise<string | null> => {
  return decodeLyricTextFile(filePath)
}

const isTtmlText = (text: string) => /<tt(?:\s|>)/i.test(text)

export const getLocalMusicFileLyric = async(path: string): Promise<LX.Music.LyricInfo | null> => {
  const filePath = new RegExp('\\' + extname(path) + '$')

  for (const extension of ['.ttml', '.xml']) {
    const ttml = await decodeLyricTextFile(path.replace(filePath, extension))
    if (ttml?.trim() && isTtmlText(ttml)) return { lyric: '', ttml }
  }

  const lrcPath = path.replace(filePath, '.lrc')
  const stats = await getFileStats(lrcPath)
  if (stats && stats.size < 1024 * 1024 * 10) {
    const lrc = await decodeLyricTextFile(lrcPath)
    if (lrc) return { lyric: lrc }
  }

  const krcPath = path.replace(filePath, '.krc')
  const krcStats = await getFileStats(krcPath)
  if (krcStats && krcStats.size < 1024 * 1024 * 10) {
    const lrcBuf = await readFile(krcPath)
    try {
      return await decodeKrc(lrcBuf)
    } catch (e) {
      console.log(e)
    }
  }

  return null
}
