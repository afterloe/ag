export type GameIconKind = 'troops' | 'buildings' | 'items' | 'jewels' | 'resources' | 'nav' | 'defenses' | 'categories' | 'reports' | 'race'

const VALID_IDS: Record<GameIconKind, ReadonlySet<number>> = {
  troops: new Set([1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16, 17, 18, 19, 20]),
  buildings: new Set([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 17, 18, 19, 20]),
  items: new Set(Array.from({ length: 33 }, (_, i) => i + 1)),
  jewels: new Set([1, 2, 3, 4, 5]),
  resources: new Set([1, 2, 3, 4, 5, 6]),
  nav: new Set([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
  defenses: new Set([1, 2, 3, 4, 5]),
  categories: new Set([1, 2, 3, 4]),
  reports: new Set([1, 2, 3]),
  race: new Set([1, 2, 3]),
}

const BASE = `${import.meta.env.BASE_URL}assets/icons`

/** 新增兵种先以矢量源图落地，避免依赖 PNG 资源生成工具。 */
const SVG_TROOPS = new Set([18, 19, 20])
const SVG_BUILDINGS = new Set([20])
const SVG_NAV = new Set([10])
const SVG_RACE = new Set([1, 2, 3])

/** 图标文件只按稳定 id 命名；id 缺失或不在清单时返回空，由组件回退文字。 */
export function gameIconSrc(kind: GameIconKind, id?: number | null): string {
  if (!id || !Number.isFinite(id) || !VALID_IDS[kind].has(id)) return ''
  const svg = (kind === 'troops' && SVG_TROOPS.has(id)) || (kind === 'buildings' && SVG_BUILDINGS.has(id))
    || (kind === 'nav' && SVG_NAV.has(id)) || (kind === 'race' && SVG_RACE.has(id))
  const ext = svg ? 'svg' : 'png'
  return `${BASE}/${kind}/${id}.${ext}`
}
