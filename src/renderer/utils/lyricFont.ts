import { computed, ref } from '@common/utils/vueTools'
import {
  getSystemFontFamilies,
  getSystemFonts,
  type SystemFontFaceInfo,
  type SystemFontFamilyInfo,
} from './ipc'

const CJK_CHAR_RX = /[\u2E80-\u2EFF\u3000-\u303F\u3040-\u309F\u30A0-\u30FF\u3100-\u312F\u31C0-\u31EF\u3200-\u32FF\u3400-\u4DBF\u4E00-\u9FFF\uAC00-\uD7AF\uF900-\uFAFF\uFE10-\uFE1F\uFE30-\uFE4F\uFF00-\uFFEF]/
const CJK_RUN_SPLIT_RX = /([\u2E80-\u2EFF\u3000-\u303F\u3040-\u309F\u30A0-\u30FF\u3100-\u312F\u31C0-\u31EF\u3200-\u32FF\u3400-\u4DBF\u4E00-\u9FFF\uAC00-\uD7AF\uF900-\uFAFF\uFE10-\uFE1F\uFE30-\uFE4F\uFF00-\uFFEF\u{20000}-\u{2FA1F}]+)/u

const LATIN_UNICODE_RANGE =
  'U+0000-024F, U+0250-02AF, U+0370-03FF, U+0400-04FF, U+1E00-1EFF, U+2000-206F, U+20A0-20CF, U+2100-214F'
const CJK_UNICODE_RANGE =
  'U+2E80-2EFF, U+3000-303F, U+3040-309F, U+30A0-30FF, U+3100-312F, U+31C0-31EF, U+3200-32FF, U+3400-4DBF, U+4E00-9FFF, U+AC00-D7AF, U+F900-FAFF, U+FE10-FE1F, U+FE30-FE4F, U+FF00-FFEF, U+20000-2FA1F'

const DEFAULT_LATIN_CANDIDATES = [
  'SF Pro Text',
  'SF Pro Display',
  'Segoe UI Variable Text',
  'Segoe UI Variable Display',
  'Segoe UI',
  'Arial',
]

const DEFAULT_CJK_CANDIDATES = [
  'PingFang SC',
  'Microsoft YaHei UI',
  'Microsoft YaHei',
  'SimHei',
]

const SYSTEM_UI_LATIN_STACK = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", "Segoe UI", sans-serif'
const SYSTEM_UI_CJK_STACK = '"PingFang SC", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif'

const FONT_STYLE_SUFFIXES = [
  'ultra light',
  'extra light',
  'semi light',
  'demi light',
  'semi bold',
  'demi bold',
  'extra bold',
  'ultra bold',
  'ultralight',
  'extralight',
  'semilight',
  'demilight',
  'xlight',
  'semibold',
  'demibold',
  'extrabold',
  'ultrabold',
  'hairline',
  'regular',
  'normal',
  'medium',
  'heavy',
  'black',
  'light',
  'thin',
  'bold',
  'italic',
  'oblique',
  'slanted',
  'book',
  'roman',
  'plain',
  '常规体',
  '标准体',
  '极细体',
  '纤细体',
  '特细体',
  '细体',
  '中黑体',
  '中粗体',
  '特粗体',
  '粗体',
  '斜体',
]

export const systemFontFamilies = ref<SystemFontFamilyInfo[]>([])

let loadPromise: Promise<SystemFontFamilyInfo[]> | null = null
let fontStyleRevision = 0
let lastAppliedCssSignature = ''
let lastAppliedCompositeFontFamily = ''
let lastAppliedCompositeFontWeight = 400

export const normalizeFontWeight = (value: unknown, fallback = 400): number => {
  const num = Number(value)
  if (!Number.isFinite(num)) return fallback
  return Math.min(900, Math.max(100, Math.round(num)))
}

