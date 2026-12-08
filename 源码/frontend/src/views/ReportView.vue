<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { reportApi, type BattleCommand, type BattleReport, type LiveBattleUnit, type LiveBattleView } from '@/api/game'
import GameIcon from '@/components/GameIcon.vue'
import GameNumber from '@/components/GameNumber.vue'
import { compactNumber, fullNumber } from '@/utils/number'
import { SKILL_DEFS, skillDef } from '@/data/officerSkills'
import { useCityStore } from '@/stores/city'

// 战报中心（T26）：全部城市战报，按城市分组/聚合，可筛选；展开后看逐回合演练。
const store = useCityStore()
type CityReport = BattleReport & { cityId: number; cityName: string }
const reports = ref<CityReport[]>([])
const cityFilter = ref(0)
const err = ref('')
const expanded = ref<number | null>(null)
const roundsOpen = ref<number | null>(null)
const detailTroop = ref<null | { name: string; side: string; base: Record<string, number>; buffs: Record<string, number>; breakdown: string; formula?: string; parts?: { base: number; race?: number; officer: number; tech: number; formation: number; final: number }; race?: string; side2: string }>(null)
const busy = ref(false)
const liveReport = ref<CityReport | null>(null)
const live = ref<LiveBattleView | null>(null)
const liveErr = ref('')
const liveBusy = ref(false)
const liveMsg = ref('')
const spectateOpen = ref(false)
const analysisOpen = ref(false)
const nowMs = ref(Date.now())
const hoverUnit = ref<LiveBattleUnit | null>(null)
const commandDraft = ref<Record<number, { action: string; targetType: number | null }>>({})

type LiveState = NonNullable<LiveBattleView['state']>
const battleState = computed<LiveState | null>(() => {
  if (live.value?.state) return live.value.state
  const p = liveReport.value?.payload
  if (!p) return null
  const len = p.battlefield?.length ?? 1
  const units: LiveBattleUnit[] = []
  let wall: LiveState['wall'] | undefined
  for (const panel of p.panels ?? []) {
    const side = panel.side
    for (const u of panel.units ?? []) {
      units.push({
        side, name: u.name, troopType: u.troopType, count: u.count, startCount: u.count,
        pos: side.startsWith('防守方') ? 0 : len, hp: u.hp, armor: u.armor, atk: u.atk,
        speed: u.speed, range: u.range, alive: u.count > 0, defenseWeapon: false
      })
    }
    if (panel.wall && side.startsWith('防守方')) {
      wall = {
        name: panel.wall.label ?? '城墙', label: panel.wall.label,
        hp: panel.wall.hp, startHp: panel.wall.hp, armor: panel.wall.armor, count: 1,
        infinite: panel.wall.infinite
      }
    }
  }
  return {
    round: p.totalRounds ?? 0,
    maxRounds: 30,
    finished: true,
    winner: p.winner ?? null,
    battlefield: p.battlefield ?? { length: len, note: '历史战报' },
    units,
    wall,
    rounds: p.rounds ?? [],
    panels: p.panels ?? []
  }
})
let listTimer: number | undefined
let liveTimer: number | undefined
let clockTimer: number | undefined

function byCurrentCity(a: number, b: number) {
  const cur = store.currentCityId
  return (a === cur ? -1 : 0) - (b === cur ? -1 : 0) || a - b
}

const reportCitySummary = computed(() => {
 const map = new Map<number, { cityId: number; cityName: string; count: number }>()
 for (const r of reports.value) {
 const row = map.get(r.cityId) ?? { cityId: r.cityId, cityName: r.cityName, count: 0 }
 row.count++
 map.set(r.cityId, row)
 }
 return [...map.values()].sort((a, b) => byCurrentCity(a.cityId, b.cityId))
})

const reportGroups = computed(() => {
 const map = new Map<number, { cityId: number; cityName: string; reports: CityReport[] }>()
 for (const r of reports.value) {
 if (cityFilter.value && r.cityId !== cityFilter.value) continue
 const row = map.get(r.cityId) ?? { cityId: r.cityId, cityName: r.cityName, reports: [] }
 row.reports.push(r)
 map.set(r.cityId, row)
 }
 return [...map.values()].sort((a, b) => byCurrentCity(a.cityId, b.cityId))
})

const TYPE_META: Record<number, { name: string }> = {
 1: { name: '侦查' },
 2: { name: '掠夺' },
 3: { name: '征服' }
}
const LOOT_ICON: Record<string, number> = { food: 1, stone: 2, oil: 3, rare: 4, gold: 5 }
const RESOURCE_LABEL: Record<string, string> = { food: '粮食', stone: '矿产', oil: '石油', rare: '稀土', gold: '黄金' }

function reportWinner(r: CityReport): string | undefined {
 const p = r.payload
 if (p.winner) return p.winner
 if (p.live?.winner) return p.live.winner
 if (p.live?.status === 'FINISHED') {
   if (p.phantomResult) return p.phantomResult === 'SUCCESS' ? 'ATTACKER' : 'DEFENDER'
   return 'DRAW'
 }
 return undefined
}

function myResultMeta(winner?: string, viewerSide?: string, finished = false): { name: string; cls: string } {
 if (winner === 'DRAW') return { name: '平局（回合上限撤退）', cls: 'text-bg-warning' }
 if (!winner) return { name: finished ? '已结束' : '进行中', cls: 'text-bg-secondary' }
 const mine = viewerSide === 'DEFENDER' ? 'DEFENDER' : 'ATTACKER'
 return winner === mine
   ? { name: '我方胜利', cls: 'text-bg-success' }
   : { name: '我方失败', cls: 'text-bg-danger' }
}

function fmt(n: unknown): string {
 return compactNumber(n)
}

/** 旧战报里可能存了 Java 科学计数法（如 5.129398308E7），展示时统一还原成中文计量。 */
function prettyLogText(v: unknown): string {
 if (v == null) return ''
 return String(v).replace(/-?\d+(?:\.\d+)?[eE][+-]?\d+/g, (raw) => {
  const n = Number(raw)
  return Number.isFinite(n) ? compactNumber(n) : raw
 })
}

/** 伤害分色：技能加成（绿）/ 暴击（红）单独染色，形如 5,215,130（4,341,600 + 技能 873,530） */
function dmgParts(a: any): { total: string; parts: string[] } {
 const c = a.calc ?? {}
 const base = fmt(c.base)
 let total = fmt(c.base ?? c.total)
 const parts: string[] = []
 if (c.skillBonus) parts.push(`<span class="d-skill">技能 +${fmt(c.skillBonus)}</span>`)
 if (c.crit) parts.push(`<span class="d-crit">暴击 ×${c.crit}</span>`)
 return { total, parts }
}

function toggle(r: BattleReport) {
 expanded.value = expanded.value === r.id ? null : r.id
 if (expanded.value === null) roundsOpen.value = null
}

function toggleRounds(r: BattleReport) {
 roundsOpen.value = roundsOpen.value === r.id ? null : r.id
}

function sideKey(side: string | undefined): string {
 return side?.startsWith('防守方') ? 'def' : 'atk'
}

function viewerSideOf(): string {
  const p = liveReport.value?.payload ?? reports.value.find(r => r.id === expanded.value)?.payload
  return p?.viewerSide === 'DEFENDER' ? '防守方' : '进攻方'
}

function viewerIs(sideName: string): boolean {
  return viewerSideOf() === sideName
}

function targetOf(p: BattleReport['payload']) {
  return p.target ?? null
}

/** 老战报/活动战报可能缺字段，统一走这里取值，避免拼出 undefined。 */
function numOrNull(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null
}

/** 只有坐标齐全时才输出（x,y），否则整段省掉。 */
function coordText(p: BattleReport['payload']): string {
  const t = targetOf(p)
  const x = numOrNull(t?.tileX) ?? numOrNull(p.tileX)
  const y = numOrNull(t?.tileY) ?? numOrNull(p.tileY)
  return x === null || y === null ? '' : `（${x},${y}）`
}

function targetTitle(p: BattleReport['payload']): string {
  const t = targetOf(p)
  if (t?.cityName) {
    const code = t.cityCode ? ` ${t.cityCode}` : ''
    return `${t.cityName}${code}${coordText(p)}`
  }
  if (t?.cityId) return `城市 #${t.cityId}${coordText(p)}`
  const kind = t?.targetKindLabel ?? '目标'
  return `${kind}${coordText(p)}`
}

const PHANTOM_DEFENDER_FALLBACK = '域外幻影'
const GENERIC_DEFENDER_NAMES = new Set(['防守方', '目标', '守军'])

/** 活动战报标题：早期活动战报的 activityName/defenderName 是空的或是占位词，这里兜底。 */
function phantomTitle(p: BattleReport['payload']): string {
  const act = p.activityName?.trim() || '域外黑洞'
  const raw = p.defenderName?.trim()
  const def = raw && !GENERIC_DEFENDER_NAMES.has(raw) ? raw : PHANTOM_DEFENDER_FALLBACK
  return `${act} · 挑战${def}`
}

/** 战报列表标题：活动战报直接显示活动名，不显示地块。 */
function reportTitle(p: BattleReport['payload']): string {
  if (p.phantom) return phantomTitle(p)
  const t = targetOf(p)
  const level = numOrNull(p.tileLevel)
  // 城市本体已有城市名/编号，不再追加“X 级地块”，否则会误导成野地。
  const isCity = Boolean(t?.cityId) || t?.targetKind === 'city'
  return `目标 ${targetTitle(p)}${isCity || level === null ? '' : ` · ${level} 级地块`}`
}

function isOpponentSide(sideName: string): boolean {
  const p = liveReport.value?.payload ?? reports.value.find(r => r.id === expanded.value)?.payload
  return Boolean(p?.pvp) && !viewerIs(sideName)
}

function statText(n: unknown): string {
  return n === undefined || n === null ? '—' : fmt(n)
}

const SKILL_NAMES = Object.keys(SKILL_DEFS)

function panelOf(side: string): BattleReport['payload']['panels'][number] | undefined {
  return (battleState.value?.panels ?? []).find(p => p.side === side)
}

function officerNameOf(p: BattleReport['payload']['panels'][number] | undefined): string {
  if (!p) return '无'
  if (p.officerName) return p.officerName
  const text = p.officer ?? ''
  return text.split('（')[0] || '无'
}

function officerStatsOf(p: BattleReport['payload']['panels'][number] | undefined): { mil: number; scholar: number; logi: number } | null {
  if (!p) return null
  if (p.officerStats) return p.officerStats
  const m = (p.officer ?? '').match(/军事(\d+)\/学识(\d+)\/后勤(\d+)/)
  if (!m) return null
  return { mil: Number(m[1]), scholar: Number(m[2]), logi: Number(m[3]) }
}

function skillName(id: number | undefined): string {
  return SKILL_NAMES[(id ?? 0) - 1] ?? '未知技能'
}

function skillEffectText(id: number | undefined, level: number | undefined): string {
  const d = skillDef(skillName(id))
  const lv = Math.max(1, Math.min(3, level ?? 1))
  return d.effects[lv - 1] ?? '暂无数据'
}

function skillDesc(id: number | undefined): string {
  return skillDef(skillName(id)).desc
}

const FORM_BONUS_LABEL: Record<string, string> = {
  atk: '攻击', def: '防御', speed: '速度', hp: '生命', range: '射程', initiative: '出手'
}

function formationBonusText(bonus: Record<string, number> | undefined): string {
  if (!bonus) return '旧战报未记录'
  const parts: string[] = []
  for (const [key, val] of Object.entries(bonus)) {
    const label = FORM_BONUS_LABEL[key] ?? key
    if (key === 'range' || key === 'initiative') {
      if (Math.abs(val) > 0.0001) parts.push(`${label} +${Math.round(val * 100) / 100}`)
    } else if (Math.abs(val - 1) > 0.0001) {
      parts.push(`${label} ${val > 1 ? '+' : ''}${Math.round((val - 1) * 1000) / 10}%`)
    }
  }
  return parts.length ? parts.join(' · ') : '无加成'
}

function formationCounterText(counter: { mult: number; kind: string; target: string } | undefined): string {
  if (!counter) return ''
  if (counter.kind === '无') return `对阵 ${counter.target}：无克制`
  return `对阵 ${counter.target}：${counter.kind} ×${counter.mult}`
}

