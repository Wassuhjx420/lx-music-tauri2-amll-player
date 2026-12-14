/**
 * explicit（儿童不宜）标记的识别与剥离。
 *
 * 五个源分两派：
 *   - wy 用结构化位 `mark & 0x100000`，标题是干净的（见 musicSdk/wy/*）
 *   - tx / kw / kg / mg 没有任何字段，只把标记写在标题文字里
 *
 * 标题里的写法也有两种：
 *   独立分组     'The Eminem Show (Explicit)' / 'Recovery (Deluxe Edition) [Explicit]'
 *   夹在别的分组里 'Curtains Up (Skit|Explicit)'  ——只能去掉 '|Explicit' 那截，'(Skit)' 要留着
 */
const INNER_RXP = /\s*[|｜]\s*explicit(?=\s*[)\]])/i
const GROUP_RXP = /\s*[([]\s*explicit\s*[)\]]/i
const INNER_RXP_G = new RegExp(INNER_RXP.source, 'gi')
const GROUP_RXP_G = new RegExp(GROUP_RXP.source, 'gi')

export const hasExplicitTag = (name?: string | null): boolean => {
  if (!name) return false
  return INNER_RXP.test(name) || GROUP_RXP.test(name)
}

export const stripExplicitTag = (name?: string | null): string => {
  if (!name) return ''
  return name
    .replace(INNER_RXP_G, '')
    .replace(GROUP_RXP_G, '')
    .replace(/\s{2,}/g, ' ')
    .trim()
}

/**
 * 一次拿到「干净标题 + 是否 explicit」。
 * 标题里的标记会被剥掉，改由小标呈现（Apple Music 的做法）。
 */
export const parseExplicitName = (name?: string | null): { name: string, explicit: boolean } => ({
  name: stripExplicitTag(name),
  explicit: hasExplicitTag(name),
})

/**
 * wy 的 explicit 位。专辑和单曲各有各的 mark，同一张 explicit 专辑里
 * 也会有不带这一位的干净曲目（和 Apple Music 一致）。
 *
 * 注意 mark 会超过 32 位（实测有 17181712384 这种值），而 JS 的 `&`
 * 会先把操作数取模 2^32 —— 好在 0x100000 在低 32 位内，截断不影响它。
 */
export const WY_EXPLICIT_MARK = 0x100000
export const isWyExplicitMark = (mark?: number | null): boolean => !!(Number(mark ?? 0) & WY_EXPLICIT_MARK)