export const stripFontStyleSuffix = (raw: string): string => {
  let current = raw.trim().replace(/^["']+|["']+$/g, '').replace(/^\.+/, '').trim()
  while (current) {
    const lower = current.toLowerCase()
    let matchedLen = 0
    for (const suffix of FONT_STYLE_SUFFIXES) {
      if (lower === suffix) {
        matchedLen = current.length
        break
      }
      if (lower.endsWith(suffix) && current.length > suffix.length) {
        const before = current[current.length - suffix.length - 1]
        if (before === ' ' || before === '-' || before === '_') {
          matchedLen = suffix.length
          break
        }
      }
    }
    if (!matchedLen || matchedLen >= current.length) break
    current = current
      .slice(0, current.length - matchedLen)
      .replace(/[\s\-_]+$/, '')
      .trim()
  }
  return current
}

const buildFallbackFamiliesFromStrings = (rawList: string[]): SystemFontFamilyInfo[] => {
  const seen = new Map<string, SystemFontFamilyInfo>()
  for (const raw of rawList) {
    const cleaned = stripFontStyleSuffix(raw)
    if (!cleaned || cleaned.startsWith('@')) continue
    const key = cleaned.toLowerCase()
    if (seen.has(key)) continue
    const isCjk = CJK_CHAR_RX.test(cleaned)
    seen.set(key, {
      family: cleaned,
      labelZh: isCjk ? cleaned : '',
      labelTw: '',
      supportsLatin: true,
      supportsCjk: isCjk,
      faces: [{ weight: 400, names: [cleaned] }],
    })
  }
  return Array.from(seen.values()).sort((a, b) => a.family.localeCompare(b.family))
}

export const loadSystemFontFamilies = async(): Promise<SystemFontFamilyInfo[]> => {
  if (systemFontFamilies.value.length) return systemFontFamilies.value
  if (!loadPromise) {
    loadPromise = (async() => {
      const richList = await getSystemFontFamilies()
      if (richList.length) {
        systemFontFamilies.value = richList
        return richList
      }
      const rawFonts = await getSystemFonts()
      const fallback = buildFallbackFamiliesFromStrings(rawFonts)
      systemFontFamilies.value = fallback
      return fallback
    })().finally(() => {
      loadPromise = null
    })
  }
  return loadPromise
}

export const getFontDisplayLabel = (
  info: SystemFontFamilyInfo,
  langId?: string | null,
): string => {
  if (langId === 'en-us') return info.family
  if (langId === 'zh-tw') return info.labelTw || info.labelZh || info.family
  return info.labelZh || info.family
}

const findFamilyInfo = (
  rawName: string | undefined,
  families: SystemFontFamilyInfo[],
): SystemFontFamilyInfo | null => {
  const raw = (rawName ?? '').trim().replace(/^["']+|["']+$/g, '').trim()
  if (!raw) return null
  const stripped = stripFontStyleSuffix(raw)
  const candidates = stripped && stripped.toLowerCase() !== raw.toLowerCase()
    ? [raw, stripped]
    : [raw]
  for (const candidate of candidates) {
    const lower = candidate.toLowerCase()
    const match = families.find(item => (
      item.family.toLowerCase() === lower ||
      (item.labelZh && item.labelZh.toLowerCase() === lower) ||
      (item.labelTw && item.labelTw.toLowerCase() === lower)
    ))
    if (match) return match
  }
  return null
}

export const resolveFontFamilyName = (
  rawName: string | undefined,
  families: SystemFontFamilyInfo[],
): string => {
  const raw = (rawName ?? '').trim().replace(/^["']+|["']+$/g, '').trim()
  if (!raw) return ''
  const found = findFamilyInfo(raw, families)
  return found ? found.family : stripFontStyleSuffix(raw)
}

export const resolveEffectiveLyricSettings = (
  setting: Partial<LX.AppSetting>,
  families: SystemFontFamilyInfo[],
) => {
  let fontLatin = resolveFontFamilyName(setting['common.fontLatin'], families)
  let fontCjk = resolveFontFamilyName(setting['common.fontCjk'], families)

  // Compatibility fallback when legacy setting has only common.font populated
  if (!fontLatin && !fontCjk && setting['common.font']) {
    for (const part of String(setting['common.font']).split(',')) {
      const matched = findFamilyInfo(part, families)
      if (matched) {
        if (matched.supportsCjk && !fontCjk) fontCjk = matched.family
        else if (matched.supportsLatin && !matched.supportsCjk && !fontLatin) fontLatin = matched.family
      } else {
        const cleaned = stripFontStyleSuffix(part)
        if (!cleaned) continue
        if (CJK_CHAR_RX.test(cleaned) && !fontCjk) fontCjk = cleaned
        else if (!fontLatin) fontLatin = cleaned
      }
    }
  }

  const fallbackWeight = normalizeFontWeight(setting['common.fontWeight'], 400)
  const weightLatin = normalizeFontWeight(setting['common.fontWeightLatin'], fallbackWeight)
  const weightCjk = normalizeFontWeight(setting['common.fontWeightCjk'], fallbackWeight)

  return {
    fontLatin,
    fontCjk,
    weightLatin,
    weightCjk,
  }
}

const findFirstAvailableCandidate = (
  candidates: string[],
  families: SystemFontFamilyInfo[],
): SystemFontFamilyInfo | null => {
  for (const candidate of candidates) {
    const found = findFamilyInfo(candidate, families)
    if (found) return found
  }
  return null
}

const quoteFontName = (name: string): string => {
  const escaped = name.replace(/["\\]/g, '\\$&')
  return `"${escaped}"`
}

const escapeCssSingleQuote = (name: string): string => name.replace(/['\\]/g, '\\$&')

const buildCssFallbackStack = (
  latinFamily: string,
  cjkFamily: string,
): string => {
  const parts: string[] = []
  if (latinFamily) parts.push(quoteFontName(latinFamily))
  else parts.push(SYSTEM_UI_LATIN_STACK)

  if (cjkFamily) parts.push(quoteFontName(cjkFamily))
  else parts.push(SYSTEM_UI_CJK_STACK)

  parts.push('sans-serif')
  return parts.join(', ')
}

const pickMatchingFace = (
  faces: SystemFontFaceInfo[],
  targetWeight: number,
): SystemFontFaceInfo | null => {
  if (!faces.length) return null
  const exact = faces.find(f => f.weight === targetWeight)
  if (exact) return exact

  let best = faces[0]
  let bestDiff = Math.abs(best.weight - targetWeight)
  for (let i = 1; i < faces.length; i++) {
    const candidate = faces[i]
    const diff = Math.abs(candidate.weight - targetWeight)
    if (
      diff < bestDiff ||
      (diff === bestDiff && (targetWeight >= 500 ? candidate.weight > best.weight : candidate.weight < best.weight))
    ) {
      best = candidate
      bestDiff = diff
    }
  }
  return best
}

const buildLocalSrcClause = (faceNames: string[]): string => {
  const unique = Array.from(new Set(faceNames.map(n => n.trim()).filter(Boolean)))
  if (!unique.length) return ''
  return unique.map(name => `local('${escapeCssSingleQuote(name)}')`).join(', ')
}

const getCompositeStyleTag = (): HTMLStyleElement | null => {
  if (typeof document === 'undefined') return null
  if (!document.head) return null
  let styleEl = document.getElementById('lx-lyric-composite-font') as HTMLStyleElement | null
  if (!styleEl) {
    styleEl = document.createElement('style')
    styleEl.id = 'lx-lyric-composite-font'
    document.head.appendChild(styleEl)
  }
  return styleEl
}

export interface LyricFontPresentation {
  fontFamily: string
  fontWeight: number
  signature: string
}

export interface ScriptPreviewStyles {
  latin: { fontFamily: string, fontWeight: string }
  cjk: { fontFamily: string, fontWeight: string }
}

export const getScriptFontStyles = (
  setting: Partial<LX.AppSetting>,
  families: SystemFontFamilyInfo[],
): ScriptPreviewStyles => {
  const resolved = resolveEffectiveLyricSettings(setting, families)
  const latinFamily = resolved.fontLatin
    ? `${quoteFontName(resolved.fontLatin)}, ${SYSTEM_UI_LATIN_STACK}`
    : SYSTEM_UI_LATIN_STACK
  const cjkFamily = resolved.fontCjk
    ? `${quoteFontName(resolved.fontCjk)}, ${SYSTEM_UI_CJK_STACK}`
    : SYSTEM_UI_CJK_STACK
  return {
    latin: {
      fontFamily: latinFamily,
      fontWeight: String(resolved.weightLatin),
    },
    cjk: {
      fontFamily: cjkFamily,
      fontWeight: String(resolved.weightCjk),
    },
  }
}

export const splitLyricFontRuns = (
  text: string,
): Array<{ text: string, isCjk: boolean }> => {
  if (!text) return []
  return text
    .split(CJK_RUN_SPLIT_RX)
    .filter(Boolean)
    .map(segment => ({
      text: segment,
      isCjk: CJK_CHAR_RX.test(segment),
    }))
}

export const syncLyricCompositeFont = (
  setting: Partial<LX.AppSetting>,
  families: SystemFontFamilyInfo[],
): LyricFontPresentation => {
  const { fontLatin, fontCjk, weightLatin, weightCjk } = resolveEffectiveLyricSettings(setting, families)

  const latinInfo = fontLatin
    ? findFamilyInfo(fontLatin, families)
    : findFirstAvailableCandidate(DEFAULT_LATIN_CANDIDATES, families)
  const cjkInfo = fontCjk
    ? findFamilyInfo(fontCjk, families)
    : findFirstAvailableCandidate(DEFAULT_CJK_CANDIDATES, families)

  const effectiveLatinName = fontLatin || (latinInfo?.family ?? '')
  const effectiveCjkName = fontCjk || (cjkInfo?.family ?? '')
  const fallbackStack = buildCssFallbackStack(effectiveLatinName, effectiveCjkName)
  const signature = `${effectiveLatinName}|${weightLatin}|${effectiveCjkName}|${weightCjk}|${families.length}`

  const canUseDirectCssStack =
    weightLatin === weightCjk &&
    (!latinInfo || !latinInfo.supportsCjk || effectiveLatinName === effectiveCjkName)

  if (canUseDirectCssStack || !families.length) {
    return {
      fontFamily: fallbackStack,
      fontWeight: weightLatin,
      signature,
    }
  }

  const latinFace = latinInfo ? pickMatchingFace(latinInfo.faces, weightLatin) : null
  const cjkFace = cjkInfo ? pickMatchingFace(cjkInfo.faces, weightCjk) : null

  const latinSrc = latinFace
    ? buildLocalSrcClause([...latinFace.names, effectiveLatinName])
    : (effectiveLatinName ? buildLocalSrcClause([effectiveLatinName]) : '')
  const cjkSrc = cjkFace
    ? buildLocalSrcClause([...cjkFace.names, effectiveCjkName])
    : (effectiveCjkName ? buildLocalSrcClause([effectiveCjkName]) : '')

  if (!latinSrc && !cjkSrc) {
    return {
      fontFamily: fallbackStack,
      fontWeight: weightLatin,
      signature,
    }
  }

  // Handle single-weight fonts (e.g. SimSun 400 only) needing bold (>=600) cleanly
  // without applying synthetic bolding to the other script.
  const latinNeedsFauxBold = weightLatin >= 600 && (latinFace?.weight ?? 400) < 550
  const cjkNeedsFauxBold = weightCjk >= 600 && (cjkFace?.weight ?? 400) < 550
  const containerWeight = (latinNeedsFauxBold || cjkNeedsFauxBold) ? 700 : 400
  const latinDeclaredWeight = containerWeight === 700
    ? (latinNeedsFauxBold ? 400 : 700)
    : 400
  const cjkDeclaredWeight = containerWeight === 700
    ? (cjkNeedsFauxBold ? 400 : 700)
    : 400

  if (signature !== lastAppliedCssSignature || !lastAppliedCompositeFontFamily) {
    fontStyleRevision += 1
    const compositeName = `__LX_Lyric_Composite_${fontStyleRevision}__`
    const rules: string[] = []
    if (latinSrc) {
      rules.push(`@font-face {\n  font-family: '${compositeName}';\n  src: ${latinSrc};\n  font-weight: ${latinDeclaredWeight};\n  font-style: normal;\n  unicode-range: ${LATIN_UNICODE_RANGE};\n}`)
    }
    if (cjkSrc) {
      rules.push(`@font-face {\n  font-family: '${compositeName}';\n  src: ${cjkSrc};\n  font-weight: ${cjkDeclaredWeight};\n  font-style: normal;\n  unicode-range: ${CJK_UNICODE_RANGE};\n}`)
    }

    const styleEl = getCompositeStyleTag()
    if (styleEl) {
      styleEl.textContent = rules.join('\n')
    }
    lastAppliedCssSignature = signature
    lastAppliedCompositeFontFamily = compositeName
    lastAppliedCompositeFontWeight = containerWeight
  }

  return {
    fontFamily: `'${lastAppliedCompositeFontFamily}', ${fallbackStack}`,
    fontWeight: lastAppliedCompositeFontWeight,
    signature,
  }
}

export const useLyricFontPresentation = (setting: LX.AppSetting) => {
  void loadSystemFontFamilies()
  return computed(() => syncLyricCompositeFont(setting, systemFontFamilies.value))
}
