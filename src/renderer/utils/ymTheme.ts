import { invoke } from '@tauri-apps/api/core'
import { ref } from '@common/utils/vueTools'

export type YmColorScheme = 'dark' | 'light' | 'auto'
export type YmAccentId = 'lilac' | 'sky' | 'mint' | 'sun' | 'rose' | 'flame'

export interface YmSwatchSpec {
  id: YmAccentId
  nameZh: string
  nameTw: string
  nameEn: string
  darkRgb: [number, number, number]
  lightRgb: [number, number, number]
}

export const YM_SWATCHES: YmSwatchSpec[] = [
  {
    id: 'lilac',
    nameZh: '暮紫',
    nameTw: '暮紫',
    nameEn: 'Lilac',
    darkRgb: [214, 176, 250],
    lightRgb: [124, 79, 214],
  },
  {
    id: 'sky',
    nameZh: '晴空',
    nameTw: '晴空',
    nameEn: 'Sky',
    darkRgb: [142, 197, 255],
    lightRgb: [47, 125, 225],
  },
  {
    id: 'mint',
    nameZh: '薄荷',
    nameTw: '薄荷',
    nameEn: 'Mint',
    darkRgb: [143, 227, 192],
    lightRgb: [31, 158, 110],
  },
  {
    id: 'sun',
    nameZh: '琥珀',
    nameTw: '琥珀',
    nameEn: 'Sun',
    darkRgb: [246, 196, 83],
    lightRgb: [200, 138, 10],
  },
  {
    id: 'rose',
    nameZh: '蔷薇',
    nameTw: '薔薇',
    nameEn: 'Rose',
    darkRgb: [255, 158, 181],
    lightRgb: [214, 64, 106],
  },
  {
    id: 'flame',
    nameZh: '炽橙',
    nameTw: '熾橙',
    nameEn: 'Flame',
    darkRgb: [255, 154, 92],
    lightRgb: [217, 96, 30],
  },
]

const SCHEME_KEY = 'ym_color_scheme'
const SWATCH_KEY = 'ym_accent_swatch'

const readScheme = (): YmColorScheme => {
  try {
    const val = window.localStorage.getItem(SCHEME_KEY)
    if (val === 'dark' || val === 'light' || val === 'auto') return val
  } catch {}
  return 'dark'
}

const readSwatch = (): YmAccentId => {
  try {
    const val = window.localStorage.getItem(SWATCH_KEY)
    if (YM_SWATCHES.some(s => s.id === val)) return val as YmAccentId
  } catch {}
  return 'lilac'
}

export const ymColorScheme = ref<YmColorScheme>(readScheme())
export const ymAccentId = ref<YmAccentId>(readSwatch())

let lastSyncedDwmDark: boolean | null = null

export function resolveYmIsDark(scheme: YmColorScheme = ymColorScheme.value): boolean {
  if (scheme === 'dark') return true
  if (scheme === 'light') return false
  if (typeof window !== 'undefined' && typeof window.shouldUseDarkColors === 'boolean') {
    return window.shouldUseDarkColors
  }
  return typeof window !== 'undefined' && Boolean(window.matchMedia?.('(prefers-color-scheme: dark)').matches)
}

const shadeRgb = (r: number, g: number, b: number, target: number, ratio: number): [number, number, number] => [
  Math.max(0, Math.min(255, Math.round(r + (target - r) * ratio))),
  Math.max(0, Math.min(255, Math.round(g + (target - g) * ratio))),
  Math.max(0, Math.min(255, Math.round(b + (target - b) * ratio))),
]

const pushAlphas = (lines: string[], prefix: string, r: number, g: number, b: number) => {
  for (let j = 1; j <= 9; j++) {
    lines.push(`${prefix}-alpha-${j * 100}:rgba(${r},${g},${b},${(1 - 0.1 * j).toFixed(2)});`)
  }
}