function raceBonusText(p: any): string {
  if (!p?.raceName) return ''
  const b = p.raceBonus ?? {}
  const parts = [`种族：${p.raceName}`]
  if (b.branch && b.branchAttrMult && b.branchAttrMult !== 1) {
    parts.push(`${b.branch}全属性 +${Math.round((b.branchAttrMult - 1) * 1000) / 10}%`)
  }
  if (b.rangeMult && b.rangeMult !== 1) {
    parts.push(`射程 +${Math.round((b.rangeMult - 1) * 1000) / 10}%`)
  }
  if (b.critRateAdd) parts.push(`暴击 +${Math.round(b.critRateAdd * 1000) / 10}%`)
  if (b.dodgeRateAdd) parts.push(`闪避 +${Math.round(b.dodgeRateAdd * 1000) / 10}%`)
  if (b.counters) parts.push(`克制 ${b.counters}`)
  if (b.finalDamageBonus) parts.push(`对其最终伤害 +${Math.round(b.finalDamageBonus * 1000) / 10}%`)
  return parts.join(' · ')
}

function raceUnitText(u: any): string {
  const b = u?.raceBonus
  if (!b) return ''
  const parts: string[] = []
  if (b.branchAttrMult && b.branchAttrMult !== 1) {
    parts.push(`全属性 ×${Math.round(b.branchAttrMult * 100) / 100}`)
  }
  if (b.rangeMult && b.rangeMult !== 1) {
    parts.push(`射程 ×${Math.round(b.rangeMult * 100) / 100}`)
  }
  return parts.length ? `种族加成：${parts.join(' · ')}（已计入最终属性）` : ''
}

function scoutPanel(r: BattleReport): any {
  return (r.payload.panels ?? []).find(p => p.side === '防守方')
}

function findUnit(r: BattleReport, sideName: string, name: string): any {
 for (const p of r.payload.panels ?? []) {
 if (p.side !== sideName) continue
 for (const u of p.units ?? []) if (u.name === name) return u
 }
 return { name, base: {}, buffs: {}, breakdown: '' }
}

function openTroop(u: any, sideName: string) {
 if (!u) return
 if (u.hidden) { liveMsg.value = 'PVP 战报：对手兵种属性已隐藏'; return }
 detailTroop.value = {
 name: u.name,
 side: sideName,
 base: u.breakdown?.base ?? { atk: u.atk ?? 0, armor: u.armor ?? 0, hp: u.hp ?? 0, speed: u.speed ?? 0, range: u.range ?? 0 },
 buffs: { atk: u.atk ?? 0, armor: u.armor ?? 0, hp: u.hp ?? 0, speed: u.speed ?? 0, range: u.range ?? 0 },
 breakdown: u.breakdown?.atk ?? u.atkFormula ?? '',
 formula: u.atkFormula ?? u.breakdown?.atk,
 parts: u.atkParts ?? u.breakdown?.atkParts,
 race: raceUnitText(u),
 side2: sideName
 }
}

function radarPoints(base: Record<string, number>): string {
 // 五维雷达：攻击/装甲/血量/速度/射程（归一化到固定量级）
 const vals = [
 (base.atk ?? 0) / 110,
 (base.armor ?? 0) / 70,
 (base.hp ?? 0) / 950,
 (base.speed ?? 0) / 13,
 (base.range ?? 0) / 11
 ]
 const cx = 90, cy = 78, R = 58
 return vals.map((v, i) => {
 const ang = (Math.PI * 2 * i) / 5 - Math.PI / 2
 const r = Math.min(1, Math.max(0.06, v)) * R
 return `${(cx + r * Math.cos(ang)).toFixed(1)},${(cy + r * Math.sin(ang)).toFixed(1)}`
 }).join(' ')
}


function isLive(r: CityReport): boolean {
  const st = r.payload.live?.status
  return st === 'BATTLE' || st === 'QUEUED'
}

function liveBadge(r: CityReport): string {
  const l = r.payload.live
  if (!l) return ''
  if (l.status === 'QUEUED') return '排队中'
  if (l.status === 'BATTLE') return '战斗中'
  return ''
}

function unitsOf(side: string): LiveBattleUnit[] {
  return (battleState.value?.units ?? []).filter(u => u.side === side)
}

const attackerUnits = computed(() => unitsOf('进攻方').filter(u => u.alive))
const defenderTargets = computed(() => unitsOf('防守方').filter(u => u.alive && !u.defenseWeapon))

function unitPct(u: LiveBattleUnit): number {
  const len = Math.max(1, battleState.value?.battlefield?.length ?? 1)
  // 战场横轴统一为绝对位置：0 在左（防守方起点），L 在右（进攻方起点）。
  // 进攻方推进后 pos 变小，图标应随之向左移动，不能再用镜像公式。
  return Math.max(0, Math.min(100, (u.pos / len) * 100))
}

/** 兵种剩余比例：剩余数量 / 本场参战数量，用于兵力条。 */
function strengthPct(u: LiveBattleUnit): number {
  const start = Number(u?.startCount ?? 0)
  if (!(start > 0)) return 0
  return Math.max(0, Math.min(100, (Number(u?.count ?? 0) / start) * 100))
}

/** 最近一次交战/移动发生的绝对位置，用于地图上的交战线。 */
const engagementPos = computed<number | null>(() => {
  const rounds = battleState.value?.rounds ?? []
  let fallback: number | null = null
  for (let i = rounds.length - 1; i >= 0; i--) {
    const actions = rounds[i]?.actions ?? []
    for (let j = actions.length - 1; j >= 0; j--) {
      const a = actions[j]
      if (typeof a?.pos !== 'number') continue
      if (fallback == null) fallback = a.pos
      if (String(a.actor ?? '').startsWith('进攻方') && (a.action === '攻击' || a.action === '移动')) return a.pos
    }
  }
  return fallback
})

const engagementPct = computed(() => {
  if (engagementPos.value == null) return null
  const len = Math.max(1, battleState.value?.battlefield?.length ?? 1)
  return Math.max(0, Math.min(100, (engagementPos.value / len) * 100))
})

function unitCount(u: LiveBattleUnit): string {
  return fullNumber(u.count)
}

function addCommand(troopType: number, action: string, targetType: number | null = null) {
  commandDraft.value = { ...commandDraft.value, [troopType]: { action, targetType } }
}

async function submitCommands() {
  if (!liveReport.value || !live.value) return
  const commands: BattleCommand[] = Object.entries(commandDraft.value)
    .filter(([tt]) => Number(tt))
    .map(([tt, v]) => ({
      troopType: Number(tt),
      action: v.action as BattleCommand['action'],
      targetType: v.targetType
    }))
  if (!commands.length) {
    liveMsg.value = '还没有下达指令：可先选“不移动 / 后退 / 指定攻击”'
    return
  }
  liveBusy.value = true
  liveMsg.value = ''
  try {
    const res = await reportApi.command(liveReport.value.id, commands)
    if (!res.ok) {
      liveMsg.value = res.reason ?? '指令未生效'
    } else {
      liveMsg.value = `指挥已排入下一回合（${res.queued ?? commands.length} 条）`
      commandDraft.value = {}
      await fetchLive()
    }
  } catch (e: any) {
    liveMsg.value = e?.message ?? '指令发送失败'
  } finally {
    liveBusy.value = false
  }
}

async function fetchLive() {
  if (!liveReport.value) return
  const id = liveReport.value.id
  try {
    live.value = await reportApi.live(id)
    liveErr.value = ''
    if (live.value.status === 'FINISHED') {
      if (liveTimer) { window.clearInterval(liveTimer); liveTimer = undefined }
      const row = reports.value.find(r => r.id === id)
      if (row) row.payload.live = live.value
    }
  } catch (e: any) {
    liveErr.value = e?.message ?? '战场状态加载失败'
  }
}

async function openLive(r: CityReport, spectate = true) {
  liveReport.value = r
  spectateOpen.value = spectate
  analysisOpen.value = !spectate
  live.value = null
  liveErr.value = ''
  liveMsg.value = ''
  commandDraft.value = {}
  hoverUnit.value = null
  await fetchLive()
  if (liveTimer) window.clearInterval(liveTimer)
  liveTimer = window.setInterval(() => {
    if (!liveReport.value) return
    if (live.value?.status === 'FINISHED') return
    fetchLive()
  }, 5000)
}

function closeLive() {
  spectateOpen.value = false
  analysisOpen.value = false
  if (liveTimer) { window.clearInterval(liveTimer); liveTimer = undefined }
  liveReport.value = null
  live.value = null
  commandDraft.value = {}
  hoverUnit.value = null
  load()
}

function openAnalysis(r: CityReport) {
  openLive(r, false)
}

function toggleAnalysis() {
  if (liveReport.value) openLive(liveReport.value, false)
}

function toggleSpectate() {
  if (liveReport.value) openLive(liveReport.value, true)
}

function onTargetChange(troopType: number, e: Event) {
  const val = Number((e.target as HTMLSelectElement).value) || null
  addCommand(troopType, val ? 'TARGET' : 'ADVANCE', val)
}

const countdown = computed(() => {
  const l = live.value
  if (!l) return 0
  if (l.phase === 'PREP') return Math.max(0, Math.ceil((l.readyAt - nowMs.value) / 1000))
  if (l.phase === 'ROUND') return Math.max(0, Math.ceil((l.nextRoundAt - nowMs.value) / 1000))
  return 0
})

type MvpStat = {
  side: string
  name: string
  troopType: number
  damage: number
  kills: number
  hits: number
  share: number
  count: number
  startCount: number
  alive: boolean
  estimated: boolean
}

function actorParts(actor?: string): { side: string; name: string } {
  const raw = String(actor ?? '')
  const cut = raw.indexOf('·')
  if (cut < 0) return { side: '', name: raw }
  return { side: raw.slice(0, cut), name: raw.slice(cut + 1) }
}

function addMvpDamage(map: Map<string, { side: string; name: string; damage: number; kills: number; hits: number }>,
                      actor: string | undefined, calc: any, extraKills = 0) {
  if (!calc) return
  const { side, name } = actorParts(actor)
  if (!side || !name || name === '城墙') return
  const key = `${side}:${name}`
  const row = map.get(key) ?? { side, name, damage: 0, kills: 0, hits: 0 }
  row.damage += Number(calc.real ?? calc.total ?? 0) || 0
  row.kills += Number(calc.losses ?? 0) + extraKills
  row.hits += 1
  map.set(key, row)
}

/** 从逐回合事件汇总输出/击毁，避免分析只重复显示战报已有的存活数量。 */
const mvpStats = computed<MvpStat[]>(() => {
  const rounds = battleState.value?.rounds ?? []
  const acc = new Map<string, { side: string; name: string; damage: number; kills: number; hits: number }>()
  for (const rd of rounds) {
    for (const a of rd.actions ?? []) {
      if (a.action === '攻击' || a.calc) addMvpDamage(acc, a.actor, a.calc)
      if (a.counter?.calc) addMvpDamage(acc, a.counter.actor, a.counter.calc)
    }
  }
  const totals = new Map<string, number>()
  for (const [key, row] of acc) totals.set(row.side, (totals.get(row.side) ?? 0) + row.damage)
  const units = battleState.value?.units ?? []
  const byName = new Map(units.map(u => [`${u.side}:${u.name}`, u]))
  const out: MvpStat[] = []
  for (const [key, row] of acc) {
    const u = byName.get(key)
    const total = Math.max(1, totals.get(row.side) ?? 0)
    out.push({
      side: row.side, name: row.name, troopType: u?.troopType ?? 0,
      damage: row.damage, kills: row.kills, hits: row.hits,
      share: Math.round(row.damage / total * 100),
      count: u?.count ?? 0, startCount: u?.startCount ?? 0,
      alive: u?.alive ?? true, estimated: false
    })
  }
  // 没有命中记录（准备阶段/旧战报）时，用潜在火力兜底，避免 MVP 空白。
  for (const side of ['进攻方', '防守方']) {
    if (out.some(x => x.side === side)) continue
    const us = units.filter(u => u.side === side && !u.defenseWeapon && u.startCount > 0)
    const best = [...us].sort((a, b) => Number(b.atk ?? 0) * b.startCount - Number(a.atk ?? 0) * a.startCount)[0]
    if (best) {
      out.push({
        side, name: best.name, troopType: best.troopType, damage: Number(best.atk ?? 0) * best.startCount,
        kills: 0, hits: 0, share: 100, count: best.count, startCount: best.startCount,
        alive: best.alive, estimated: true
      })
    }
  }
  return out
})

const mvpBySide = computed(() => ['进攻方', '防守方'].map(side => {
  const list = mvpStats.value.filter(x => x.side === side).sort((a, b) => b.damage - a.damage)
  return { side, mvp: list[0] ?? null }
}))

const damageRanking = computed(() => {
  const list = mvpStats.value.filter(x => !x.estimated && x.damage > 0).sort((a, b) => b.damage - a.damage)
  const max = Math.max(1, ...list.map(x => x.damage))
  return list.slice(0, 10).map(x => ({ ...x, pct: Math.max(2, Math.round(x.damage / max * 100)) }))
})

