import type { LyricLine, LyricWord } from '@applemusic-like-lyrics/core'
import { parseTTML } from '@applemusic-like-lyrics/lyric'
import { isPureMusicLine } from '@renderer/core/music/lyricMetadata'
import { hasBorrowedTtmlTranslation, stripBorrowedTranslationFromTtml } from '@renderer/core/music/lyricProvider'

export interface AmllLyricSource {
  lrc?: string
  tlrc?: string
  rlrc?: string
  lxlrc?: string
  ttml?: string
}

export interface AmllLyricOptions {
  useWordLyrics: boolean
  showTranslation: boolean
  showRomanization: boolean
  swapExtendedLyrics: boolean
  allowBorrowedTranslation?: boolean
}

export interface ParsedAmllLyric {
  lines: LyricLine[]
  untimedLines: string[]
  format: 'lrc' | 'ttml'
  hasTimeline: boolean
}

interface ParsedLine {
  time: number
  text: string
}

type TimestampText = Map<number, string[]>

interface WordTimingResult {
  words: LyricWord[]
  endTime: number
}

interface SanitizeRubyInput {
  word?: unknown
  startTime?: unknown
  endTime?: unknown
}

interface SanitizeWordInput {
  word?: unknown
  startTime?: unknown
  endTime?: unknown
  romanWord?: unknown
  ruby?: unknown
}

interface SanitizeLineInput {
  words?: unknown
  translatedLyric?: unknown
  romanLyric?: unknown
  startTime?: unknown
  endTime?: unknown
  isBG?: unknown
  isDuet?: unknown
}

/**
 * Coerce any value into a non-negative finite timestamp (milliseconds).
 * Guards the strict `assertValidLyricTimestamps` check in core 0.7.2.
 */
const toValidTime = (value: unknown, fallback = 0): number => {
  return typeof value === 'number' && Number.isFinite(value) ? Math.max(0, value) : fallback
}

/**
 * Produce plain, `structuredClone`-safe lyric lines whose timestamps always satisfy
 * `startTime <= endTime`, are finite and non-negative.
 */
const sanitizeLyricLines = (lines: LyricLine[]): LyricLine[] => {
  return (Array.isArray(lines) ? lines : []).map((rawLine) => {
    const line = rawLine as SanitizeLineInput
    const rawWords = Array.isArray(line.words) ? line.words as SanitizeWordInput[] : []
    const firstWordStart = rawWords.length ? toValidTime(rawWords[0].startTime, 0) : 0
    const lineStart = toValidTime(line.startTime, firstWordStart)

    const words: LyricWord[] = rawWords.map((rawWord) => {
      const startTime = toValidTime(rawWord.startTime, lineStart)
      const endTime = Math.max(startTime, toValidTime(rawWord.endTime, startTime))
      const word: LyricWord = {
        word: String(rawWord.word ?? ''),
        startTime,
        endTime,
      }

      if (typeof rawWord.romanWord === 'string' && rawWord.romanWord) {
        word.romanWord = rawWord.romanWord
      }

      if (Array.isArray(rawWord.ruby)) {
        const ruby = (rawWord.ruby as SanitizeRubyInput[]).map((rawRuby) => {
          const rubyStart = toValidTime(rawRuby.startTime, startTime)
          return {
            word: String(rawRuby.word ?? ''),
            startTime: rubyStart,
            endTime: Math.max(rubyStart, toValidTime(rawRuby.endTime, rubyStart)),
          }
        })
        if (ruby.length) word.ruby = ruby
      }

      return word
    })

    const lastWordEnd = words.length ? words[words.length - 1].endTime : lineStart
    const endTime = Math.max(lineStart, toValidTime(line.endTime, lastWordEnd))

    return {
      words,
      translatedLyric: String(line.translatedLyric ?? ''),
      romanLyric: String(line.romanLyric ?? ''),
      startTime: lineStart,
      endTime,
      isBG: Boolean(line.isBG),
      isDuet: Boolean(line.isDuet),
    }
  })
}

const timestampValue = String.raw`\d{1,3}(?::\d{1,3}){1,2}(?:[.,]\d{1,3})?`
const timestampRx = new RegExp(`\\[(${timestampValue})\\]`, 'g')
const timestampPrefixRx = new RegExp(`^(?:\\[${timestampValue}\\])+`)
const wordRx = /<(-?\d+),(-?\d+)(?:,-?\d+)?>/g
const extendedLyricTimeTolerance = 1500

const parseTimestamp = (value: string) => {
  const parts = value.split(':')
  const secondsPart = parts.pop() ?? '0'
  const [secondsValue, fractionValue = ''] = secondsPart.split(/[.,]/)
  const seconds = Number(secondsValue)
  const minutes = Number(parts.pop() ?? 0)
  const hours = Number(parts.pop() ?? 0)
  const fraction = Number((fractionValue + '000').slice(0, 3))

  if (![hours, minutes, seconds, fraction].every(Number.isFinite)) return null
  return hours * 60 * 60 * 1000 + minutes * 60 * 1000 + seconds * 1000 + fraction
}