export function buildYmCssVars(isDark: boolean, accentId: YmAccentId = ymAccentId.value): string {
  const swatch = YM_SWATCHES.find(s => s.id === accentId) ?? YM_SWATCHES[0]
  const [r, g, b] = isDark ? swatch.darkRgb : swatch.lightRgb

  const lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255
  const accentInk = lum > 0.58 ? '#0b0b0d' : '#ffffff'

  const lines: string[] = [
    `--ym-accent:rgb(${r},${g},${b});`,
    `--ym-accent-ink:${accentInk};`,
    `--ym-accent-selection:rgba(${r},${g},${b},0.32);`,
    `--color-theme:rgb(${r},${g},${b});`,
    `--color-primary:rgb(${r},${g},${b});`,
    `--color-nav-font:${isDark ? '#f7f7f8' : '#0b0b0d'};`,
    `--color-badge-primary:rgb(${r},${g},${b});`,
    '--background-image:none;',
  ]

  pushAlphas(lines, '--color-primary', r, g, b)

  const darkTarget = isDark ? 16 : 0
  const lightTarget = isDark ? 245 : 255

  for (let i = 1; i <= 10; i++) {
    const ratio = i * 0.08
    const [dr, dg, db] = shadeRgb(r, g, b, darkTarget, ratio)
    lines.push(`--color-primary-dark-${i * 100}:rgb(${dr},${dg},${db});`)
    pushAlphas(lines, `--color-primary-dark-${i * 100}`, dr, dg, db)

    const [lr, lg, lb] = shadeRgb(r, g, b, lightTarget, ratio)
    lines.push(`--color-primary-light-${i * 100}:rgb(${lr},${lg},${lb});`)
    pushAlphas(lines, `--color-primary-light-${i * 100}`, lr, lg, lb)
  }

  const [d1r, d1g, d1b] = shadeRgb(r, g, b, darkTarget, 0.12)
  lines.push(
    `--color-primary-font:rgb(${r},${g},${b});`,
    `--color-primary-font-hover:rgba(${r},${g},${b},0.84);`,
    `--color-primary-font-active:rgb(${d1r},${d1g},${d1b});`,
    `--color-primary-background:${isDark ? '#18181b' : '#f4f4f5'};`,
    `--color-primary-background-hover:${isDark ? '#242428' : '#e4e4e7'};`,
    `--color-primary-background-active:${isDark ? '#303036' : '#d9d9de'};`,
    `--color-button-font:${isDark ? '#f7f7f8' : '#0b0b0d'};`,
    `--color-button-font-selected:${accentInk};`,
    `--color-button-background:${isDark ? '#242428' : '#e4e4e7'};`,
    `--color-button-background-selected:rgba(${r},${g},${b},0.22);`,
    `--color-button-background-hover:${isDark ? '#303036' : '#d9d9de'};`,
    `--color-button-background-active:${isDark ? '#3a3a42' : '#ceced5'};`,
  )

  // Neutral grayscale tokens aligned with Dark (#0B0B0D) / Light (#FFFFFF)
  const inkHi = isDark ? 247 : 11
  const inkLo = isDark ? 24 : 255
  for (let step = 0; step <= 20; step++) {
    const key = String(step * 50).padStart(3, '0')
    const ratio = step / 20
    const ch = Math.round(inkLo + (inkHi - inkLo) * ratio)
    lines.push(`--color-${key}:rgb(${ch},${ch},${isDark ? Math.min(255, ch + 1) : Math.min(255, ch + 2)});`)
  }

  lines.push(
    `--color-font:${isDark ? '#f7f7f8' : '#0b0b0d'};`,
    `--color-font-label:${isDark ? '#a1a1aa' : '#52525b'};`,
    `--color-content-background:${isDark ? '#0b0b0d' : '#ffffff'};`,
    `--color-main-background:${isDark ? '#0b0b0d' : '#ffffff'};`,
    `--color-app-background:${isDark ? '#0b0b0d' : '#ffffff'};`,
  )

  return `:root:root{${lines.join('')}}`
}

export function syncYmAccentCss(isDark: boolean = resolveYmIsDark()): void {
  if (typeof document === 'undefined') return
  const root = document.documentElement
  root.classList.toggle('theme-dark', isDark)
  root.classList.remove('theme-has-bg')

  const legacyStyle = (window as unknown as { dom_style?: HTMLStyleElement }).dom_style
  if (legacyStyle) legacyStyle.innerText = ''

  let styleEl = document.getElementById('ym-accent-override') as HTMLStyleElement | null
  if (!styleEl) {
    styleEl = document.createElement('style')
    styleEl.id = 'ym-accent-override'
    document.head.appendChild(styleEl)
  }
  styleEl.textContent = buildYmCssVars(isDark, ymAccentId.value)

  if (typeof window !== 'undefined' && lastSyncedDwmDark !== isDark) {
    lastSyncedDwmDark = isDark
    void invoke('window_set_dwm_dark', { dark: isDark }).catch(() => {})
  }
}

export function applyYmTheme(): void {
  syncYmAccentCss(resolveYmIsDark(ymColorScheme.value))
}

export function setYmColorScheme(scheme: YmColorScheme): void {
  ymColorScheme.value = scheme
  try {
    window.localStorage.setItem(SCHEME_KEY, scheme)
  } catch {}
  applyYmTheme()
}

export function setYmAccentId(id: YmAccentId): void {
  ymAccentId.value = id
  try {
    window.localStorage.setItem(SWATCH_KEY, id)
  } catch {}
  applyYmTheme()
}
