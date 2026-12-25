export const pinyinCollator = new Intl.Collator('zh-Hans-CN-u-co-pinyin', {
  sensitivity: 'base',
  numeric: true,
})

// Standard GB2312 Pinyin boundary characters for A-Z (excluding I, U, V which have no Chinese initials)
const PINYIN_BOUNDARIES: ReadonlyArray<readonly [string, string]> = [
  ['A', '阿'],
  ['B', '八'],
  ['C', '嚓'],
  ['D', '哒'],
  ['E', '妸'],
  ['F', '发'],
  ['G', '旮'],
  ['H', '哈'],
  ['J', '讥'],
  ['K', '咔'],
  ['L', '垃'],
  ['M', '妈'],
  ['N', '拿'],
  ['O', '哦'],
  ['P', '啪'],
  ['Q', '期'],
  ['R', '然'],
  ['S', '撒'],
  ['T', '塌'],
  ['W', '挖'],
  ['X', '昔'],
  ['Y', '压'],
  ['Z', '匝'],
]

export function comparePinyin(a: string, b: string): number {
  return pinyinCollator.compare(a || '', b || '')
}

export function getSortInitial(text: string): string {
  const trimmed = (text || '').trim()
  if (!trimmed) return '#'
  const first = trimmed[0]
  if (/[A-Za-z]/.test(first)) return first.toUpperCase()
  if (/[0-9]/.test(first)) return '#'
  // CJK Unified Ideographs range check
  const code = first.charCodeAt(0)
  if (code >= 0x4e00 && code <= 0x9fff) {
    if (pinyinCollator.compare(first, PINYIN_BOUNDARIES[0][1]) < 0) return '#'
    for (let i = PINYIN_BOUNDARIES.length - 1; i >= 0; i--) {
      if (pinyinCollator.compare(first, PINYIN_BOUNDARIES[i][1]) >= 0) {
        return PINYIN_BOUNDARIES[i][0]
      }
    }
  }
  return '#'
}

export function parseIntervalSeconds(interval?: string | null): number {
  if (!interval) return 0
  const parts = interval.trim().split(':').map(n => Number(n))
  if (parts.some(n => Number.isNaN(n) || n < 0)) return 0
  if (parts.length === 2) return parts[0] * 60 + parts[1]
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2]
  return 0
}

export function formatTotalDuration(tracks: ReadonlyArray<{ interval?: string | null }>): string {
  let totalSec = 0
  for (let i = 0; i < tracks.length; i++) {
    totalSec += parseIntervalSeconds(tracks[i].interval)
  }
  if (totalSec <= 0) return ''
  const hours = Math.round(totalSec / 3600)
  if (totalSec >= 3600) return `${hours} 小时`
  const mins = Math.max(1, Math.round(totalSec / 60))
  return `${mins} 分钟`
}

export function formatAddedDate(ts?: number | null, nowTs: number = Date.now()): string {
  if (!ts || ts <= 0) return ''
  const d = new Date(ts)
  if (Number.isNaN(d.getTime())) return ''
  const now = new Date(nowTs)
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const startOfDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
  const dayDiff = Math.round((startOfToday - startOfDay) / 86400000)
  if (dayDiff === 0) return '今天'
  if (dayDiff === 1) return '昨天'
  if (d.getFullYear() === now.getFullYear()) {
    return `${d.getMonth() + 1} 月 ${d.getDate()} 日`
  }
  return `${d.getFullYear()} 年 ${d.getMonth() + 1} 月 ${d.getDate()} 日`
}

export function getMonthGroupMeta(ts?: number | null): { key: string, label: string, yearMarker: string, hoverLabel: string } {
  if (!ts || ts <= 0) {
    return { key: 'earlier', label: '较早加入', yearMarker: '更早', hoverLabel: '更早' }
  }
  const d = new Date(ts)
  if (Number.isNaN(d.getTime())) {
    return { key: 'earlier', label: '较早加入', yearMarker: '更早', hoverLabel: '更早' }
  }
  const y = d.getFullYear()
  const m = d.getMonth() + 1
  const mm = String(m).padStart(2, '0')
  return {
    key: `${y}-${mm}`,
    label: `${y} 年 ${m} 月`,
    yearMarker: String(y),
    hoverLabel: `${y}.${mm}`,
  }
}
