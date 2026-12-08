/** 数值展示：10,000 以上用 w/亿 简写，鼠标悬停由 GameNumber 显示完整值。 */
export function fullNumber(value: unknown): string {
  const n = Number(value)
  if (!Number.isFinite(n)) return '—'
  return n.toLocaleString('zh-CN', { maximumFractionDigits: 2 })
}

export function compactNumber(value: unknown): string {
  const n = Number(value)
  if (!Number.isFinite(n)) return '—'
  const abs = Math.abs(n)
  if (abs < 10_000) return n.toLocaleString('zh-CN', { maximumFractionDigits: 2 })
  const sign = n < 0 ? '-' : ''
  if (abs >= 100_000_000) {
    const q = abs / 100_000_000
    return `${sign}${trim(q, q >= 100 ? 0 : q >= 10 ? 1 : 2)}亿`
  }
  const q = abs / 10_000
  return `${sign}${trim(q, q >= 1000 ? 0 : q >= 100 ? 1 : 2)}w`
}

function trim(v: number, maxDigits: number): string {
  const s = v.toFixed(maxDigits)
  return s.includes('.') ? s.replace(/0+$/, '').replace(/\.$/, '') : s
}
