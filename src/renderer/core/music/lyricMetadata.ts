const timestampValue = String.raw`\d{1,3}(?::\d{1,3}){1,2}(?:[.,]\d{1,3})?`
const timestampPrefixRx = new RegExp(`^(?:\\[${timestampValue}\\])+`)
const wordTimingRx = /<-?\d+(?:\.\d+)?,-?\d+(?:\.\d+)?(?:,-?\d+(?:\.\d+)?)?>/g
const metadataTagRx = /^\[([^:]+):([^\]]*)\]/u

const chineseCreditLabel = String.raw`(?:作词|作詞|填词|填詞|词|詞|作曲|作曲者|曲|编曲|編曲|演唱|演繹|演绎|歌手|制作人|製作人|监制|監製|混音|母带|母帶|录音|錄音|和声|和聲|配唱|吉他|贝斯|貝斯|鼓|钢琴|鋼琴|键盘|鍵盤|合成器|音乐总监|音樂總監|出品人|出品|发行|發行|版权|版權|封面|视觉|視覺|设计|設計|企划|企劃)`
const englishCreditLabel = String.raw`(?:lyrics?|lyricist|words?|writer|written|composer|composed|music|arrang(?:er|ed)|artist|vocal(?:s)?|performed|performer|producer|produced|mix(?:ed|ing)?|master(?:ed|ing)?|record(?:ed|ing)?|harmony|backing\s+vocals?|guitar|bass|drums?|piano|keyboard|programming|design|visuals?|copyright|label)`
const creditLabel = `(?:${chineseCreditLabel}|${englishCreditLabel})`
const creditPrefixRx = new RegExp(
  `^${creditLabel}\\s*(?:(?:[:：|｜])\\s*\\S|(?:by\\b)\\s*\\S|(?:[-–—])\\s*\\S)|^${chineseCreditLabel}\\s+\\S|^(?:music\\s*(?:&|and|/)\\s*lyrics?|lyrics?\\s*(?:&|and|/)\\s*music)\\s+by\\b`,
  'iu',
)