const parseTaggedLines = (source?: string | null): ParsedLine[] => {
  const result: ParsedLine[] = []

  for (const rawLine of (source ?? '').split(/\r\n|\n|\r/)) {
    const line = rawLine.trim()
    if (!line) continue

    const matches = [...line.matchAll(timestampRx)]
    if (!matches.length) continue

    const text = line.replace(timestampPrefixRx, '').trim()
    if (!text || text == '//' || isPureMusicLine(text)) continue

    for (const match of matches) {
      const time = parseTimestamp(match[1])
      if (time == null) continue
      result.push({ time, text })
    }
  }

  return result.sort((a, b) => a.time - b.time)
}

const textByTimestamp = (source?: string | null): TimestampText => {
  const map: TimestampText = new Map()
  for (const line of parseTaggedLines(source)) {
    const current = map.get(line.time)
    if (current) current.push(line.text)
    else map.set(line.time, [line.text])
  }
  return map
}

const getExtendedLyricText = (
  time: number,
  textByTime: TimestampText,
  usedTimes: Set<number>,
  resolvedTimes: Map<number, string>,
  exactMainTimes: Set<number>,
) => {
  if (resolvedTimes.has(time)) return resolvedTimes.get(time) ?? ''

  const exactText = textByTime.get(time)
  if (exactText?.length && !usedTimes.has(time)) {
    const text = exactText.join('\n')
    usedTimes.add(time)
    resolvedTimes.set(time, text)
    return text
  }

  let matchedTime: number | null = null
  let matchedDistance = Number.POSITIVE_INFINITY
  for (const candidateTime of textByTime.keys()) {
    if (usedTimes.has(candidateTime) || exactMainTimes.has(candidateTime)) continue
    const distance = Math.abs(candidateTime - time)
    if (
      distance <= extendedLyricTimeTolerance &&
      distance < matchedDistance
    ) {
      matchedTime = candidateTime
      matchedDistance = distance
    }
  }

  if (matchedTime == null) return ''
  const text = textByTime.get(matchedTime)?.join('\n') ?? ''
  usedTimes.add(matchedTime)
  resolvedTimes.set(time, text)
  return text
}

const parseWordTiming = (line: ParsedLine): WordTimingResult | null => {
  const matches = [...line.text.matchAll(wordRx)]
  if (!matches.length || matches[0].index !== 0) return null

  const words: LyricWord[] = []
  for (let index = 0; index < matches.length; index++) {
    const match = matches[index]
    const nextMatch = matches[index + 1]
    const wordStart = Math.max(0, line.time + Number(match[1]))
    const duration = Math.max(0, Number(match[2]))
    const textStart = (match.index ?? 0) + match[0].length
    const textEnd = nextMatch?.index ?? line.text.length
    const word = line.text.slice(textStart, textEnd)
    if (!word) continue

    const wordEnd = wordStart + duration
    words.push({
      word,
      startTime: wordStart,
      endTime: wordEnd > wordStart ? wordEnd : wordStart + 1,
    })
  }

  if (!words.length) return null
  return {
    words,
    endTime: words[words.length - 1].endTime,
  }
}

const createLineWords = (text: string, startTime: number, endTime: number): LyricWord[] => [{
  word: text,
  startTime,
  endTime,
}]

const ITUNES_NAMESPACE = 'http://music.apple.com/lyric-ttml-internal'

// Apple can return line-timed TTML without itunes:key on its <p> elements.
// AMLL's native parser uses that key to associate a line with sidecar data and
// drops keyless lines, so provide parse-only keys without altering stored TTML.
const addMissingTtmlLineKeys = (ttml: string) => {
  const document = new DOMParser().parseFromString(ttml, 'application/xml')
  if (document.querySelector('parsererror')) return ttml

  const lines = Array.from(document.getElementsByTagName('p'))
  if (!lines.length) return ttml

  const usedKeys = new Set<string>()
  for (const line of lines) {
    const key = line.getAttributeNS(ITUNES_NAMESPACE, 'key') ?? line.getAttribute('itunes:key')
    if (key) usedKeys.add(key)
  }

  let generatedKeyIndex = 0
  for (const line of lines) {
    const key = line.getAttributeNS(ITUNES_NAMESPACE, 'key') ?? line.getAttribute('itunes:key')
    if (key) continue

    let generatedKey = ''
    do {
      generatedKey = `lx-amll-line-${generatedKeyIndex++}`
    } while (usedKeys.has(generatedKey))

    usedKeys.add(generatedKey)
    line.setAttributeNS(ITUNES_NAMESPACE, 'itunes:key', generatedKey)
  }

  return new XMLSerializer().serializeToString(document)
}

