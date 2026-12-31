// @ts-expect-error Native Node TS tests require an explicit extension; renderer imports are bundled.
import { isPureMusicLine, removeLrcDisplayMetadata } from '../core/music/lyricMetadata.ts'

export interface LyricSpanSource {
  ttml?: string | null
  lxlrc?: string | null
  lrc?: string | null
}

type VocalSpan = [number, number]

const wordTimingRx = /<(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)(?:,-?\d+(?:\.\d+)?)?>/g
const excludedRoleRx = /(?:^|\s)(?:ttm:)?role\s*=\s*(["'])x-(?:translation|roman|trans|roma)\1/i

const isVocalText = (text: string): boolean => {
  const visible = text.replace(/\[[a-z_]+:[^\]]*\]/gi, '').trim()
  return Boolean(/[\p{L}\p{N}]/u.test(visible) && !isPureMusicLine(visible) &&
    removeLrcDisplayMetadata(`[00:00.00]${visible}`)?.trim())
}

const parseTtmlTime = (value: string): number => {
  const time = value.trim()
  if (!/^\d+(?::\d{1,2}){0,2}(?:\.\d+)?s?$/.test(time)) return NaN
  const parts = time.replace(/s$/, '').split(':').map(Number)
  if (parts.slice(1).some(part => part >= 60)) return NaN
  return parts.reduce((total, part) => total * 60 + part, 0)
}

const decodeXmlText = (text: string): string => {
  const entities: Record<string, string> = { nbsp: ' ', amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" }
  return text.replace(/&(#x[\da-f]+|#\d+|nbsp|amp|lt|gt|quot|apos);/gi, (entity: string, key: string) => {
    if (!key.startsWith('#')) return entities[key.toLowerCase()]
    const code = key[1].toLowerCase() === 'x' ? parseInt(key.slice(2), 16) : Number(key.slice(1))
    return Number.isInteger(code) && code >= 0 && code <= 0x10ffff ? String.fromCodePoint(code) : ''
  })
}

// A tiny text-only XML walk keeps nested translation/romanization out without a DOM.
const getTtmlText = (body: string): string => {
  const excluded: boolean[] = []
  const text: string[] = []
  for (const [token] of body.matchAll(/<!--[\s\S]*?-->|<[^>]*>|[^<]+/g)) {
    if (/^<\//.test(token)) {
      excluded.pop()
    } else if (token.startsWith('<')) {
      if (/^<[!?]/.test(token)) continue
      if (!/\/\s*>$/.test(token)) excluded.push(Boolean(excluded[excluded.length - 1]) || excludedRoleRx.test(token))
    } else if (!excluded[excluded.length - 1]) {
      text.push(token)
    }
  }
  return decodeXmlText(text.join(''))
}

const parseTtmlSpans = (ttml: string): VocalSpan[] => {
  const spans: VocalSpan[] = []
  const content = ttml.replace(/<!--[\s\S]*?-->/g, '')
  for (const [, attributes, body] of content.matchAll(/<p\b(?![^>]*\/\s*>)([^>]*)>([\s\S]*?)<\/p\s*>/gi)) {
    if (excludedRoleRx.test(attributes) || !isVocalText(getTtmlText(body))) continue
    const begin = /(?:^|\s)begin\s*=\s*(["'])(.*?)\1/i.exec(attributes)?.[2]
    const end = /(?:^|\s)end\s*=\s*(["'])(.*?)\1/i.exec(attributes)?.[2]
    if (begin == null || end == null) continue
    spans.push([parseTtmlTime(begin), parseTtmlTime(end)])
  }
  return spans
}

const parseLrcSpans = (source: string): VocalSpan[] => {
  let offsetSec = 0
  const cleaned = (removeLrcDisplayMetadata(source) ?? '').replace(/\[\s*offset\s*:\s*([^\]]*)\]/gi, (_tag: string, value: string) => {
    if (/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(value.trim())) {
      const offsetMs = Number(value)
      if (Number.isFinite(offsetMs)) offsetSec = Math.max(-60000, Math.min(60000, offsetMs)) / 1000
    }
    return ''
  })
  const lines: Array<{ start: number, words?: VocalSpan[], vocal: boolean }> = []
  for (const rawLine of cleaned.split(/\r\n|\n|\r/)) {
    const match = /^((?:\[\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?\])+)(.*)$/.exec(rawLine.trim())
    if (!match) continue
    const timings = [...match[2].matchAll(wordTimingRx)]
    const words: VocalSpan[] | undefined = timings.length ? [] : undefined
    for (const [index, word] of timings.entries()) {
      const textStart = (word.index ?? 0) + word[0].length
      const textEnd = timings[index + 1]?.index ?? match[2].length
      if (!isVocalText(match[2].slice(textStart, textEnd))) continue
      const start = Math.max(0, Number(word[1])) / 1000
      words!.push([start, start + Math.max(0, Number(word[2])) / 1000])
    }
    const vocal = isVocalText(match[2].replace(wordTimingRx, ''))
    for (const [, minutes, seconds, fraction = ''] of match[1].matchAll(/\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g)) {
      if (Number(seconds) >= 60) continue
      // Keep signed starts until both interval endpoints exist, so clipping at zero
      // trims early phrases/words instead of shifting them forward or stretching them.
      const lineStart = Number(minutes) * 60 + Number(seconds) + Number(`0.${fraction || '0'}`) - offsetSec
      lines.push({ start: lineStart, words, vocal })
    }
  }
  lines.sort((a, b) => a.start - b.start)
  const spans: VocalSpan[] = []
  let nextStart: number | undefined
  for (let index = lines.length - 1; index >= 0; index--) {
    const line = lines[index]
    const next = lines[index + 1]
    if (next && next.start > line.start) nextStart = next.start
    if (!line.vocal) continue
    if (line.words) {
      for (const [start, end] of line.words) spans.push([Math.max(0, line.start + start), Math.max(0, line.start + end)])
    } else {
      const end = nextStart != null ? Math.min(nextStart, line.start + 5.5) : line.start + 4
      spans.push([Math.max(0, line.start), Math.max(0, end)])
    }
  }
  return spans
}

/** Estimate absolute vocal intervals, preferring TTML, then word-timed LXLRC, then LRC. */
export const extractLyricVocalSpans = (
  source: LyricSpanSource | null | undefined,
  windowStartSec: number,
  windowEndSec: number,
  maxSpans = 32,
): Array<[number, number]> => {
  if (!source || !Number.isFinite(windowStartSec) || !Number.isFinite(windowEndSec) ||
    !Number.isFinite(maxSpans) || maxSpans < 1) return []
  const safeStart = Math.max(0, windowStartSec)
  const safeEnd = Math.max(0, windowEndSec)
  if (safeEnd <= safeStart) return []

  const ttml = typeof source.ttml === 'string' ? source.ttml.trim() : ''
  const lxlrc = typeof source.lxlrc === 'string' ? source.lxlrc.trim() : ''
  const lrc = typeof source.lrc === 'string' ? source.lrc.trim() : ''
  const spans = ttml ? parseTtmlSpans(ttml) : parseLrcSpans(lxlrc || lrc)
  const clipped: VocalSpan[] = []
  for (const [start, end] of spans) {
    if (!Number.isFinite(start) || !Number.isFinite(end)) continue
    const clippedStart = Math.max(safeStart, start)
    const clippedEnd = Math.min(safeEnd, end)
    if (clippedEnd <= clippedStart) continue
    clipped.push([clippedStart, clippedEnd])
  }
  clipped.sort((a, b) => a[0] - b[0])

  const merged: VocalSpan[] = []
  for (const span of clipped) {
    const last = merged[merged.length - 1]
    if (last && span[0] - last[1] <= 0.6 + 1e-9) last[1] = Math.max(last[1], span[1])
    else merged.push(span)
  }
  return merged.filter(([start, end]) => end - start + 1e-9 >= 0.2).slice(0, Math.floor(maxSpans)).map(([start, end]) => [
    Math.round(start * 1000) / 1000,
    Math.round(end * 1000) / 1000,
  ])
}