const outputShare = computed(() => {
  const atk = mvpStats.value.filter(x => x.side === '进攻方').reduce((a, x) => a + x.damage, 0)
  const def = mvpStats.value.filter(x => x.side === '防守方').reduce((a, x) => a + x.damage, 0)
  const total = atk + def
  return {
    atk, def, total,
    atkPct: total > 0 ? Math.round(atk / total * 100) : 0,
    defPct: total > 0 ? Math.round(def / total * 100) : 0
  }
})

type RoundInsight = {
  round: number
  atkDamage: number
  defDamage: number
  totalDamage: number
  atkKills: number
  defKills: number
  diff: number
  impact: number
  topAtk: string
  topDef: string
  events: string[]
  reason: string
}

const keyRounds = computed<RoundInsight[]>(() => {
  const rounds = battleState.value?.rounds ?? []
  const out: RoundInsight[] = []
  rounds.forEach((rd: any, idx: number) => {
    const round = Number(rd.round) || idx + 1
    let atkDamage = 0, defDamage = 0, atkKills = 0, defKills = 0
    const atkActors = new Map<string, number>(), defActors = new Map<string, number>()
    const events: string[] = []
    for (const a of rd.actions ?? []) {
      const actor = actorParts(a.actor)
      if (actor.side !== '进攻方' && actor.side !== '防守方') continue
      const calc = a.calc
      if (calc) {
        const dmg = Number(calc.real ?? calc.total ?? 0) || 0
        const kills = Number(calc.losses ?? 0) || 0
        if (actor.side === '进攻方') {
          atkDamage += dmg; atkKills += kills
          atkActors.set(actor.name, (atkActors.get(actor.name) ?? 0) + dmg)
        } else {
          defDamage += dmg; defKills += kills
          defActors.set(actor.name, (defActors.get(actor.name) ?? 0) + dmg)
        }
      }
      if (a.counter?.calc) {
        const cs = actorParts(a.counter.actor)
        const dmg = Number(a.counter.calc.real ?? a.counter.calc.total ?? 0) || 0
        if (cs.side === '进攻方') { atkDamage += dmg; atkKills += Number(a.counter.calc.losses ?? 0) || 0; atkActors.set(cs.name, (atkActors.get(cs.name) ?? 0) + dmg) }
        else if (cs.side === '防守方') { defDamage += dmg; defKills += Number(a.counter.calc.losses ?? 0) || 0; defActors.set(cs.name, (defActors.get(cs.name) ?? 0) + dmg) }
      }
      if (a.action === '攻击' && a.calc && events.length < 3) {
        const res = prettyLogText(a.result ?? '')
        if (res) events.push(`${actor.name} → ${a.target ?? '目标'}：${res}`)
      }
    }
    const topAtk = [...atkActors.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? ''
    const topDef = [...defActors.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? ''
    const totalDamage = atkDamage + defDamage
    const diff = atkDamage - defDamage
    out.push({ round, atkDamage, defDamage, totalDamage, atkKills, defKills, diff,
      impact: Math.max(totalDamage, Math.abs(diff) * 1.5), topAtk, topDef, events, reason: '' })
  })
  if (!out.length) return []
  const maxTotal = Math.max(...out.map(x => x.totalDamage))
  const maxSwing = Math.max(...out.map(x => Math.abs(x.diff)))
  return [...out]
    .sort((a, b) => b.impact - a.impact)
    .slice(0, 3)
    .map(x => ({ ...x,
      reason: x.totalDamage === maxTotal ? '最高输出回合'
        : Math.abs(x.diff) === maxSwing ? '最大攻防差回合' : '关键交火回合' }))
})

type TankStat = {
  side: string
  name: string
  troopType: number
  taken: number
  absorbed: number
  total: number
  share: number
  pct: number
}

/** 抗伤贡献：实际扣血 + 护甲吸收，归因到承受攻击的目标单位。 */
const tankStats = computed<TankStat[]>(() => {
  const rounds = battleState.value?.rounds ?? []
  const acc = new Map<string, { side: string; name: string; taken: number; absorbed: number; troopType: number }>()
  const byName = new Map((battleState.value?.units ?? []).map(u => [`${u.side}:${u.name}`, u]))
  const add = (target: string | undefined, calc: any) => {
    if (!calc) return
    const { side, name } = actorParts(target)
    if (!side || !name || name === '城墙') return
    const key = `${side}:${name}`
    const unit = byName.get(key)
    if (!unit) return
    const row = acc.get(key) ?? { side, name, taken: 0, absorbed: 0, troopType: unit.troopType }
    row.taken += Number(calc.real ?? calc.total ?? 0) || 0
    row.absorbed += Number(calc.armorAbsorbed ?? 0) || 0
    acc.set(key, row)
  }
  for (const rd of rounds) {
    for (const a of rd.actions ?? []) {
      if (a.action === '攻击' && a.calc) add(a.target, a.calc)
      if (a.counter?.calc) add(a.counter.target, a.counter.calc)
    }
  }
  const totals = new Map<string, number>()
  for (const row of acc.values()) totals.set(row.side, (totals.get(row.side) ?? 0) + row.taken + row.absorbed)
  const out = [...acc.values()].map(row => {
    const total = row.taken + row.absorbed
    const sideTotal = Math.max(1, totals.get(row.side) ?? 0)
    return { ...row, total, share: Math.round(total / sideTotal * 100), pct: 0 }
  })
  const max = Math.max(1, ...out.map(x => x.total))
  return out.map(x => ({ ...x, pct: Math.max(2, Math.round(x.total / max * 100)) }))
})

const tankRanking = computed(() => [...tankStats.value].sort((a, b) => b.total - a.total).slice(0, 8))
const tankTop = computed(() => ['进攻方', '防守方'].map(side => {
  const row = tankRanking.value.filter(x => x.side === side)[0] ?? null
  return { side, row }
}).filter(x => x.row))

const analysisSummary = computed(() => {
  const st = battleState.value
  if (!st) return []
  const kills = (side: string) => mvpStats.value.filter(x => x.side === side).reduce((a, x) => a + x.kills, 0)
  const wall = st.wall
  const ratio = outputShare.value.def > 0 ? (outputShare.value.atk / outputShare.value.def).toFixed(2) : '∞'
  return [
    { label: '输出占比', value: `进攻方 ${outputShare.value.atkPct}% / 防守方 ${outputShare.value.defPct}%` },
    { label: '总输出（攻 / 守）', value: `${compactNumber(outputShare.value.atk)} / ${compactNumber(outputShare.value.def)}` },
    { label: '输出优势', value: `进攻方 ${ratio} : 1` },
    { label: '有效击毁（攻 / 守）', value: `${compactNumber(kills('进攻方'))} / ${compactNumber(kills('防守方'))}` },
    { label: wall?.label ?? '城墙', value: wall ? (wall.infinite ? `耐久 ∞ · 护甲 ${wall.armor}` : `${compactNumber(wall.hp)} / ${compactNumber(wall.startHp)} 耐久 · 护甲 ${wall.armor}`) : '无城墙' },
    { label: '回合', value: `第 ${st.round} / ${st.maxRounds} 回合` }
  ]
})

const analysisNotes = computed(() => {
  const st = battleState.value
  if (!st) return []
  const notes: string[] = []
  for (const x of mvpBySide.value) {
    if (!x.mvp) continue
    const m = x.mvp
    notes.push(m.estimated
      ? `${x.side} MVP：${m.name}（暂未进入有效输出，按潜在火力估算）`
      : `${x.side} MVP：${m.name}，输出 ${compactNumber(m.damage)}，占本队 ${m.share}%，击毁 ${compactNumber(m.kills)}`)
  }
  const atk = mvpStats.value.filter(x => x.side === '进攻方').reduce((a, x) => a + x.damage, 0)
  const def = mvpStats.value.filter(x => x.side === '防守方').reduce((a, x) => a + x.damage, 0)
  if (atk > 0 || def > 0) {
    if (atk > def * 1.5) notes.push('进攻方输出显著领先，防守方主要靠城墙/高血量单位拖回合。')
    else if (def > atk * 1.5) notes.push('防守方输出更高，进攻方需要优先处理高输出单位或调整目标。')
    else notes.push('双方输出接近，胜负更取决于城墙剩余耐久和后续增援。')
  }
  if (outputShare.value.total > 0) {
    notes.push(`输出占比：进攻方 ${outputShare.value.atkPct}% / 防守方 ${outputShare.value.defPct}%，${outputShare.value.atkPct >= 50 ? '进攻方掌握火力主动' : '防守方火力更猛'}。`)
  }
  const units = st.units ?? []
  const airTypes = new Set([9, 10, 11, 18, 20])
  const initialCount = (u: any) => Number(u.startCount ?? u.count ?? 0) || 0
  const airCount = (side: string) => units.filter((u: any) => u.side === side && airTypes.has(Number(u.troopType))).reduce((a: number, u: any) => a + initialCount(u), 0)
  const atkAir = airCount('进攻方')
  const defAir = airCount('防守方')
  if (defAir > 0 && atkAir === 0) {
    notes.push(`守方有 ${compactNumber(defAir)} 个空军单位，攻方没有空军/制空单位，地面部队会持续被空中火力压制。`)
  } else if (atkAir > 0 && defAir === 0) {
    notes.push(`攻方有 ${compactNumber(atkAir)} 个空军单位，守方没有空军，制空权在攻方。`)
  }
  const kr = keyRounds.value[0]
  if (kr) notes.push(`关键回合：第 ${kr.round} 回合（${kr.reason}），进攻方输出 ${compactNumber(kr.atkDamage)} / 防守方 ${compactNumber(kr.defDamage)}。`)
  for (const t of tankTop.value) {
    if (!t.row) continue
    notes.push(`${t.side}抗伤最多：${t.row.name}，承伤 ${compactNumber(t.row.total)}（实际扣血 ${compactNumber(t.row.taken)} + 护甲吸收 ${compactNumber(t.row.absorbed)}）`)
  }
  if (st.wall && st.wall.hp > 0 && !st.wall.infinite) notes.push(`城墙仍有 ${compactNumber(st.wall.hp)} 耐久；护甲固定 ${st.wall.armor}，高攻单位更容易击穿。`)
  if (st.wall?.infinite) notes.push('域外幻影躯体耐久无限、护甲 0：只能打满回合，四肢清空后命中躯体即计分。')
  const result = battleState.value?.winner
  if (result) notes.push(`本场结果：${myResultMeta(result, viewerSideOf() === '防守方' ? 'DEFENDER' : 'ATTACKER').name}。`)
  return notes
})

const recentEvents = computed(() => {
  const rounds = battleState.value?.rounds ?? []
  const last = rounds[rounds.length - 1]
  const actions = last?.actions ?? []
  // 移动事件优先保留，不能被最后的攻击事件挤出实时战报；其余取最近 8 条。
  const movement = actions.filter((a: any) => a.move)
  const tail = actions.slice(-8)
  const seen = new Set<any>()
  return [...movement, ...tail].filter(a => {
    if (!a || seen.has(a)) return false
    seen.add(a)
    return true
  })
})

async function load() {
 busy.value = true
 err.value = ''
 try {
 if (!store.cities.length) await store.refresh()
 const lists = await Promise.all(store.cities.map(async c => {
 const rows = await reportApi.list(c.id, 100)
 return rows.map(r => ({ ...r, cityId: c.id, cityName: c.name }))
 }))
 reports.value = lists
 .flat()
 .sort((a, b) => b.createdAt - a.createdAt)
 if (cityFilter.value && !reportCitySummary.value.some(c => c.cityId === cityFilter.value)) {
 cityFilter.value = 0
 }
 } catch (e: any) {
 err.value = e?.message ?? '战报加载失败'
 } finally {
 busy.value = false
 }
}

onMounted(() => {
  load()
  listTimer = window.setInterval(load, 30000)
  clockTimer = window.setInterval(() => { nowMs.value = Date.now() }, 1000)
})

onUnmounted(() => {
  if (listTimer) window.clearInterval(listTimer)
  if (clockTimer) window.clearInterval(clockTimer)
  if (liveTimer) window.clearInterval(liveTimer)
})
</script>

<template>
 <div class="container py-3" style="max-width: 1080px">
 <div class="d-flex align-items-center flex-wrap gap-2 mb-2">
 <h5 class="mb-0">战报中心 <span class="text-muted small">全部城市 · 侦查 / 掠夺 / 征服的全程战斗演练</span></h5>
 <div class="ms-auto d-flex align-items-center gap-2">
 <select v-model.number="cityFilter" class="form-select form-select-sm" style="width:auto">
 <option :value="0">全部城市（{{ reports.length }}）</option>
 <option v-for="c in reportCitySummary" :key="c.cityId" :value="c.cityId">
 {{ c.cityName }}（{{ c.count }}）
 </option>
 </select>
 <button class="btn btn-sm btn-outline-light" :disabled="busy" @click="load">刷新</button>
 </div>
 </div>
 <div class="small text-muted mb-2">
 共 {{ reports.length }} 封战报 · {{ reportCitySummary.length }} 座城市；已按城市分组，选择城市可筛选
 </div>

 <div v-if="err" class="alert alert-warning py-2">{{ err }}</div>
 <div v-else-if="!reports.length" class="alert alert-secondary py-2 small">
 暂无战报。出征部队抵达目的地交战后自动生成战报（战场信息 / 逐回合演练 / 战损 / 奖励）。
 </div>
 <div v-else-if="!reportGroups.length" class="alert alert-secondary py-2 small">
 当前筛选城市暂无战报。
 </div>

 <div v-for="g in reportGroups" :key="g.cityId" class="mb-3">
 <div class="city-head d-flex align-items-center flex-wrap gap-2 mb-2">
 <strong>{{ g.cityName }}</strong>
 <span class="badge text-bg-light border">{{ g.reports.length }} 封</span>
 <span class="small text-muted">城市 #{{ g.cityId }}</span>
 </div>
 <div v-for="r in g.reports" :key="r.id" class="report-card mb-2" @click="toggle(r)">
 <div class="d-flex align-items-center flex-wrap gap-2">
 <span class="report-type" :title="TYPE_META[r.type]?.name ?? '战斗'">
 <GameIcon kind="reports" :id="r.type" :size="24" :alt="TYPE_META[r.type]?.name ?? '战斗'" />
 </span>
 <span class="small text-muted">{{ reportTitle(r.payload) }}</span>
 <span v-if="r.payload.actionType === 1" class="badge text-bg-info">侦查报告</span>
 <span class="badge" :class="myResultMeta(reportWinner(r), r.payload.viewerSide, r.payload.live?.status === 'FINISHED').cls">{{ myResultMeta(reportWinner(r), r.payload.viewerSide, r.payload.live?.status === 'FINISHED').name }}</span>
 <span v-if="r.payload.live" class="badge" :class="isLive(r) ? 'text-bg-danger' : 'text-bg-secondary'">
 {{ liveBadge(r) || '已结束' }}<template v-if="r.payload.live.status === 'QUEUED'"> #{{ r.payload.live.queuePosition }}</template>
 </span>
 <span class="small text-muted">{{ r.payload.totalRounds }} 回合</span>
 <button v-if="isLive(r)" class="btn btn-sm btn-outline-danger py-0" @click.stop="openLive(r, true)">⚔ 观战</button>
 <button class="btn btn-sm btn-outline-info py-0" @click.stop="openAnalysis(r)">📊 战场分析</button>
 <span v-if="Object.keys(r.payload.loot ?? {}).length" class="loot small">
 <span v-for="(v, k) in r.payload.loot" :key="k" class="me-2 loot-item" :title="RESOURCE_LABEL[k] ?? k">
 <GameIcon v-if="LOOT_ICON[k]" kind="resources" :id="LOOT_ICON[k]" :size="16" />
 {{ fmt(v) }}
 </span>
 </span>
 <span v-if="Object.keys(r.payload.drops ?? {}).length" class="small text-info">{{ Object.entries(r.payload.drops).map(([k, v]) => k + '×' + v).join('、') }}</span>
 <span class="small text-muted ms-auto">{{ new Date(r.createdAt).toLocaleString('zh-CN') }}</span>
 <span class="text-primary small">{{ expanded === r.id ? '收起 ▲' : '演练详情 ▼' }}</span>
 </div>

 <div v-if="expanded === r.id" class="mt-2 border-top pt-2" @click.stop>
 <!-- 战场初始化信息 -->
 <div class="bf-box small mb-2">{{ r.payload.battlefield?.note }}</div>

 <!-- 侦查报告：只有侦查战显示；旧战报没有 intel 字段时回退提示 -->
 <div v-if="r.payload.actionType === 1" class="intel-card small mb-2">
   <div class="d-flex align-items-center flex-wrap gap-2">
     <strong>🕵 侦查报告</strong>
     <span v-if="r.payload.intel?.available" class="badge text-bg-success">情报已回传</span>
     <span v-else-if="r.payload.intel?.available === false" class="badge text-bg-danger">情报未回传</span>
     <span v-else class="badge text-bg-secondary">历史战报</span>
     <span v-if="r.payload.intel?.result" class="text-muted">{{ r.payload.intel.result }}</span>
   </div>
   <template v-if="r.payload.intel?.available">
     <div class="mt-1">
       目标：<strong>({{ r.payload.intel.tileX ?? r.payload.tileX }},{{ r.payload.intel.tileY ?? r.payload.tileY }})</strong>
       · {{ r.payload.intel.terrainName ?? '未知地形' }} Lv{{ r.payload.intel.tileLevel ?? r.payload.tileLevel }}
       · {{ r.payload.intel.targetKindLabel ?? '目标' }}
       <template v-if="r.payload.intel.city">
         · 归属城市：<strong>{{ r.payload.intel.city.cityName }}</strong>
         （{{ r.payload.intel.city.playerName ?? '未知玩家' }} · 市政 Lv{{ r.payload.intel.city.townhallLevel }}）
       </template>
     </div>
     <div class="mt-1"><span class="text-warning">守军：</span>
       <span v-for="u in r.payload.intel.units ?? []" :key="u.troopType" class="me-2">
         {{ u.name }} ×<GameNumber :value="u.count" />
       </span>
       <span v-if="!(r.payload.intel.units?.length)" class="text-muted">未发现守军</span>
     </div>
     <div v-if="r.payload.intel.officer" class="mt-1 text-muted">
       军官：<strong>{{ r.payload.intel.officer.name }}</strong>
       · 军事{{ r.payload.intel.officer.mil }} / 学识{{ r.payload.intel.officer.scholar }} / 后勤{{ r.payload.intel.officer.logi }}
     </div>
     <div class="mt-1 text-muted">
       阵法：<strong>{{ r.payload.intel.formation?.name ?? '普通' }} Lv{{ r.payload.intel.formation?.level ?? 1 }}</strong>
       <template v-if="r.payload.intel.techs">
         · 科技：武器{{ r.payload.intel.techs['武器'] ?? 0 }} 装甲{{ r.payload.intel.techs['装甲'] ?? 0 }} 火控{{ r.payload.intel.techs['火控'] ?? 0 }} 推进{{ r.payload.intel.techs['推进'] ?? 0 }} 生命{{ r.payload.intel.techs['生命'] ?? 0 }}
       </template>
     </div>
     <div v-if="r.payload.intel.wall" class="mt-1 text-muted">
       城墙：耐久 <GameNumber :value="r.payload.intel.wall.hp" /> · 装甲 <GameNumber :value="r.payload.intel.wall.armor" />
     </div>
     <div v-if="r.payload.intel.defense?.length" class="mt-1 text-muted">
       城防：<span v-for="d in r.payload.intel.defense" :key="d.name" class="me-2">{{ d.name }} ×{{ d.count }}</span>
     </div>
     <div v-if="r.payload.intel.cityResources" class="mt-1 text-muted">
       城市资源：
       <span v-for="(v, k) in r.payload.intel.cityResources" :key="k" class="me-2">{{ RESOURCE_LABEL[k] ?? k }} {{ compactNumber(v) }}</span>
       · 人口 {{ compactNumber(r.payload.intel.population ?? 0) }}
     </div>
     <div v-if="r.payload.intel.defenderTechNote" class="text-muted mt-1">{{ r.payload.intel.defenderTechNote }}</div>
   </template>
   <div v-else-if="r.payload.intel?.available === false" class="mt-1 text-danger">
     {{ r.payload.intel.reason ?? '进攻方全灭，情报未回传' }}
   </div>
   <div v-else class="mt-1 text-muted">
     这封是历史侦查战报，尚未记录独立侦查报告字段；以下为战斗快照中的守军信息。
     <div v-if="scoutPanel(r)" class="mt-1 text-body">
       守军：
       <span v-for="u in scoutPanel(r).units ?? []" :key="u.troopType" class="me-2">{{ u.name }} ×<GameNumber :value="u.count" /></span>
       <span v-if="scoutPanel(r).officer"> · 军官：{{ scoutPanel(r).officer }}</span>
       <span v-if="scoutPanel(r).formation"> · 阵法：{{ scoutPanel(r).formation }}</span>
     </div>
     <div v-if="scoutPanel(r)?.techs" class="mt-1">
       科技：武器{{ scoutPanel(r).techs['武器'] ?? 0 }} 装甲{{ scoutPanel(r).techs['装甲'] ?? 0 }} 火控{{ scoutPanel(r).techs['火控'] ?? 0 }} 推进{{ scoutPanel(r).techs['推进'] ?? 0 }} 生命{{ scoutPanel(r).techs['生命'] ?? 0 }}
     </div>
   </div>
 </div>

 <!-- 双方战前面板 -->
 <div class="row g-2 mb-2">
 <div v-for="p in r.payload.panels ?? []" :key="p.side" class="col-md-6">
 <div class="panel-box small" :class="'panel-' + sideKey(p.side)">
 <div class="fw-bold" :class="sideKey(p.side) === 'def' ? 'text-warning' : 'text-info'">{{ p.side }} · {{ p.name }}</div>
 <div v-if="p.hidden" class="small text-muted">PVP 战报：对手的科技、军官与兵种属性已隐藏；仅保留兵力与战损。</div>
<template>
<div class="text-muted" v-if="!p.hidden">
 军官：{{ p.officer ?? '无' }} | 阵法：
 <strong>{{ p.formationName ?? p.formation ?? '无' }}</strong>
 <span v-if="p.formationLevel"> Lv{{ p.formationLevel }}</span>
 </div>
 <div class="small text-muted" v-if="!p.hidden">
 {{ formationCounterText(p.formationCounter) || '克制：旧战报未记录' }}
 · 加成：{{ formationBonusText(p.formationBonus) }}
 </div>
 <div v-if="!p.hidden && p.officerSkills?.length" class="small text-muted">
 军官技能：
 <span v-for="sk in p.officerSkills" :key="sk.id" class="me-2">{{ skillName(sk.id) }} Lv{{ sk.level }}</span>
 </div>
 <div v-if="!p.hidden && p.techs" class="text-muted">科技：武器{{ p.techs['武器'] }} 装甲{{ p.techs['装甲'] }} 火控{{ p.techs['火控'] }} 推进{{ p.techs['推进'] }} 生命{{ p.techs['生命'] }}</div>
 <div v-for="u in p.units ?? []" :key="u.troopType" class="unit-line">
 <span v-if="u.phantom" class="unit-label">{{ u.name }}</span>
 <a v-else class="unit-link" @click="openTroop(u, p.side)">{{ u.name }}</a>
 ×<GameNumber :value="u.count" />
 <span v-if="!p.hidden" class="text-muted">攻{{ statText(u.atk) }} 甲{{ statText(u.armor) }} 血{{ statText(u.hp) }} 速{{ statText(u.speed) }} 程{{ statText(u.range) }}</span>
 <div v-if="!p.hidden && u.atkFormula && !u.phantom" class="small text-muted" style="font-size:11px">{{ u.atkFormula }}</div>
 </div>
 <div v-for="d in p.defense ?? []" :key="d.name" class="unit-line text-muted">
 {{ d.name }} ×<GameNumber :value="d.count" /> 座
 <template v-if="!p.hidden">（攻{{ statText(d.atk) }} 甲{{ statText(d.armor) }} 血{{ statText(d.hp) }} 程{{ statText(d.range) }}）</template>
 </div>
 <div v-if="p.wall" class="unit-line text-muted">
 {{ p.wall.label ?? '城墙' }}：耐久
 <template v-if="p.wall.infinite">∞</template>
 <GameNumber v-else :value="p.wall.hp" />
 · 装甲 <GameNumber :value="p.wall.armor" />
 </div>
</template>
 </div>
 </div>
 </div>

 <div v-if="r.payload.officerExpGain" class="alert alert-success py-1 small mt-2">
 带队军官经验 +{{ r.payload.officerExpGain.toLocaleString() }}
 </div>
 <div v-if="r.payload.punishment" class="alert alert-warning py-1 small mt-2">
 PVP 征服：城市仍归守方；守方人口清零；守方最高等级建筑降 1 级。
 </div>

 <!-- 战损报告 -->
 <div class="fw-bold small mt-2">战损报告（点击兵种看属性复盘）</div>
 <div class="row g-2 mb-2">
 <div v-for="ls in r.payload.lossReport ?? []" :key="ls.side" class="col-md-6">
 <div class="panel-box small" :class="'panel-' + sideKey(ls.side)">
 <div class="fw-bold" :class="sideKey(ls.side) === 'def' ? 'text-warning' : 'text-info'">{{ ls.side }}【{{ ls.side === '进攻方' ? '出征部队' : '守军' }}】</div>
 <div v-for="(l, li) in ls.lines ?? []" :key="li" class="loss-line">
 <template v-if="l.kind === 'wall'">
 <span class="unit-label">{{ l.name }}</span>
 <template v-if="l.infinite">
 <span class="text-muted">累计承受伤害</span>
 <strong class="d-real"><GameNumber :value="(l.startHp ?? 0) - (l.endHp ?? 0)" /></strong>
 </template>
 <template v-else>
 <span class="text-muted">耐久</span>
 <GameNumber :value="l.startHp" /> → <span :class="l.endHp === 0 ? 'text-danger' : ''"><GameNumber :value="l.endHp" /></span>
 <span v-if="(l.startHp ?? 0) > (l.endHp ?? 0)" class="d-loss-delta">（-<GameNumber :value="(l.startHp ?? 0) - (l.endHp ?? 0)" />）</span>
 </template>
 <span class="text-muted"> · 装甲 <GameNumber :value="l.armor" /></span>
 </template>
 <template v-else-if="l.kind === 'defense'">
 <span class="unit-label">{{ l.name }}</span>
 ×<GameNumber :value="l.start" /> → <span :class="l.end === 0 ? 'text-danger' : ''"><GameNumber :value="l.end" /></span>
 <span v-if="(l.start ?? 0) > (l.end ?? 0)" class="d-loss-delta">（-<GameNumber :value="(l.start ?? 0) - (l.end ?? 0)" />）</span>
 <span class="text-muted"> · 装甲 <GameNumber :value="l.armor" /></span>
 </template>
 <template v-else>
 <a class="unit-link" @click="openTroop(findUnit(r, ls.side, l.name), ls.side)">{{ l.name }}</a>
 <GameNumber :value="l.start" /> → <span :class="l.end === 0 ? 'text-danger' : ''"><GameNumber :value="l.end" /></span>
 <span v-if="(l.start ?? 0) > (l.end ?? 0)" class="d-loss-delta">（-<GameNumber :value="(l.start ?? 0) - (l.end ?? 0)" />）</span>
 </template>
 </div>
 </div>
 </div>
 </div>

 <button class="btn btn-sm btn-outline-info mb-2" @click="toggleRounds(r)">
 {{ roundsOpen === r.id ? '收起战斗过程 ▲' : '展开战斗过程 ▼' }}
 </button>
 <template v-if="roundsOpen === r.id">
 <div class="fw-bold small mb-1">战斗过程（{{ r.payload.totalRounds }} 回合，技能声明置顶）</div>
 <div v-for="rd in r.payload.rounds ?? []" :key="rd.round" class="round-box mb-2">
 <div class="fw-bold small">—— 第 {{ rd.round }} 回合 ——</div>
 <div v-for="(d, i) in rd.declarations ?? []" :key="i" class="skill-line">{{ d }}</div>
 <div v-for="(a, i) in rd.actions ?? []" :key="i" class="action-line">
 <div>
 <span class="actor" :class="sideKey(a.actor)">{{ a.actor }}</span>
 <template v-if="a.move">
 → 推进 {{ fmt(a.move.from) }} → {{ fmt(a.move.to) }}（移动 {{ fmt(a.move.dist) }}）
 <span class="text-muted">当前位置 {{ fmt(a.pos) }}</span>
 </template>
 <template v-if="a.action === '攻击'">
 · 攻击 <span class="target" :class="sideKey(a.target)">{{ a.target }}</span>
 （距离 {{ fmt(a.dist) }}）
 <span v-if="a.dodged" class="d-dodge">【被闪避！{{ prettyLogText(a.result) }}】</span>
 <template v-else>
 基础伤害 <strong :title="fullNumber(a.calc.base ?? a.calc.total)">{{ dmgParts(a).total }}</strong>
 <span v-if="dmgParts(a).parts.length">（{{ fmt(a.calc.base) }} × 衰减{{ fmt(a.calc.decay) }} × 类型{{ fmt(a.calc.typeBonus) }}<template v-if="a.calc.formationCounter != 1"> × 克制{{ fmt(a.calc.formationCounter) }}</template> + <span v-html="dmgParts(a).parts.join(' + ')"></span>）</span>
 <span class="text-muted">− 护甲 <GameNumber :value="a.calc.armor" /> · 吸收 <GameNumber :value="a.calc.armorAbsorbed" /> → 真实 <strong class="d-real"><GameNumber :value="a.calc.real" /></strong></span>
 <span v-if="a.calc.losses != null"> → {{ a.target?.split('·')[1] }}损失 <strong class="d-loss"><GameNumber :value="a.calc.losses" /></strong>（剩 <GameNumber :value="a.calc.targetLeft" />）</span>
 <span class="text-muted small">{{ prettyLogText(a.result) }}</span>
 </template>
 </template>
 <template v-else-if="a.action !== '攻击'">
 · {{ a.action }} <span v-if="a.target" class="target" :class="sideKey(a.target)">{{ a.target }}</span>
 <span v-if="a.dodged" class="d-dodge">【被闪避！{{ prettyLogText(a.result) }}】</span>
 <span v-else-if="a.calc" class="text-muted">基础伤害 <GameNumber :value="a.calc.base ?? a.calc.total" /> − 护甲 <GameNumber :value="a.calc.armor" /> · 吸收 <GameNumber :value="a.calc.armorAbsorbed" /> → 真实 <GameNumber :value="a.calc.real" /> {{ prettyLogText(a.result) }}</span>
 <span v-else class="text-muted">{{ prettyLogText(a.result) }}</span>
 </template>
 </div>
 <div v-if="a.counter" class="counter-line">
 ↩{{ a.counter.actor }} {{ a.counter.action }}
 <template v-if="a.counter.dodged">→ <span class="d-dodge">被闪避！</span></template>
 <template v-else-if="a.counter.calc">
 → 伤害 <GameNumber :value="a.counter.calc.total" /> → 真实 <strong class="d-real"><GameNumber :value="a.counter.calc.real" /></strong>
 → {{ prettyLogText(a.counter.result) }}
 </template>
 <template v-else>{{ prettyLogText(a.counter.result) }}</template>
 </div>
 <div v-if="a.counter?.splash" class="splash-line">
 溅射 → {{ a.counter.splash.target }} {{ prettyLogText(a.counter.splash.result) }}
 </div>
 <div v-if="a.counterBlocked" class="counter-blocked">
 无法还击：距离 {{ fmt(a.counterBlocked.dist) }} 超过 {{ a.counterBlocked.unit }}射程
 {{ fmt(a.counterBlocked.range) }}，目标不在射程内
 </div>
 <div v-if="a.splash" class="splash-line">
 溅射 → {{ a.splash.target }} {{ prettyLogText(a.splash.result) }}
 </div>
 <div v-if="a.reflect" class="counter-line">
 ⟲ {{ a.reflect.actor }} 反震 → {{ a.reflect.unit }}
 <template v-if="a.reflect.dodged">：被闪避</template>
 <template v-else>：伤害 <strong class="d-real"><GameNumber :value="a.reflect.damage" /></strong>（{{ prettyLogText(a.reflect.result) }}）</template>
 </div>
 </div>
 <div class="small text-muted mt-1">回合结束：{{ Object.entries(rd.endState ?? {}).map(([k, v]) => k + '：' + Object.entries(v ?? {}).map(([n, c]) => n + ' ' + compactNumber(c)).join('、')).join(' ｜ ') }}</div>
 </div>
 </template>

 <!-- 奖励明细 -->
 <div v-if="Object.keys(r.payload.loot ?? {}).length" class="small">
 <span class="fw-bold">战利品（随部队返程回城入仓）：</span>
 <span v-for="(v, k) in r.payload.loot" :key="k" class="me-2 text-success">
 <GameIcon v-if="LOOT_ICON[k]" kind="resources" :id="LOOT_ICON[k]" :size="16" />
 {{ RESOURCE_LABEL[k] ?? k }} +<GameNumber :value="v" />
 </span>
 </div>
 <div v-if="Object.keys(r.payload.drops ?? {}).length" class="small mt-1">
 <span class="fw-bold">军官道具掉落：</span><span class="text-info">{{ Object.entries(r.payload.drops).map(([k, v]) => k + '×' + v).join('、') }}</span>
 </div>
 </div>
 </div>
 </div>

 <!-- 兵种属性复盘弹窗（雷达图 + 分解） -->
 <div v-if="detailTroop" class="troop-modal" @click.self="detailTroop = null">
 <div class="troop-panel" @click.stop>
 <div class="d-flex">
 <h6 class="mb-2">{{ detailTroop.side }} · {{ detailTroop.name }}（加成后面板 / 属性分解）</h6>
 <button class="btn-close btn-close-white ms-auto" @click="detailTroop = null"></button>
 </div>
 <div class="d-flex gap-3">
 <svg width="180" height="160">
 <polygon points="90,20 145,59 124,122 56,122 35,59" class="radar-bg"></polygon>
 <polygon :points="radarPoints(detailTroop.base)" class="radar-val"></polygon>
 <text x="90" y="14" class="radar-t">攻击</text>
 <text x="150" y="58" class="radar-t">装甲</text>
 <text x="126" y="140" class="radar-t">血量</text>
 <text x="52" y="140" class="radar-t">速度</text>
 <text x="14" y="58" class="radar-t">射程</text>
 </svg>
 <div class="small flex-grow-1">
 <div class="fw-bold mb-1">基础值 → 加成后</div>
 <div>攻击：{{ fmt(detailTroop.base.atk) }} → <strong>{{ fmt(detailTroop.buffs.atk) }}</strong></div>
 <div>装甲：{{ fmt(detailTroop.base.armor) }} → <strong>{{ fmt(detailTroop.buffs.armor) }}</strong></div>
 <div>血量：{{ fmt(detailTroop.base.hp) }} → <strong>{{ fmt(detailTroop.buffs.hp) }}</strong></div>
 <div>速度：{{ fmt(detailTroop.base.speed) }} → <strong>{{ fmt(detailTroop.buffs.speed) }}</strong></div>
 <div>射程：{{ fmt(detailTroop.base.range) }} → <strong>{{ fmt(detailTroop.buffs.range) }}</strong></div>
 <div class="text-muted mt-2 small">{{ detailTroop.formula || detailTroop.breakdown }}</div>
 <div v-if="detailTroop.race" class="text-info small">{{ detailTroop.race }}</div>
 <div v-if="detailTroop.parts" class="text-muted small">
 攻击拆分：基础 {{ fmt(detailTroop.parts.base) }} + 种族 {{ fmt(detailTroop.parts.race ?? 0) }} + 军官 {{ fmt(detailTroop.parts.officer) }}
 + 科技 {{ fmt(detailTroop.parts.tech) }} + 阵法 {{ fmt(detailTroop.parts.formation) }}
 = {{ fmt(detailTroop.parts.final) }}
 </div>
 </div>
 </div>
 </div>
 </div>
 </div>

 <!-- 实时观战 / 战场分析 -->
 <div v-if="spectateOpen || analysisOpen" class="live-overlay" @click.self="closeLive">
 <div class="live-panel" :class="{ 'analysis-mode': analysisOpen }">
 <div class="live-head">
 <div>
 <h5 class="mb-1">
 <template v-if="liveReport">{{ reportTitle(liveReport.payload) }}</template>
 <template v-else>战场</template>
 <span v-if="live" class="badge ms-2" :class="live.status === 'FINISHED' ? 'text-bg-secondary' : 'text-bg-danger'">
 {{ live.status === 'FINISHED' ? '已结束' : live.status === 'QUEUED' ? '排队中' : '战斗中' }}
 </span>
 </h5>
 <div class="small text-muted">
 <template v-if="live">
 第 {{ live.round }} / {{ live.maxRounds }} 回合 ·
 <template v-if="live.phase === 'PREP'">战场准备 {{ countdown }}s</template>
 <template v-else-if="live.phase === 'ROUND'">下一回合 {{ countdown }}s</template>
 <template v-else-if="live.phase === 'QUEUED'">排队 #{{ live.queuePosition }}</template>
 <template v-else>战斗结束</template>
 · 观战状态每 5 秒同步
 </template>
 </div>
 </div>
 <div class="ms-auto d-flex gap-2">
 <button v-if="!analysisOpen" class="btn btn-sm btn-outline-info" @click="toggleAnalysis">📊 战场分析</button>
 <button v-else class="btn btn-sm btn-outline-danger" @click="toggleSpectate">⚔ 返回观战</button>
 <button class="btn-close btn-close-white" @click="closeLive"></button>
 </div>
 </div>

 <div v-if="liveErr" class="alert alert-warning py-2 mt-2">{{ liveErr }}</div>

 <template v-if="live && battleState">
 <!-- 战场分析 -->
 <template v-if="analysisOpen">
 <div class="mvp-grid">
 <div v-for="x in mvpBySide" :key="x.side" class="mvp-card" :class="x.side === '防守方' ? 'mvp-def' : 'mvp-atk'">
 <div class="mvp-title">{{ x.side }} · MVP</div>
 <template v-if="x.mvp">
 <div class="mvp-name">
 <GameIcon kind="troops" :id="x.mvp.troopType" :size="30" />
 <span>{{ x.mvp.name }}</span>
 </div>
 <div class="mvp-damage">{{ compactNumber(x.mvp.damage) }} <span>输出</span></div>
 <div class="mvp-sub">
 <span>占本队 {{ x.mvp.share }}%</span>
 <span>击毁 {{ compactNumber(x.mvp.kills) }}</span>
 </div>
 </template>
 <div v-else class="text-muted small">暂无可统计的单位。</div>
 </div>
 </div>

 <div class="analysis-grid">
 <div class="analysis-card">
 <div class="fw-bold mb-2">📈 战局读数</div>
 <div v-for="row in analysisSummary" :key="row.label" class="analysis-row">
 <span class="text-muted">{{ row.label }}</span><strong>{{ row.value }}</strong>
 </div>
 </div>
 <div class="analysis-card">
 <div class="fw-bold mb-2">🧭 判断与建议</div>
 <div v-for="(n, i) in analysisNotes" :key="i" class="analysis-note">• {{ n }}</div>
 <div v-if="!analysisNotes.length" class="text-muted small">暂无额外判断。</div>
 </div>
 </div>

 <div class="analysis-card mt-2">
 <div class="fw-bold mb-2">🧩 阵法对比</div>
 <div class="formation-grid">
 <div v-for="p in battleState.panels ?? []" :key="'form-' + p.side" class="formation-box" :class="'formation-' + sideKey(p.side)">
 <div class="fw-bold" :class="sideKey(p.side) === 'def' ? 'text-warning' : 'text-info'">{{ p.side }}</div>
 <div>阵法：<strong>{{ p.formationName ?? p.formation ?? '无' }}</strong><span v-if="p.formationLevel"> Lv{{ p.formationLevel }}</span></div>
 <div class="small text-warning">{{ formationCounterText(p.formationCounter) || '克制：旧战报未记录' }}</div>
 <div class="small text-muted">加成：{{ formationBonusText(p.formationBonus) }}</div>
 <div v-if="raceBonusText(p)" class="small race-line">🐾 {{ raceBonusText(p) }}</div>
 </div>
 </div>
 </div>

 <div class="analysis-card mt-2">
 <div class="fw-bold mb-2">⏱ 关键回合</div>
 <div v-if="keyRounds.length" class="key-round-list">
 <div v-for="kr in keyRounds" :key="kr.round" class="key-round">
 <div class="key-round-head">
 <strong>第 {{ kr.round }} 回合</strong>
 <span class="badge text-bg-warning">{{ kr.reason }}</span>
 <span class="ms-auto small text-muted">攻 {{ compactNumber(kr.atkDamage) }} / 守 {{ compactNumber(kr.defDamage) }}</span>
 </div>
 <div class="small text-muted mt-1">
 击毁：<span class="text-info">{{ compactNumber(kr.atkKills) }}</span> / <span class="text-warning">{{ compactNumber(kr.defKills) }}</span>
 <template v-if="kr.topAtk"> · 进攻主力 {{ kr.topAtk }}</template>
 <template v-if="kr.topDef"> · 防守主力 {{ kr.topDef }}</template>
 </div>
 <div v-for="(ev, i) in kr.events.slice(0, 2)" :key="i" class="key-round-event">{{ ev }}</div>
 </div>
 </div>
 <div v-else class="text-muted small">当前还没有回合记录，准备阶段结束后生成。</div>
 </div>

 <div class="analysis-card mt-2">
 <div class="fw-bold mb-2">🔥 输出贡献</div>
 <div v-if="damageRanking.length" class="damage-list">
 <div v-for="d in damageRanking" :key="d.side + d.name" class="damage-row">
 <GameIcon kind="troops" :id="d.troopType" :size="20" />
 <span class="damage-name">{{ d.name }}</span>
 <span class="badge" :class="d.side === '防守方' ? 'text-bg-warning' : 'text-bg-info'">{{ d.side }}</span>
 <div class="damage-bar"><div class="damage-fill" :class="d.side === '防守方' ? 'def' : 'atk'" :style="{ width: d.pct + '%' }"></div></div>
 <span class="damage-share" :title="'占本队输出 ' + d.share + '%'">{{ d.share }}%</span>
 <span class="damage-val">{{ compactNumber(d.damage) }}</span>
 </div>
 </div>
 <div v-else class="text-muted small">本场尚未产生有效攻击，准备阶段结束后这里会显示各兵种输出排名。</div>
 </div>

 <div class="analysis-card mt-2">
 <div class="fw-bold mb-2">🛡 抗伤贡献 <span class="small text-muted">承伤 = 实际扣血 + 护甲吸收</span></div>
 <div v-if="tankRanking.length" class="damage-list">
 <div v-for="t in tankRanking" :key="t.side + t.name" class="damage-row tank-row">
 <GameIcon kind="troops" :id="t.troopType" :size="20" />
 <span class="damage-name">{{ t.name }}</span>
 <span class="badge" :class="t.side === '防守方' ? 'text-bg-warning' : 'text-bg-info'">{{ t.side }}</span>
 <div class="damage-bar"><div class="damage-fill" :class="t.side === '防守方' ? 'def' : 'atk'" :style="{ width: t.pct + '%' }"></div></div>
 <span class="damage-share" :title="'占本队承伤 ' + t.share + '%'">{{ t.share }}%</span>
 <span class="damage-val">{{ compactNumber(t.total) }}</span>
 <div class="tank-detail">承伤 {{ compactNumber(t.total) }} · 实际扣血 {{ compactNumber(t.taken) }} · 护甲吸收 {{ compactNumber(t.absorbed) }}</div>
 </div>
 </div>
 <div v-else class="text-muted small">本场尚未产生有效承伤，准备阶段结束后这里会显示各兵种抗伤排名。</div>
 </div>
 </template>

 <!-- 观战 -->
 <template v-else>
 <div class="live-status-strip">
 <span class="phase-pill" :class="live.phase === 'PREP' ? 'prep' : live.phase === 'ROUND' ? 'round' : 'queued'">
 {{ live.phase === 'PREP' ? '准备战场' : live.phase === 'ROUND' ? '交战中' : live.phase === 'QUEUED' ? '排队等待' : '已结束' }}
 </span>
 <span class="small">回合倒计时 <strong class="count-num">{{ countdown }}</strong> 秒</span>
 <span class="small text-muted">战场长度 {{ battleState.battlefield.length }} · {{ battleState.battlefield.note }}</span>
 <span v-if="live.winner" class="ms-auto small">结果：<strong>{{ myResultMeta(live.winner, liveReport?.payload.viewerSide).name }}</strong></span>
 </div>

 <div class="battle-grid">
 <!-- 防守方：左侧纵向排列 -->
 <div class="battle-side-defense">
 <div class="side-title def">🛡 防守方 · 左侧 <span :class="viewerIs('防守方') ? 'me-badge' : 'enemy-badge'">{{ viewerIs('防守方') ? '我' : '敌' }}</span></div>
 <div v-if="isOpponentSide('防守方')" class="side-officer pvp-hidden">
 <div class="fw-bold">防守方 · 对手</div>
 <div class="small text-muted">PVP 战报：对手的科技、军官详情与兵种属性已隐藏；仅保留兵力、战损和结果。</div>
</div>
<div v-else-if="panelOf('防守方')" class="side-officer">
 <div class="d-flex align-items-center gap-1 flex-wrap">
 <span class="fw-bold">防守方军官：{{ officerNameOf(panelOf('防守方')) }}</span>
 <span v-if="officerStatsOf(panelOf('防守方'))" class="small text-muted">军 {{ officerStatsOf(panelOf('防守方'))?.mil }} · 学 {{ officerStatsOf(panelOf('防守方'))?.scholar }} · 后 {{ officerStatsOf(panelOf('防守方'))?.logi }}</span>
 </div>
 <div class="small mt-1">
 阵法：<strong>{{ panelOf('防守方')?.formationName ?? panelOf('防守方')?.formation }}</strong>
 <span v-if="panelOf('防守方')?.formationLevel"> Lv{{ panelOf('防守方')?.formationLevel }}</span>
 <span class="ms-1 text-warning">{{ formationCounterText(panelOf('防守方')?.formationCounter) }}</span>
 </div>
 <div class="small text-muted">阵法加成：{{ formationBonusText(panelOf('防守方')?.formationBonus) }}</div>
 <div v-if="raceBonusText(panelOf('防守方'))" class="small race-line">🐾 {{ raceBonusText(panelOf('防守方')) }}</div>
 <div v-if="panelOf('防守方')?.officerSkills?.length" class="skill-mini-list">
 <div v-for="sk in panelOf('防守方')?.officerSkills" :key="sk.id" class="skill-mini" :title="skillDesc(sk.id)">
 <span class="skill-mini-name">{{ skillName(sk.id) }} Lv{{ sk.level }}</span>
 <span class="text-muted">{{ skillEffectText(sk.id, sk.level) }}</span>
 </div>
 </div>
 <div v-else class="small text-muted">{{ panelOf('防守方')?.officerSkills ? '军官技能：无' : '军官技能：旧战报未记录' }}</div>
 </div>
 <div v-if="battleState.wall && battleState.wall.hp !== undefined" class="wall-card">
 <div class="d-flex align-items-center">
 <span class="fw-bold">{{ battleState.wall.label ?? '城墙' }}</span>
 <span class="ms-auto small">
 <template v-if="battleState.wall.infinite">耐久 ∞ · 护甲 {{ battleState.wall.armor }}</template>
 <template v-else>耐久 {{ fmt(battleState.wall.hp) }} / {{ fmt(battleState.wall.startHp) }}</template>
 </span>
 </div>
 <div v-if="!battleState.wall.infinite" class="wall-bar"><div class="wall-fill" :style="{ width: Math.max(0, Math.min(100, (battleState.wall.hp / Math.max(1, battleState.wall.startHp)) * 100)) + '%' }"></div></div>
 <div class="small text-muted">{{ battleState.wall.infinite ? '无限耐久，打不穿；四肢清空后可攻击，命中即计分' : '护甲固定 ' + battleState.wall.armor + ' · 升级只提升耐久' }}</div>
 </div>
 <div v-for="u in unitsOf('防守方')" :key="'d' + u.troopType" class="bf-unit def" :class="{ dead: !u.alive }"
 @mouseenter="hoverUnit = u" @mouseleave="hoverUnit = null">
 <div class="d-flex align-items-center gap-1">
 <GameIcon v-if="!String(u.name ?? '').startsWith('幻影')" kind="troops" :id="u.troopType" :size="20" />
 <span class="fw-bold">{{ u.name }}</span>
 <span v-if="u.defenseWeapon" class="badge text-bg-warning">城防</span>
 <span class="ms-auto small" :class="!u.alive ? 'text-danger' : ''"><GameNumber :value="u.count" /> <span v-if="!u.alive">✕</span></span>
 </div>
 <div class="strength-track" :title="`剩余 ${fullNumber(u.count)} / ${fullNumber(u.startCount)}`">
 <div class="strength-fill def" :style="{ width: strengthPct(u) + '%' }"></div>
 </div>
 <div class="small text-muted">兵力 {{ compactNumber(u.count) }} / {{ compactNumber(u.startCount) }} · 位置 {{ u.pos }} · 射程 {{ statText(u.range) }} · 攻 {{ statText(u.atk) }} / 甲 {{ statText(u.armor) }} / 血 {{ statText(u.hp) }}</div>
 </div>
 <div v-if="!unitsOf('防守方').length" class="text-muted small p-2">无守军单位</div>
 </div>

 <!-- 中间：距离与战场事件 -->
 <div class="battle-center">
 <div class="distance-head">↔ 双方距离</div>
 <div class="battle-map">
 <div class="map-axis">
 <span class="map-end left">0 · 防守</span>
 <div class="map-axis-line"></div>
 <span class="map-end right">进攻 · {{ battleState.battlefield.length }}</span>
 </div>
 <div class="map-group def">
 <div class="map-group-title def">防守方 · 从左列展开</div>
 <div v-for="u in unitsOf('防守方')" :key="'md' + u.troopType" class="map-lane" :class="{ dead: !u.alive }">
 <span class="map-lane-name">{{ u.name }}</span>
 <div class="map-lane-track">
 <span class="map-chip def" :class="{ dead: !u.alive }" :style="{ left: unitPct(u) + '%' }" :title="u.name + ' ×' + fullNumber(u.count) + ' @' + u.pos">{{ u.name.slice(0, 2) }}</span>
 </div>
 <span class="map-pos">{{ u.pos }}</span>
 </div>
 </div>
 <div class="map-group atk">
 <div class="map-group-title atk">进攻方 · 从右列展开</div>
 <div v-for="u in unitsOf('进攻方')" :key="'ma' + u.troopType" class="map-lane" :class="{ dead: !u.alive }">
 <span class="map-lane-name">{{ u.name }}</span>
 <div class="map-lane-track">
 <span class="map-chip atk" :class="{ dead: !u.alive }" :style="{ left: unitPct(u) + '%' }" :title="u.name + ' ×' + fullNumber(u.count) + ' @' + u.pos">{{ u.name.slice(0, 2) }}</span>
 </div>
 <span class="map-pos">{{ u.pos }}</span>
 </div>
 </div>
 <div v-if="engagementPct !== null" class="map-engagement" :style="{ left: engagementPct + '%' }">
 <span>交战 {{ engagementPos }}</span>
 </div>
 </div>
 <div class="center-summary">
 <div><span class="text-muted">进攻方 <span :class="viewerIs('进攻方') ? 'me-badge' : 'enemy-badge'">{{ viewerIs('进攻方') ? '我' : '敌' }}</span></span> <strong>{{ compactNumber(unitsOf('进攻方').filter(u => u.alive).reduce((a, u) => a + u.count, 0)) }}</strong></div>
 <div><span class="text-muted">防守方 <span :class="viewerIs('防守方') ? 'me-badge' : 'enemy-badge'">{{ viewerIs('防守方') ? '我' : '敌' }}</span></span> <strong>{{ compactNumber(unitsOf('防守方').filter(u => u.alive).reduce((a, u) => a + u.count, 0)) }}</strong></div>
 </div>
 <div class="live-feed">
 <div class="fw-bold small mb-1">📜 实时战报</div>
 <div v-for="(e, i) in recentEvents" :key="i" class="feed-line">
 <span class="actor" :class="sideKey(e.actor)">{{ e.actor }}</span>
 <span>{{ e.action }}</span>
 <span v-if="e.move" class="text-muted"> 推进 {{ fmt(e.move.from) }} → {{ fmt(e.move.to) }}</span>
 <span v-if="e.target && !e.move" class="target" :class="sideKey(e.target)">{{ e.target }}</span>
 <span v-if="e.result" class="text-muted"> · {{ prettyLogText(e.result) }}</span>
 </div>
 <div v-if="!recentEvents.length" class="text-muted small">战斗开始后，这里会显示每回合的实时事件。</div>
 </div>
 </div>

 <!-- 进攻方：右侧纵向排列 -->
 <div class="battle-side-attack">
 <div class="side-title atk">⚔ 进攻方 · 右侧 <span :class="viewerIs('进攻方') ? 'me-badge' : 'enemy-badge'">{{ viewerIs('进攻方') ? '我' : '敌' }}</span></div>
 <div v-if="isOpponentSide('进攻方')" class="side-officer pvp-hidden">
 <div class="fw-bold">进攻方 · 对手</div>
 <div class="small text-muted">PVP 战报：对手的科技、军官详情与兵种属性已隐藏；仅保留兵力、战损和结果。</div>
</div>
<div v-else-if="panelOf('进攻方')" class="side-officer">
 <div class="d-flex align-items-center gap-1 flex-wrap">
 <span class="fw-bold">进攻方军官：{{ officerNameOf(panelOf('进攻方')) }}</span>
 <span v-if="officerStatsOf(panelOf('进攻方'))" class="small text-muted">军 {{ officerStatsOf(panelOf('进攻方'))?.mil }} · 学 {{ officerStatsOf(panelOf('进攻方'))?.scholar }} · 后 {{ officerStatsOf(panelOf('进攻方'))?.logi }}</span>
 </div>
 <div class="small mt-1">
 阵法：<strong>{{ panelOf('进攻方')?.formationName ?? panelOf('进攻方')?.formation }}</strong>
 <span v-if="panelOf('进攻方')?.formationLevel"> Lv{{ panelOf('进攻方')?.formationLevel }}</span>
 <span class="ms-1 text-warning">{{ formationCounterText(panelOf('进攻方')?.formationCounter) }}</span>
 </div>
 <div class="small text-muted">阵法加成：{{ formationBonusText(panelOf('进攻方')?.formationBonus) }}</div>
 <div v-if="raceBonusText(panelOf('进攻方'))" class="small race-line">🐾 {{ raceBonusText(panelOf('进攻方')) }}</div>
 <div v-if="panelOf('进攻方')?.officerSkills?.length" class="skill-mini-list">
 <div v-for="sk in panelOf('进攻方')?.officerSkills" :key="sk.id" class="skill-mini" :title="skillDesc(sk.id)">
 <span class="skill-mini-name">{{ skillName(sk.id) }} Lv{{ sk.level }}</span>
 <span class="text-muted">{{ skillEffectText(sk.id, sk.level) }}</span>
 </div>
 </div>
 <div v-else class="small text-muted">{{ panelOf('进攻方')?.officerSkills ? '军官技能：无' : '军官技能：旧战报未记录' }}</div>
 </div>
 <div v-for="u in unitsOf('进攻方')" :key="'a' + u.troopType" class="bf-unit atk" :class="{ dead: !u.alive }"
 @mouseenter="hoverUnit = u" @mouseleave="hoverUnit = null">
 <div class="d-flex align-items-center gap-1">
 <GameIcon kind="troops" :id="u.troopType" :size="20" />
 <span class="fw-bold">{{ u.name }}</span>
 <span class="ms-auto small" :class="!u.alive ? 'text-danger' : ''"><GameNumber :value="u.count" /> <span v-if="!u.alive">✕</span></span>
 </div>
 <div class="strength-track" :title="`剩余 ${fullNumber(u.count)} / ${fullNumber(u.startCount)}`">
 <div class="strength-fill atk" :style="{ width: strengthPct(u) + '%' }"></div>
 </div>
 <div class="small text-muted">兵力 {{ compactNumber(u.count) }} / {{ compactNumber(u.startCount) }} · 位置 {{ u.pos }} · 射程 {{ statText(u.range) }} · 攻 {{ statText(u.atk) }} / 甲 {{ statText(u.armor) }} / 血 {{ statText(u.hp) }}</div>
 </div>
 <div v-if="!unitsOf('进攻方').length" class="text-muted small p-2">无进攻单位</div>
 </div>
 </div>

 <!-- 指挥 -->
 <div v-if="live.status !== 'FINISHED' && live.phase !== 'QUEUED'" class="command-panel">
 <div class="d-flex align-items-center flex-wrap gap-2">
 <div class="fw-bold">🎮 下一回合指挥</div>
 <span class="small text-muted">倒计时内下达，下一回合生效；不操作默认推进。</span>
 <span v-if="liveMsg" class="small text-info ms-auto">{{ liveMsg }}</span>
 </div>
 <div class="command-grid">
 <div v-for="u in attackerUnits" :key="'c' + u.troopType" class="command-row">
 <span class="command-name"><GameIcon kind="troops" :id="u.troopType" :size="18" /> {{ u.name }}</span>
 <button class="btn btn-sm" :class="commandDraft[u.troopType]?.action === 'HOLD' ? 'btn-primary' : 'btn-outline-light'" @click="addCommand(u.troopType, 'HOLD')">不移动</button>
 <button class="btn btn-sm" :class="commandDraft[u.troopType]?.action === 'BACK' ? 'btn-warning' : 'btn-outline-light'" @click="addCommand(u.troopType, 'BACK')">后退</button>
 <select class="form-select form-select-sm" style="width: 160px"
 :value="commandDraft[u.troopType]?.targetType ?? ''"
 @change="onTargetChange(u.troopType, $event)">
 <option value="">指定攻击…</option>
 <option v-for="t in defenderTargets" :key="t.troopType" :value="t.troopType">{{ t.name }}（{{ compactNumber(t.count) }}）</option>
 </select>
 <button class="btn btn-sm" :class="commandDraft[u.troopType]?.action === 'TARGET' ? 'btn-danger' : 'btn-outline-danger'"
 :disabled="!commandDraft[u.troopType]?.targetType" @click="addCommand(u.troopType, 'TARGET', commandDraft[u.troopType]?.targetType ?? null)">锁定目标</button>
 </div>
 <div v-if="!attackerUnits.length" class="text-muted small">进攻方已无可指挥部队。</div>
 </div>
 <div class="d-flex align-items-center gap-2 mt-2">
 <button class="btn btn-sm btn-primary" :disabled="liveBusy" @click="submitCommands">提交指挥</button>
 <span class="small text-muted">已选 {{ Object.keys(commandDraft).length }} 个兵种</span>
 </div>
 </div>
 <div v-else-if="live.phase === 'QUEUED'" class="alert alert-secondary py-2 small mt-2">
 前方同目标战斗尚未结束，本队排队 #{{ live.queuePosition }}；轮到时自动进入准备阶段。
 </div>
 </template>
 </template>
 <div v-else-if="live" class="alert alert-secondary py-3 text-center">该战报没有实时战场快照，只能查看历史战报详情。</div>
 <div v-else class="text-center text-muted py-5">战场加载中…</div>

 <!-- 悬浮兵种属性 -->
 <div v-if="hoverUnit" class="unit-hover">
 <div class="fw-bold"><GameIcon kind="troops" :id="hoverUnit.troopType" :size="18" /> {{ hoverUnit.name }} ×{{ fullNumber(hoverUnit.count) }}</div>
 <div class="small">存活 {{ hoverUnit.count }} / {{ hoverUnit.startCount }} · {{ hoverUnit.alive ? '作战中' : '已覆灭' }}</div>
 <div class="small">攻击 {{ statText(hoverUnit.atk) }} · 护甲 {{ statText(hoverUnit.armor) }} · 血量 {{ statText(hoverUnit.hp) }}</div>
 <div class="small">速度 {{ statText(hoverUnit.speed) }} · 射程 {{ statText(hoverUnit.range) }} · 位置 {{ hoverUnit.pos }}</div>
 </div>
 </div>
 </div>
</template>

<style scoped>
.report-card { border: 1px solid #2a2f36; border-radius: 8px; background: #1b1f24; padding: 10px 12px; cursor: var(--game-cursor-pointer, pointer); }
.intel-card { border: 1px solid #3b4d3e; border-radius: 8px; background: #18241c; padding: 8px 10px; }
.city-head { border-bottom: 1px solid #2a2f36; padding-bottom: 4px; }
.report-card:hover { border-color: #0d6efd; }
.loot { color: #6ee7a0; }
.loot-item { display: inline-flex; align-items: center; gap: 2px; }
.report-type { display: inline-flex; align-items: center; justify-content: center; width: 26px; height: 26px; }
.bf-box { background: #10141a; border: 1px dashed #2a2f36; border-radius: 8px; padding: 6px 10px; color: #9ec5fe; }
.panel-box { background: #15181d; border-radius: 8px; padding: 8px 10px; }
.panel-atk { border-left: 3px solid #4dabf7; }
.panel-def { border-left: 3px solid #ff922b; }
.unit-line { margin-top: 2px; }
.unit-link { color: #6ea8fe; cursor: var(--game-cursor-pointer, pointer); text-decoration: underline dotted; }
.round-box { background: #10141a; border-radius: 8px; padding: 6px 10px; }
.skill-line { color: #ffd43b; font-size: .85rem; margin: 2px 0; }
.action-line { font-size: .85rem; margin: 4px 0; padding-left: 10px; border-left: 2px solid #2a2f36; }
.actor { font-weight: 600; }
.actor.atk { color: #4dabf7; }
.actor.def { color: #ff922b; }
.target.atk { color: #a5d8ff; }
.target.def { color: #ffc078; }
.d-skill { color: #6ee7a0; }
.d-crit { color: #ff8787; }
.d-dodge { color: #ffd43b; }
.d-real { color: #ffa8a8; }
.d-loss { color: #ff8787; }
.d-loss-delta { color: #ff6b6b; font-weight: 600; margin-left: 4px; }
.counter-line { color: #ffc078; font-size: .82rem; margin-left: 14px; }
.counter-blocked { color: #9aa4b2; font-size: .8rem; margin-left: 14px; }
.splash-line { color: #74c0fc; font-size: .82rem; margin-left: 14px; }
.loss-line { margin: 2px 0; }
.unit-label { color: #d6e2ee; font-weight: 600; margin-right: 4px; }
.troop-modal { position: fixed; inset: 0; background: rgba(0,0,0,.6); display: flex; align-items: center; justify-content: center; z-index: 60; }
.troop-panel { background: #1b1f24; border: 1px solid #2a2f36; border-radius: 10px; padding: 16px; width: 440px; max-width: 92vw; }
.radar-bg { fill: rgba(110,167,254,.08); stroke: #2a2f36; }
.radar-val { fill: rgba(110,231,160,.35); stroke: #6ee7a0; stroke-width: 2; }
.radar-t { fill: #868e96; font-size: 10px; text-anchor: middle; }

/* 实时观战 / 战场分析 */
.live-overlay { position: fixed; inset: 0; background: rgba(3, 6, 10, .82); display: flex; align-items: center; justify-content: center; z-index: 70; padding: 16px; }
.live-panel { width: min(1180px, 98vw); max-height: 94vh; overflow: auto; background: #12161c; border: 1px solid #2a3441; border-radius: 12px; padding: 14px 16px; box-shadow: 0 12px 40px rgba(0,0,0,.55); }
.live-head { display: flex; align-items: flex-start; gap: 8px; border-bottom: 1px solid #26303b; padding-bottom: 8px; }
.live-status-strip { display: flex; align-items: center; flex-wrap: wrap; gap: 12px; padding: 8px 0; }
.phase-pill { border-radius: 999px; padding: 2px 10px; font-size: .78rem; font-weight: 700; }
.phase-pill.prep { background: rgba(255,212,59,.16); color: #ffd43b; }
.phase-pill.round { background: rgba(255,107,107,.16); color: #ff8787; }
.phase-pill.queued { background: rgba(134,142,150,.2); color: #adb5bd; }
.count-num { color: #ffd43b; font-size: 1.1rem; min-width: 34px; display: inline-block; text-align: center; }
.battle-grid { display: grid; grid-template-columns: minmax(220px, 1fr) minmax(260px, 1.2fr) minmax(220px, 1fr); gap: 10px; }
.battle-side-defense, .battle-side-attack { background: #0e1319; border: 1px solid #232c36; border-radius: 10px; padding: 8px; }
.battle-side-defense { border-top: 3px solid #ff922b; }
.battle-side-attack { border-top: 3px solid #4dabf7; }
.side-title { font-weight: 700; font-size: .9rem; margin-bottom: 6px; }
.side-title.def { color: #ffc078; }
.side-title.atk { color: #a5d8ff; }
.me-badge, .enemy-badge { display: inline-block; border-radius: 4px; padding: 0 5px; font-size: .64rem; line-height: 16px; vertical-align: 1px; }
.me-badge { background: rgba(77,171,247,.22); color: #a5d8ff; border: 1px solid #2f6fa8; }
.enemy-badge { background: rgba(255,146,43,.18); color: #ffc078; border: 1px solid #8a5a25; }
.side-officer { border: 1px solid #2a3540; background: #10161d; border-radius: 8px; padding: 6px 7px; margin-bottom: 6px; }
.pvp-hidden { border-style: dashed; border-color: #6c757d; }
.formation-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
.formation-box { border: 1px solid #2a3540; background: #10161d; border-radius: 8px; padding: 8px 10px; }
.formation-box.formation-def { border-color: #6b4a16; }
.formation-box.formation-atk { border-color: #1d4a63; }
@media (max-width: 720px) { .formation-grid { grid-template-columns: 1fr; } }
.side-officer .skill-mini-list { margin-top: 4px; display: flex; flex-direction: column; gap: 2px; }
.race-line { color: #8fd3f0; font-size: .7rem; line-height: 1.35; margin-top: 2px; }
.skill-mini { font-size: .7rem; line-height: 1.35; padding: 2px 4px; border-left: 2px solid #3c4b5b; background: #0c1218; }
.skill-mini-name { color: #ffd166; margin-right: 3px; }
.wall-card { border: 1px solid #4d3b20; background: rgba(255,146,43,.07); border-radius: 8px; padding: 6px 8px; margin-bottom: 6px; }
.wall-bar { height: 6px; background: #2b2113; border-radius: 4px; overflow: hidden; margin: 4px 0; }
.wall-fill { height: 100%; background: linear-gradient(90deg, #ff922b, #ffd43b); }
.bf-unit { border: 1px solid #26303b; border-radius: 8px; padding: 5px 7px; margin-bottom: 6px; background: #151b22; }
.bf-unit.atk { border-left: 3px solid #4dabf7; }
.bf-unit.def { border-left: 3px solid #ff922b; }
.bf-unit.dead { opacity: .42; filter: grayscale(1); border-color: #5c1f1f; }
.bf-unit.dead .pos-marker { background: #ff6b6b; }
.pos-track { position: relative; height: 8px; background: #0b1015; border-radius: 5px; margin: 5px 0 3px; border: 1px solid #202a34; }
.pos-marker { position: absolute; top: 50%; width: 7px; height: 7px; margin-left: -3.5px; transform: translateY(-50%); border-radius: 50%; box-shadow: 0 0 6px currentColor; }
.pos-marker.atk { color: #4dabf7; background: #4dabf7; }
.pos-marker.def { color: #ff922b; background: #ff922b; }
.battle-center { background: #0b1015; border: 1px solid #232c36; border-radius: 10px; padding: 8px; min-height: 260px; }
.distance-head { text-align: center; color: #9aa4b2; font-size: .8rem; }
.distance-board { position: relative; height: 128px; margin: 6px 4px 8px; border-top: 1px dashed #2a3441; border-bottom: 1px dashed #2a3441; }
.distance-line { position: absolute; left: 0; right: 0; top: 50%; border-top: 1px solid #33404f; }
.distance-label { position: absolute; left: 0; top: 50%; transform: translateY(-50%); font-size: .68rem; color: #6c757d; }
.distance-label.end { left: auto; right: 0; }
.chip { position: absolute; transform: translate(-50%, -50%); border-radius: 999px; padding: 1px 5px; font-size: .62rem; white-space: nowrap; }
.chip.atk { background: rgba(77,171,247,.2); color: #a5d8ff; border: 1px solid #2f6fa8; }
.chip.def { background: rgba(255,146,43,.2); color: #ffc078; border: 1px solid #8a5a25; }
.center-summary { display: flex; justify-content: space-around; font-size: .82rem; margin: 4px 0 8px; }
.battle-map { position: relative; margin: 6px 4px 8px; }
.map-axis { display: flex; align-items: center; gap: 6px; font-size: .64rem; color: #7f8c9b; }
.map-axis-line { flex: 1; height: 1px; border-top: 1px dashed #3a4654; }
.map-end { white-space: nowrap; }
.map-end.right { color: #ffc078; }
.map-group { margin-top: 5px; }
.map-group-title { font-size: .66rem; color: #7f8c9b; margin-bottom: 2px; }
.map-group-title.def { color: #b98a52; }
.map-group-title.atk { color: #5d9bc9; }
.map-lane { display: flex; align-items: center; gap: 3px; height: 21px; }
.map-lane.dead { opacity: .35; filter: grayscale(1); }
.map-lane-name { width: 44px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: .65rem; color: #aebdcc; }
.map-lane-track { position: relative; flex: 1; height: 15px; border-bottom: 1px dotted #26313d; }
.map-chip { position: absolute; top: 50%; transform: translate(-50%, -50%); border-radius: 999px; padding: 0 4px; font-size: .6rem; line-height: 15px; white-space: nowrap; z-index: 2; }
.map-chip.def { background: rgba(255,146,43,.18); color: #ffc078; border: 1px solid #8a5a25; }
.map-chip.atk { background: rgba(77,171,247,.18); color: #a5d8ff; border: 1px solid #2f6fa8; }
.map-chip.dead { background: rgba(150,60,60,.2); color: #ff8787; border-color: #7a3030; }

/* 进攻方从右侧推进：行内容镜像，名称靠右、坐标靠左 */
.map-group.atk .map-lane { flex-direction: row-reverse; }
.map-group.atk .map-group-title { text-align: right; }
.map-group.atk .map-lane-name { text-align: right; }
.map-group.atk .map-pos { text-align: left; }
.strength-track { height: 6px; background: #0b1015; border-radius: 4px; overflow: hidden; margin: 5px 0 3px; border: 1px solid #202a34; }
.strength-fill { height: 100%; border-radius: 4px; transition: width .3s ease; }
.strength-fill.def { background: linear-gradient(90deg, #c47b1a, #ffd166); }
.strength-fill.atk { background: linear-gradient(90deg, #2f6fa8, #6ea8fe); }
.map-pos { width: 26px; text-align: right; font-size: .62rem; color: #7f8c9b; }
.map-engagement { position: absolute; top: 18px; bottom: 2px; border-left: 1px dashed #ffd166; pointer-events: none; z-index: 1; }
.map-engagement span { position: absolute; top: 0; left: 2px; transform: translateY(-100%); padding: 0 3px; border-radius: 3px; background: #2b2411; color: #ffd166; font-size: .6rem; white-space: nowrap; }
.live-feed { background: #0e1319; border-top: 1px solid #232c36; padding-top: 6px; max-height: 180px; overflow: auto; }
.feed-line { font-size: .78rem; margin: 2px 0; color: #b9c3ce; }
.command-panel { background: #101821; border: 1px solid #2b4056; border-radius: 10px; padding: 8px 10px; margin-top: 10px; }
.command-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(330px, 1fr)); gap: 5px 12px; margin-top: 6px; }
.command-row { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; border-bottom: 1px dashed #24303d; padding: 3px 0; }
.command-name { min-width: 122px; font-size: .82rem; font-weight: 600; }
.analysis-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.mvp-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin-bottom: 10px; }
.mvp-card { background: #0e1319; border: 1px solid #26303b; border-radius: 10px; padding: 12px; position: relative; overflow: hidden; }
.mvp-card::before { content: ''; position: absolute; inset: 0 auto 0 0; width: 3px; }
.mvp-atk::before { background: #6ea8fe; }
.mvp-def::before { background: #f0ad4e; }
.mvp-title { font-size: .78rem; letter-spacing: .06em; color: #93a1b1; text-transform: uppercase; }
.mvp-name { display: flex; align-items: center; gap: 8px; font-size: 1.08rem; font-weight: 700; margin: 8px 0 2px; }
.mvp-damage { font-size: 1.7rem; font-weight: 800; color: #ffd166; line-height: 1.15; }
.mvp-damage span { font-size: .8rem; color: #93a1b1; font-weight: 500; margin-left: 2px; }
.mvp-sub { display: flex; flex-wrap: wrap; gap: 4px 12px; font-size: .78rem; color: #9fb0c2; margin-top: 4px; }
.damage-list { display: flex; flex-direction: column; gap: 6px; }
.damage-row { display: flex; align-items: center; gap: 6px; font-size: .82rem; }
.damage-name { min-width: 90px; font-weight: 600; }
.damage-bar { flex: 1; height: 8px; background: #1b232d; border-radius: 99px; overflow: hidden; }
.damage-fill { height: 100%; border-radius: 99px; }
.damage-fill.atk { background: linear-gradient(90deg, #3d7ff0, #6ea8fe); }
.damage-fill.def { background: linear-gradient(90deg, #c47b1a, #f0ad4e); }
.damage-val { width: 72px; text-align: right; color: #ffd166; font-weight: 700; }
.damage-share { width: 38px; text-align: right; color: #8fa2b6; font-size: .76rem; }
.key-round-list { display: flex; flex-direction: column; gap: 8px; }
.key-round { background: #121922; border: 1px solid #26303b; border-radius: 8px; padding: 8px 10px; }
.key-round-head { display: flex; align-items: center; gap: 8px; font-size: .86rem; }
.key-round-event { font-size: .76rem; color: #aab8c6; margin-top: 3px; padding-left: 8px; border-left: 2px solid #33404e; }
.tank-row { flex-wrap: wrap; }
.tank-detail { flex-basis: 100%; padding-left: 28px; margin-top: -2px; font-size: .74rem; color: #8fa2b6; }
.analysis-card { background: #0e1319; border: 1px solid #26303b; border-radius: 10px; padding: 10px; }
.analysis-row { display: flex; justify-content: space-between; gap: 8px; font-size: .84rem; padding: 3px 0; border-bottom: 1px dashed #202a34; }
.analysis-note { font-size: .82rem; color: #c3ccd6; margin: 3px 0; }
.mini-unit { border: 1px solid #26303b; border-radius: 8px; padding: 6px 8px; display: flex; align-items: center; flex-wrap: wrap; gap: 4px; height: 100%; }
.mini-unit.dead { opacity: .45; filter: grayscale(1); }
.unit-hover { position: absolute; right: 26px; bottom: 26px; width: 270px; background: #0b1015; border: 1px solid #4dabf7; border-radius: 8px; padding: 8px 10px; z-index: 80; box-shadow: 0 6px 24px rgba(0,0,0,.5); }
@media (max-width: 900px) { .battle-grid { grid-template-columns: 1fr; } .battle-center { order: -1; } .analysis-grid, .mvp-grid { grid-template-columns: 1fr; } .live-panel { padding: 10px; } }
</style>