export const parseAmllLyric = (
  source: AmllLyricSource,
  options: AmllLyricOptions,
): ParsedAmllLyric => {
  if (source.ttml?.trim()) {
    const allowBorrowed = options.allowBorrowedTranslation !== false
    const hasBorrowed = hasBorrowedTtmlTranslation(source.ttml)
    const effectiveTtml = !allowBorrowed && hasBorrowed
      ? stripBorrowedTranslationFromTtml(source.ttml)
      : source.ttml
    const parsed = parseTTML(addMissingTtmlLineKeys(effectiveTtml))
    const allowFallbackTlrc = options.showTranslation && (allowBorrowed || !hasBorrowed)
    const translations = allowFallbackTlrc && source.tlrc ? textByTimestamp(source.tlrc) : null
    const romanizations = options.showRomanization && source.rlrc ? textByTimestamp(source.rlrc) : null
    const usedTranslationTimes = new Set<number>()
    const usedRomanizationTimes = new Set<number>()
    const resolvedTranslationTimes = new Map<number, string>()
    const resolvedRomanizationTimes = new Map<number, string>()
    const exactMainTimes = new Set(parsed.lines.map(line => line.startTime))

    const lines = parsed.lines.map(line => {
      let translation = options.showTranslation ? line.translatedLyric : ''
      if (options.showTranslation && !translation && translations?.size) {
        translation = getExtendedLyricText(
          line.startTime,
          translations,
          usedTranslationTimes,
          resolvedTranslationTimes,
          exactMainTimes,
        )
      }
      let romanization = options.showRomanization ? line.romanLyric : ''
      if (options.showRomanization && !romanization && romanizations?.size) {
        romanization = getExtendedLyricText(
          line.startTime,
          romanizations,
          usedRomanizationTimes,
          resolvedRomanizationTimes,
          exactMainTimes,
        )
      }

      return {
        ...line,
        words: options.showRomanization ? line.words : line.words.map(word => ({ ...word, romanWord: '' })),
        translatedLyric: options.swapExtendedLyrics ? romanization : translation,
        romanLyric: options.swapExtendedLyrics ? translation : romanization,
      }
    })

    const hasTimeline = lines.length > 1 && (lines[lines.length - 1].startTime - lines[0].startTime > 1000)

    if (!hasTimeline) {
      const untimedLines = lines.map(line => line.words.map(w => w.word).join('').trim()).filter(Boolean)
      return {
        lines: [],
        untimedLines,
        format: 'ttml',
        hasTimeline: false,
      }
    }

    return {
      lines: sanitizeLyricLines(lines),
      untimedLines: [],
      format: 'ttml',
      hasTimeline: true,
    }
  }

  let useWordLyrics = options.useWordLyrics && !!source.lxlrc
  let mainLines = parseTaggedLines(useWordLyrics ? source.lxlrc : source.lrc)

  if (!mainLines.length && useWordLyrics && source.lrc) {
    useWordLyrics = false
    mainLines = parseTaggedLines(source.lrc)
  }

  if (!mainLines.length) {
    return { lines: [], untimedLines: [], format: 'lrc', hasTimeline: false }
  }

  const hasTimeline = mainLines.length > 1 && (mainLines[mainLines.length - 1].time - mainLines[0].time > 1000)

  if (!hasTimeline) {
    return {
      lines: [],
      untimedLines: [],
      format: 'lrc',
      hasTimeline: false,
    }
  }

  const translations = textByTimestamp(source.tlrc)
  const romanizations = textByTimestamp(source.rlrc)
  const usedTranslationTimes = new Set<number>()
  const usedRomanizationTimes = new Set<number>()
  const resolvedTranslationTimes = new Map<number, string>()
  const resolvedRomanizationTimes = new Map<number, string>()
  const exactMainTimes = new Set(mainLines.map(line => line.time))
  const result: LyricLine[] = []

  for (let index = 0; index < mainLines.length; index++) {
    const line = mainLines[index]
    const nextLine = mainLines[index + 1]
    const wordTiming = useWordLyrics ? parseWordTiming(line) : null
    const nextTime = nextLine?.time ?? line.time + 2000
    const endTime = Math.max(line.time + 1, nextTime, wordTiming?.endTime ?? 0)
    const words = wordTiming?.words ?? createLineWords(line.text.replace(wordRx, ''), line.time, endTime)
    const translation = options.showTranslation
      ? getExtendedLyricText(
        line.time,
        translations,
        usedTranslationTimes,
        resolvedTranslationTimes,
        exactMainTimes,
      )
      : ''
    const romanization = options.showRomanization
      ? getExtendedLyricText(
        line.time,
        romanizations,
        usedRomanizationTimes,
        resolvedRomanizationTimes,
        exactMainTimes,
      )
      : ''

    result.push({
      words,
      translatedLyric: options.swapExtendedLyrics ? romanization : translation,
      romanLyric: options.swapExtendedLyrics ? translation : romanization,
      startTime: line.time,
      endTime,
      isBG: false,
      isDuet: false,
    })
  }

  return {
    lines: sanitizeLyricLines(result),
    untimedLines: [],
    format: 'lrc',
    hasTimeline: true,
  }
}