// Production credits often use compound Chinese roles. Match the full role
// before the separator so multi-part labels do not become lyric lines.
const extendedCreditPrefixRx = /^(?:(?:配唱制作人|配唱製作人|音乐制作人|音樂製作人|制作总监|製作總監|母带工程师|母帶工程師|混音工程师|混音工程師|录音工程师|錄音工程師|录音师|錄音師|音频编辑|音頻編輯|音频剪辑|音頻剪輯|音频工程师|音頻工程師|和音(?:编写|編寫)?(?:及演唱)?|和声(?:编写|編寫)?(?:及演唱)?|和聲(?:編寫)?(?:及演唱)?|人声\s*(?:[/／]\s*音频(?:剪辑|剪輯))?|封面(?:设计|設計)?|音乐统筹|音樂統籌|特别鸣谢|特別鳴謝|企划统筹|企劃統籌)\s*(?:(?:[:：|｜–—-])\s*|\s+)\S|(?:composition|production|engineer(?:ed|ing)?)(?:\s+(?:by|for|from))?\s*(?:(?:[:：|｜–—-])\s*|\s+)\S)/iu
const titleArtistHeaderRx = /^.+\s[-–—]\s.+$/u
const genericCreditPrefixRx = /^[\p{L}\p{N}][\p{L}\p{N}\s()&/.'\-\uFF08\uFF09]{0,31}\s*[:\uFF1A]\s*\S/u
const dialoguePrefixRx = /^(?:(?:\u6211|\u4F60|\u4ED6|\u5979|\u5B83)(?:\u4EEC)?(?:\u8BF4|\u95EE|\u9053|\u60F3|\u770B|\u542C|\u5531)?|i|you|he|she|we|they)\s*[:\uFF1A]/iu

interface MetadataTag {
  key: string
  value: string
  raw: string
}

const parseStandaloneMetadataTags = (line: string): MetadataTag[] | null => {
  let rest = line.trim()
  const tags: MetadataTag[] = []

  while (rest) {
    const match = metadataTagRx.exec(rest)
    if (!match || !/\p{L}/u.test(match[1])) return null
    tags.push({
      key: match[1].trim(),
      value: match[2],
      raw: match[0],
    })
    rest = rest.slice(match[0].length).trim()
  }

  return tags.length ? tags : null
}

const keepFunctionalMetadataTags = (line: string) => {
  const tags = parseStandaloneMetadataTags(line)
  if (!tags) return line

  // The legacy player reads offset from the original LRC tag, so this is the
  // one header that must remain part of the display payload.
  return tags
    .filter(tag => tag.key.toLowerCase() == 'offset')
    .map(tag => tag.raw)
    .join('')
}

const isCreditPreambleLine = (text: string) => {
  const visibleText = text.replace(wordTimingRx, '').trim()
  return creditPrefixRx.test(visibleText) || extendedCreditPrefixRx.test(visibleText)
}

const isGenericCreditPreambleLine = (text: string) => {
  const visibleText = text.replace(wordTimingRx, '').trim()
  return genericCreditPrefixRx.test(visibleText) && !dialoguePrefixRx.test(visibleText)
}

const getInitialCreditLineIndexes = (lines: string[]) => {
  const titleIndexes: number[] = []
  const creditLines: Array<{ index: number, isStrong: boolean }> = []

  for (const [index, line] of lines.entries()) {
    const trimmedLine = line.trim()
    if (!trimmedLine || parseStandaloneMetadataTags(trimmedLine)) continue

    const timestampMatch = timestampPrefixRx.exec(trimmedLine)
    if (!timestampMatch) break
    const lyricText = trimmedLine.slice(timestampMatch[0].length).trim()
    const visibleText = lyricText.replace(wordTimingRx, '').trim()
    if (!visibleText || visibleText == '//') continue

    const isStrongCredit = isCreditPreambleLine(lyricText)
    if (isStrongCredit || isGenericCreditPreambleLine(lyricText)) {
      creditLines.push({ index, isStrong: isStrongCredit })
      continue
    }

    if (!creditLines.length && titleArtistHeaderRx.test(visibleText)) {
      titleIndexes.push(index)
      continue
    }

    // The first non-credit line is lyric content. Do not inspect later lines:
    // ordinary lyric text can legitimately contain a colon.
    break
  }

  // Known roles are enough evidence. For unlisted roles such as art direction
  // or promotion support, require a contiguous initial block instead of a
  // fixed vocabulary. This keeps normal first-line dialogue intact.
  const hasStrongCredit = creditLines.some(line => line.isStrong)
  if (!hasStrongCredit && creditLines.length < 2) return new Set<number>()

  return new Set([
    ...titleIndexes,
    ...creditLines.map(line => line.index),
  ])
}

export const isPureMusicLine = (line?: string | null): boolean => {
  if (!line) return false
  const compacted = line.replace(/[\s,，.。!！、:：\-—_~～()（）[\]【】]/g, '')
  if (!compacted) return false
  return /此歌曲[为是]?(没有填词的)?纯音乐|纯音乐.*请.*欣赏|纯音乐|没有填词|暂无歌词|^instrumental$/i.test(compacted)
}

export const isBoilerplatePureMusic = (source?: string | null): boolean => {
  if (!source) return false
  const lines = source.split(/\r\n|\n|\r/)
  let hasContent = false
  for (const rawLine of lines) {
    const cleaned = rawLine
      .replace(/\[\d{1,3}(?::\d{1,3}){1,2}(?:[.,]\d{1,3})?\]/g, '')
      .replace(/<(-?\d+),(-?\d+)(?:,-?\d+)?>/g, '')
      .replace(/\[[a-zA-Z_]+:[^\]]*\]/g, '')
      .trim()
    if (!cleaned || cleaned === '//') continue
    hasContent = true
    if (!isPureMusicLine(cleaned)) return false
  }
  return hasContent
}

/**
 * Removes non-lyric LRC headers and initial production credits from a display
 * copy. The cached source remains untouched, while [offset:] keeps its
 * original behavior in the legacy player.
 */
export const removeLrcDisplayMetadata = (source?: string | null): string | null | undefined => {
  if (!source) return source

  if (isBoilerplatePureMusic(source)) return ''

  const rawLines = source.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/)
  const lines = rawLines.map(keepFunctionalMetadataTags)
  const initialCreditLineIndexes = getInitialCreditLineIndexes(lines)
  let changed = false
  const result = lines.map((line, index) => {
    const rawLine = rawLines[index]
    if (line != rawLine) changed = true
    if (!line) return ''

    if (initialCreditLineIndexes.has(index)) {
      changed = true
      return ''
    }

    const lyricText = line.replace(timestampPrefixRx, '').replace(wordTimingRx, '').trim()
    if (isPureMusicLine(lyricText)) {
      changed = true
      return ''
    }

    return line
  })

  const remaining = result.filter(l => l.replace(timestampPrefixRx, '').trim()).length
  if (!remaining) return ''

  return changed ? result.join('\n') : source
}
