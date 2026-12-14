<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import {
 buildingApi, cityApi, itemApi,
 type BuildableInfo, type BuildingInfo, type CityDetail, type Cost, type ItemInfo,
 officerApi, type AcademyView, type StaffView, type OfficerInfo,
 tradeApi, type TradeView, type TradeOrder,
 hospitalApi, type HospitalView,
 leaderboardApi, type LivePower,
 guardApi, type GuardView
} from '@/api/game'
import { useCityStore } from '@/stores/city'
import { useRaceStore } from '@/stores/race'
import RacePicker from '@/components/RacePicker.vue'
import RaceBonusHint from '@/components/RaceBonusHint.vue'
import AccelDialog from '@/components/AccelDialog.vue'
import GameIcon from '@/components/GameIcon.vue'
import GameNumber from '@/components/GameNumber.vue'
import { compactNumber, fullNumber } from '@/utils/number'
import { connectWs } from '@/ws/socket'
import SkillTip from '@/components/SkillTip.vue'

// 26-前端设计：城市内政单页（04-建筑体系）。
// 地块分区（自由 36 / 经济 / 城防）格子化 + 建造/升级二次确认（资源不足标红禁点）
// + 市政中心（税率/市长）与生产建筑（工作人口）弹窗 + 悬浮建筑描述。
const store = useCityStore()
const raceStore = useRaceStore()
const accel = ref<{ targetType: string; targetId: number; label: string; finishAt: number } | null>(null)

function openAccel(targetType: string, targetId: number, label: string, finishAt?: number) {
 if (!finishAt) return
 accel.value = { targetType, targetId, label, finishAt }
}

async function onAccelApplied(message: string, finished = false) {
 if (finished) accel.value = null
 await load()
}
const detail = ref<CityDetail | null>(null)
// 防御部署：按战斗类型（1 侦查 / 2 掠夺 / 3 征服）设置防御阵法与参战部队
const guard = ref<GuardView | null>(null)
const guardFor = ref<number | null>(null)
const guardTab = ref(1)
const guardBusy = ref(false)
const guardMsg = ref('')
const guardEdits = ref<Record<number, { formationId: number; units: Record<number, number> }>>({
 1: { formationId: 0, units: {} },
 2: { formationId: 0, units: {} },
 3: { formationId: 0, units: {} }
})
function guardEdit(type: number) {
 if (!guardEdits.value[type]) guardEdits.value[type] = { formationId: 0, units: {} }
 return guardEdits.value[type]
}
function guardName(type: number) {
 return ({ 1: '侦查', 2: '掠夺', 3: '征服' } as Record<number, string>)[type] ?? String(type)
}
function onGuardUnitToggle(type: number, max: number, e: Event) {
 const on = (e.target as HTMLInputElement).checked
 const ed = guardEdit(guardTab.value)
 if (on) ed.units[type] = ed.units[type] && ed.units[type] > 0 ? Math.min(ed.units[type], max) : max
 else delete ed.units[type]
}
async function loadGuard() {
 if (!store.currentCityId) return
 try {
 guard.value = await guardApi.view(store.currentCityId)
 guardFor.value = store.currentCityId
 const next: Record<number, { formationId: number; units: Record<number, number> }> = {
 1: { formationId: 0, units: {} }, 2: { formationId: 0, units: {} }, 3: { formationId: 0, units: {} }
 }
 for (const p of guard.value.plans) {
 const units: Record<number, number> = {}
 for (const u of p.units) units[u.type] = u.count
 next[p.battleType] = { formationId: p.formationId, units }
 }
 guardEdits.value = next
 } catch { /* 城市没有防御部署接口时静默 */ }
}
async function saveGuard() {
 if (!store.currentCityId) return
 guardBusy.value = true
 guardMsg.value = ''
 try {
 const ed = guardEdit(guardTab.value)
 const units: Record<number, number> = {}
 for (const [k, v] of Object.entries(ed.units)) {
 const n = Number(v)
 if (n > 0) units[Number(k)] = Math.floor(n)
 }
 await guardApi.save(store.currentCityId, guardTab.value, ed.formationId || 0, units)
 guardMsg.value = `${guardName(guardTab.value)}防御部署已保存`
 await loadGuard()
 } catch (e: any) {
 guardMsg.value = e?.message ?? '保存失败'
 } finally {
 guardBusy.value = false
 }
}
const power = ref<{ live: LivePower; rank: number | null; power: number | null } | null>(null)
const powerErr = ref('')
const loading = ref(true)
const acting = ref(false)
const error = ref('')
const now = ref(Date.now())

let timer: number | undefined
let clock: number | undefined

// 弹窗状态
const buildZone = ref<'free' | 'res' | 'wall' | null>(null)
const selected = ref<BuildingInfo | null>(null)
const hospital = ref<HospitalView | null>(null)
const hospitalErr = ref('')
const hospitalMsg = ref('')
const hospitalBusy = ref(false)
const townhallOpen = ref(false)
// 市政 3→4 种族门禁：点击升级时先选族，选完自动继续升级
const raceUpgradeOpen = ref(false)
const raceUpgradeBusy = ref(false)
const pendingUpgrade = ref(false)
const confirmBox = ref<{ title: string; text: string; cost?: Cost; run: () => Promise<void> } | null>(null)
const storePct = ref({ food: 25, stone: 25, oil: 25, rare: 25 })
const storageDirty = ref(false)
const storageBusy = ref(false)
const storageMsg = ref('')
const storageSum = computed(() => storePct.value.food + storePct.value.stone + storePct.value.oil + storePct.value.rare)
const storageFields = [
 { key: 'food' as const, name: '粮食' },
 { key: 'stone' as const, name: '矿产' },
 { key: 'oil' as const, name: '石油' },
 { key: 'rare' as const, name: '稀土' }
]
watch(() => store.currentCityId, () => { storageDirty.value = false; storageMsg.value = '' })
const taxSel = ref(5)

// ---- 资源交易中心（设计文档第四章 1） ----
const trade = ref<TradeView | null>(null)
const tradeErr = ref('')
const tradeMsg = ref('')
const tradeActing = ref(false)
const tradeTab = ref<'sell' | 'buy' | 'jewel' | 'orders'>('sell')
const tradeQty = ref<Record<number, number>>({ 1: 1000, 2: 1000, 3: 1000, 4: 1000 })
const jewelQty = ref<Record<number, number>>({})

function tradeResourceKey(type: number) {
 return ({ 1: 'food', 2: 'stone', 3: 'oil', 4: 'rare' } as Record<number, string>)[type]
}

async function loadTrade() {
 if (!store.currentCityId) return
 tradeErr.value = ''
 try {
 trade.value = await tradeApi.view(store.currentCityId)
 for (const j of trade.value.jewels) {
 if (jewelQty.value[j.type] == null) jewelQty.value[j.type] = 1
 }
 } catch (e: any) {
 tradeErr.value = e?.message ?? '交易中心加载失败'
 }
}

let tradePoll: number | undefined
function stopTradePoll() {
 if (tradePoll !== undefined) {
  window.clearInterval(tradePoll)
  tradePoll = undefined
 }
}
function startTradePoll() {
 stopTradePoll()
 tradePoll = window.setInterval(() => {
  if (selected.value?.type === 15 && !tradeActing.value) loadTrade()
 }, 5000)
}
watch(selected, (b) => {
 if (b?.type === 15) startTradePoll()
 else stopTradePoll()
})
onUnmounted(stopTradePoll)

function resourceQtyValid(q: number | undefined) {
 return !!q && q > 0
}

function sellDisabled(r: { amount: number; type: number }) {
 return tradeActing.value || !trade.value || trade.value.used >= trade.value.slots
 || !resourceQtyValid(tradeQty.value[r.type]) || r.amount < tradeQty.value[r.type]
}

function buyDisabled(r: { type: number }) {
 const q = tradeQty.value[r.type]
 return tradeActing.value || !trade.value || trade.value.used >= trade.value.slots
 || !resourceQtyValid(q) || trade.value.gold < (r as any).price * q / 1000
}

function jewelDisabled(j: { type: number; count: number }) {
 const q = jewelQty.value[j.type]
 return tradeActing.value || !trade.value || trade.value.used >= trade.value.slots
 || !q || q < 1 || q > 10 || j.count < q
}

async function submitResourceTrade(side: 'BUY' | 'SELL', type: number) {
 if (!trade.value || tradeActing.value) return
 tradeActing.value = true
 tradeMsg.value = ''
 tradeErr.value = ''
 try {
 trade.value = await tradeApi.create(store.currentCityId, {
 side, resource: tradeResourceKey(type), quantity: tradeQty.value[type]
 })
 tradeMsg.value = side === 'SELL'
 ? '卖单已挂出；送达后黄金入城（已扣 5% 手续费）。'
 : '买单已挂出；送达后资源入库。'
 await load()
 } catch (e: any) {
 tradeErr.value = e?.message ?? '下单失败'
 } finally {
 tradeActing.value = false
 }
}

async function submitJewelTrade(j: { type: number }) {
 if (!trade.value || tradeActing.value) return
 const q = jewelQty.value[j.type]
 tradeActing.value = true
 tradeMsg.value = ''
 tradeErr.value = ''
 try {
 trade.value = await tradeApi.create(store.currentCityId, {
 side: 'JEWEL_SELL', jewelType: j.type, quantity: q
 })
 tradeMsg.value = '珠宝卖单已挂出；送达后黄金入城（已扣 5% 手续费）。'
 await load()
 } catch (e: any) {
 tradeErr.value = e?.message ?? '下单失败'
 } finally {
 tradeActing.value = false
 }
}

async function cancelTradeOrder(o: TradeOrder) {
 if (tradeActing.value) return
 tradeActing.value = true
 tradeErr.value = ''
 try {
 trade.value = await tradeApi.cancel(o.id)
 tradeMsg.value = '已撤单，支付已全额返还。'
 await load()
 } catch (e: any) {
 tradeErr.value = e?.message ?? '撤单失败'
 } finally {
 tradeActing.value = false
 }
}

function orderRemain(o: TradeOrder) {
 if (!o.deliverAt) return '排队中'
 const left = Math.max(0, Math.ceil((o.deliverAt - Date.now()) / 1000))
 return left > 0 ? `${left}s 后送达` : '即将送达'
}

// ---- 军官系统（07）：军校推荐位 / 参谋部 / 市长 ----
const academyOpen = ref(false)
const staffOpen = ref(false)
const academy = ref<AcademyView | null>(null)
const staff = ref<StaffView | null>(null)

function fmtBusyTime(ms?: number) {
  if (!ms) return ''
  const d = new Date(ms)
  return `${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}
const academyErr = ref('')
const staffErr = ref('')
const expanded = ref<number | null>(null)

async function openAcademy() {
 academyErr.value = ''
 expanded.value = null
 academyOpen.value = true
 try {
 academy.value = await officerApi.academy(store.currentCityId)
 } catch (e: any) {
 academyErr.value = e?.message ?? '军校尚未建造'
 }
}

/** 军校/参谋部升级（弹窗内直接发起，走建筑升级确认流程） */
function upgradeFacility(type: number) {
 const b = detail.value?.buildings.find(x => x.type === type)
 if (b) askUpgrade(b)
}

async function doRefresh() {
 academyErr.value = ''
 try {
 academy.value = await officerApi.refresh(store.currentCityId)
 } catch (e: any) {
 academyErr.value = e?.message ?? '刷新失败'
 }
}

async function recruit(o: OfficerInfo) {
 academyErr.value = ''
 try {
 await officerApi.recruit(store.currentCityId, o.id)
 academy.value = await officerApi.academy(store.currentCityId)
 } catch (e: any) {
 academyErr.value = e?.message ?? '招募失败'
 }
}

async function openStaff() {
 staffErr.value = ''
 staffOpen.value = true
 itemMsg.value = ''
 await reloadStaff()
 await loadBag() // 军官道具背包（07 §5.2）
}

async function reloadStaff() {
 try {
 staff.value = await officerApi.staff(store.currentCityId)
 } catch (e: any) {
 staffErr.value = e?.message ?? '参谋部尚未建造'
 }
}

async function staffAct(fn: () => Promise<unknown>) {
 staffErr.value = ''
 try {
 await fn()
 await reloadStaff()
 } catch (e: any) {
 staffErr.value = e?.message ?? '操作失败'
 }
}

const mayorOfficer = computed(() =>
 staff.value?.officers.find(o => o.mayor) ?? null)

function editNickname(o: OfficerInfo) {
 const nick = window.prompt('给军官取个外号（仅自己可见，最多 8 字）：', o.nickname ?? '')
 if (nick === null) return
 staffAct(async () => { await officerApi.setNickname(o.id, nick) })
}

// ---- 军官养成（07 §5.1/§5.2/§5.3）：道具培养 + 技能栏 + 加成说明 ----
const SKILL_POOL = [
 '势如破竹', '固若金汤', '要塞齐射', '军魂不灭',
 '制空', '锋线突击', '舰阵',
 '一击致命', '连战', '闪转腾挪',
 '还击', '明察秋毫'
]
const ITEM_NAMES: Record<number, string> = {
 1: '将星令', 2: '兵书残卷', 3: '破格令', 4: '悟道卷', 5: '演武卷', 6: '战功簿', 7: '真传卷'
}
const itemBag = ref<ItemInfo[]>([])
const itemMsg = ref('')
const zhenchuanPick = ref<number | null>(null)
const skillSwapBusy = ref(false)

async function loadBag() {
 try {
 itemBag.value = (await itemApi.my()).filter(i => i.category === '军官道具')
 } catch { /* 背包接口失败不阻塞 */ }
}

function itemCount(type: number) {
 return itemBag.value.find(i => i.type === type)?.count ?? 0
}

async function useItemOn(o: OfficerInfo, itemType: number, attr?: string, skillId?: number) {
 itemMsg.value = ''
 try {
 const res = await officerApi.useItem(o.id, itemType, attr, skillId)
 itemMsg.value = res.message
 await Promise.all([reloadStaff(), loadBag()])
 } catch (e: any) {
 itemMsg.value = e?.message ?? '使用失败'
 }
}

async function swapSkill(o: OfficerInfo) {
 if (skillSwapBusy.value) return
 if (!window.confirm('换技能会随机消耗当前 1 个技能（连同等级），并从尚未掌握的技能中随机获得 1 个 1 级技能；不消耗道具，结果不可撤销。确定更换？')) return
 skillSwapBusy.value = true
 itemMsg.value = ''
 try {
 const res = await officerApi.swapSkill(o.id)
 itemMsg.value = res.message
 await reloadStaff()
 } catch (e: any) {
 itemMsg.value = e?.message ?? '换技能失败'
 } finally {
 skillSwapBusy.value = false
 }
}

const resMeta = [
 { key: 'food', icon: 1, name: '粮食' },
 { key: 'stone', icon: 2, name: '矿石' },
 { key: 'oil', icon: 3, name: '石油' },
 { key: 'rare', icon: 4, name: '稀土' },
 { key: 'gold', icon: 5, name: '黄金' }
] as const

/** 产速明细（常显多行）：产出 = 基础 × 市长 × 科技；粮食按 人口/城内驻军/野地驻军 拆分 */
interface RateLine { text: string; cls: string }

function rateLines(key: string): RateLine[] {
 const d = detail.value as any
 if (!d?.ratesDetail) return []
 const rd = d.ratesDetail
 const lines: RateLine[] = []
 const wild = rd.wild?.[key] ?? 0
 const atCap = !!rd.atCap?.[key]
 if (key === 'gold') {
 if (atCap) lines.push({ text: '黄金已达存储上限，税收暂停', cls: 'rl-cap' })
 if (rd.officerGold > 0) lines.push({ text: `军官工资 -${rd.officerGold}/h`, cls: 'rl-out' })
 if (lines.length && rd.officerGold >= d.rates.gold) lines.push({ text: `净 ${d.rates.gold - rd.officerGold}/h`, cls: 'rl-out' })
 return lines
 }
 const base = rd.base[key] ?? 0
 const tech = rd.tech[key] ?? 0
 const parts: string[] = []
 if (base > 0) parts.push(`基础 ${base}`)
 if (rd.mayorFactor > 1) parts.push(`市长×${rd.mayorFactor.toFixed(2)}`)
 if ((rd.raceFactor ?? 1) > 1) parts.push(`种族×${Number(rd.raceFactor).toFixed(2)}`)
 if (tech > 0) parts.push(`科技×${(1 + tech / 100).toFixed(2)}`)
 if (wild > 0) parts.push(`野地×${(1 + wild / 100).toFixed(2)}`)
 const bonus = parts.length ? `（${parts.join(' ')}）` : ''
 // 粮食产出用 foodProduce（净消耗另列），其余资源 rates[key] 已是自然产出
 const produce = key === 'food' ? (d.rates.foodProduce ?? d.rates.food) : d.rates[key]
 lines.push({
 text: atCap ? `产出 +0/h（已达存储上限）${bonus}` : `产出 +${produce}/h${bonus}`,
 cls: atCap ? 'rl-cap' : 'rl-in'
 })
 if (key === 'food') {
 if (rd.popFood > 0) lines.push({ text: `人口（×0.5） -${rd.popFood}/h`, cls: 'rl-out' })
 if (rd.cityGarrisonFood > 0) {
 lines.push({ text: `城内驻军（已建成） -${rd.cityGarrisonFood}/h`, cls: 'rl-out' })
 const units = Array.isArray(rd.cityGarrisonUnits) ? rd.cityGarrisonUnits : []
 for (const u of units) {
 if (!u?.count) continue
 lines.push({
 text: `　${u.name} ×${Number(u.count).toLocaleString()} -${Number(u.food).toLocaleString()}/h`,
 cls: 'rl-out'
 })
 }
 }
 const queue = Array.isArray(rd.trainingQueue) ? rd.trainingQueue : []
 if (queue.length) {
 const counts = new Map<string, number>()
 for (const q of queue) {
 counts.set(q.name, (counts.get(q.name) ?? 0) + Number(q.count || 0))
 }
 const text = [...counts.entries()].map(([name, count]) => `${name} ×${count.toLocaleString()}`).join('、')
 lines.push({ text: `训练中 ${text}（未建成，不耗粮）`, cls: 'rl-cap' })
 }
 if (rd.fieldGarrisonFood > 0) {
 lines.push({ text: `野地驻军(×2) -${rd.fieldGarrisonFood}/h（由野地归属城市承担）`, cls: 'rl-out' })
 const units = Array.isArray(rd.fieldGarrisonUnits) ? rd.fieldGarrisonUnits : []
 for (const u of units) {
 if (!u?.count) continue
 lines.push({
 text: `　${u.name} ×${Number(u.count).toLocaleString()} -${Number(u.food).toLocaleString()}/h`,
 cls: 'rl-out'
 })
 }
 }
 lines.push({ text: `合计 ${d.rates.food >= 0 ? '+' : ''}${d.rates.food}/h`, cls: d.rates.food >= 0 ? 'rl-in' : 'rl-out' })
 if (d.resources.food > 0 && d.rates.food < 0) {
 const mins = Math.ceil(d.resources.food / -d.rates.food * 60)
 const eta = mins < 60 ? `${mins} 分钟` : mins < 1440 ? `${(mins / 60).toFixed(1)} 小时` : `${(mins / 1440).toFixed(1)} 天`
 lines.push({ text: `按当前净耗，库存约 ${eta} 后耗尽`, cls: 'rl-out' })
 }
 }
 return lines
}

function isCapped(key: string) {
 return !!(detail.value as any)?.ratesDetail?.atCap?.[key]
}

const RES_LABEL: Record<string, string> = { food: '粮', stone: '矿', oil: '油', rare: '稀' }

/** 建筑卡槽（默认 2 个施工队）：满了不能再建造/升级 */
const slotsFull = computed(() => !!detail.value && detail.value.buildSlots.used >= detail.value.buildSlots.total)
const zoneFull = computed(() => {
  const d = detail.value
  if (!d || !buildZone.value || buildZone.value === 'wall') return false
  const s = buildZone.value === 'free' ? d.slots.free : d.slots.res
  return s.used >= s.total
})

/** 建筑格排序：同类型放一起，同类型内按等级降序 */
function byTypeLevel(a: BuildingInfo, b: BuildingInfo) {
 return a.type - b.type || b.level - a.level
}

const freeBuildings = computed(() =>
 detail.value?.buildings.filter(b => b.kind === 'free').sort(byTypeLevel) ?? [])
const resBuildings = computed(() =>
 detail.value?.buildings.filter(b => b.kind === 'res').sort(byTypeLevel) ?? [])
const wallBuilding = computed(() => detail.value?.buildings.find(b => b.kind === 'wall') ?? null)

/** 建造弹窗排序：可建设的排前面，同级内同类型归组 */
const zoneBuildable = computed(() => {
 const d = detail.value
 if (!d || !buildZone.value) return []
 const list = buildZone.value === 'wall'
 ? d.buildable.filter(b => b.kind === 'wall')
 : d.buildable.filter(b => b.kind === buildZone.value)
 return [...list].sort((a, b) =>
 (b.canBuild ? 1 : 0) - (a.canBuild ? 1 : 0) || a.type - b.type)
})

/** 剩余空地块数：每个分区只渲染 1 个「＋」空格子 + 一条「还剩 N 块」提示 */
function remainingEmpty(kind: 'free' | 'res'): number {
 const d = detail.value
 if (!d) return 0
 const used = kind === 'free' ? d.slots.free.used : d.slots.res.used
 const total = kind === 'free' ? d.slots.free.total : d.slots.res.total
 return Math.max(0, total - used)
}

/** 逐项拆成本并判断存量是否足够（不足 → 红色） */
function costItems(c?: Cost) {
 if (!c || !detail.value) return []
 return (['food', 'stone', 'oil', 'rare'] as const)
 .filter(k => (c[k] ?? 0) > 0)
 .map(k => ({
 key: k, label: RES_LABEL[k], val: c[k],
 ok: detail.value!.resources[k] >= c[k]
 }))
}

function affordable(c?: Cost) {
 return costItems(c).every(i => i.ok)
}

function costText(c?: Cost) {
 if (!c) return ''
 const parts: string[] = []
 if (c.food) parts.push(`粮${c.food}`)
 if (c.stone) parts.push(`矿${c.stone}`)
 if (c.oil) parts.push(`油${c.oil}`)
 if (c.rare) parts.push(`稀${c.rare}`)
 return parts.join(' / ') || '免费'
}

function timeText(sec?: number) {
 if (!sec) return ''
 if (sec < 60) return `${sec}秒`
 const m = Math.floor(sec / 60)
 return `${m}分${sec % 60 ? (sec % 60) + '秒' : ''}`
}

function remaining(finishAt?: number) {
 if (!finishAt) return ''
 const s = Math.max(0, Math.ceil((finishAt - now.value) / 1000))
 const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), ss = s % 60
 return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${String(ss).padStart(2, '0')}`
 : m > 0 ? `${m}:${String(ss).padStart(2, '0')}` : `${ss}s`
}

function sign(n: number) { return n > 0 ? `+${compactNumber(n)}` : compactNumber(n) }
function taxGrowthRate(t: number) {
  const base = 10 + [10, 5, 0, -5, -10, -15][t / 5]
  const d = detail.value
  if (!d || base <= 0 || d.popCap <= 0) return base
  return d.population / d.popCap < 0.8 ? base * 3 : base
}

/** 当前等级效果（前端按公式现算，只显示本级数值） */
function curEffect(b: { type: number; kind: string; level: number; rate?: number; capBase?: number; capPer?: number }): string {
 if (b.type === 2) return `+${compactNumber(80 * b.level * (b.level + 4))} 人口`
 if (b.type === 3) {
 const f = 1 + ((detail.value as any)?.ratesDetail?.storageTech ?? 0) * 0.15
 const base = b.capBase ?? 78000
 return `+${compactNumber(Math.floor(base * b.level * f / 4))} 存储/种`
 }
 if (b.kind === 'res') return `+${b.rate ?? 0}/h`
 return ''
}

/** 升级对比行（当前 → 下一级，按 02/04 章公式现算） */
function cmpRows(b: BuildingInfo): { label: string; cur: string; next: string }[] {
 const rows: { label: string; cur: string; next: string }[] = []
 const L = b.level, N = L + 1
 const fmt = (v: number) => compactNumber(v)
 if (b.kind === 'res') {
 const f = 1 + ((detail.value as any)?.ratesDetail?.storageTech ?? 0) * 0.15
 rows.push({ label: '每小时生产量', cur: fmt(b.fullRate ?? (b.rateBase! + b.ratePer! * (L - 1))), next: fmt(b.nextFullRate ?? (b.rateBase! + b.ratePer! * (N - 1))) })
 rows.push({ label: '工作人口', cur: fmt(b.workerBase! + b.workerPer! * (L - 1)), next: fmt(b.workerBase! + b.workerPer! * (N - 1)) })
 rows.push({ label: '存储容量', cur: fmt(Math.floor((b.capBase! + b.capPer! * (L - 1)) * f)), next: fmt(Math.floor((b.capBase! + b.capPer! * (N - 1)) * f)) })
 } else if (b.type === 2) {
 rows.push({ label: '人口上限', cur: fmt(100 * L * (L + 4)), next: fmt(100 * N * (N + 4)) })
 } else if (b.type === 3) {
 const f = 1 + ((detail.value as any)?.ratesDetail?.storageTech ?? 0) * 0.15
 const base = b.capBase ?? 78000
 rows.push({ label: '存储上限/种', cur: fmt(Math.floor(base * L * f / 4)), next: fmt(Math.floor(base * N * f / 4)) })
 }
 return rows
}

// ---- 动作 ----
function askConfirm(title: string, text: string, cost: Cost | undefined, run: () => Promise<void>) {
 confirmBox.value = { title, text, cost, run }
}

function askBuild(b: BuildableInfo) {
 askConfirm('确认建造',
 `确定建设「${b.name}」（0→1 级）吗？耗时 ${timeText(b.timeSec)}${b.workerNeed ? `；建成后满编需求 ${b.workerNeed} 人，不额外消耗建造人口` : ''}。`,
 b.cost,
 async () => { await buildingApi.build(store.currentCityId, b.type) })
}

function askUpgrade(b: BuildingInfo) {
 askConfirm('确认升级',
 `确定将「${b.name}」升到 ${b.level + 1} 级吗？耗时 ${timeText(b.nextTimeSec)}。`,
 b.nextCost,
 async () => { await buildingApi.upgrade(store.currentCityId, b.id) })
}

function askDowngrade(b: BuildingInfo) {
 askConfirm('确认降级',
 `确定将「${b.name}」从 ${b.level} 级降到 ${b.level - 1} 级吗？降级立即生效，不返还已投入资源；生产建筑会同步释放多余工作人口。`,
 undefined,
 async () => { await buildingApi.downgrade(store.currentCityId, b.id) })
}

function askDemolish(b: BuildingInfo) {
 askConfirm('确认拆除',
 `确定拆除「${b.name}」吗？拆除后该建筑消失，地块立即空出，可以重新建造；已投入资源不返还。`,
 undefined,
 async () => { await buildingApi.downgrade(store.currentCityId, b.id) })
}

function askTownhallUpgrade() {
 const t = detail.value!.townhall
 // 3→4 必须先选族：后端也会兜底拦截，这里提前弹窗让流程连贯
 if (t.level === 3 && raceStore.view && !raceStore.view.selectedId && !pendingUpgrade.value) {
  pendingUpgrade.value = true
  raceUpgradeOpen.value = true
  void raceStore.load()
  return
 }
 pendingUpgrade.value = false
 askConfirm('确认升级',
 `确定将市政中心升到 ${t.level + 1} 级吗？耗时 ${timeText(t.nextTimeSec)}。`,
 t.nextCost,
 async () => { await buildingApi.upgradeTownhall(store.currentCityId) })
}

async function confirmUpgradeRace(raceId: number) {
 if (raceUpgradeBusy.value) return
 raceUpgradeBusy.value = true
 try {
  await raceStore.choose(raceId)
  raceUpgradeOpen.value = false
  window.dispatchEvent(new CustomEvent('ag:race-chosen', { detail: { raceId } }))
 } catch (e: any) {
  error.value = e?.message ?? '种族选择失败'
 } finally {
  raceUpgradeBusy.value = false
 }
}

function onRaceChosen() {
 if (!pendingUpgrade.value) return
 raceUpgradeOpen.value = false
 pendingUpgrade.value = false
 askTownhallUpgrade()
}

function openBuilding(b: BuildingInfo) {
 // 军校 → 推荐列表；参谋部 → 在编军官（07-军官系统）
 if (b.type === 17) { openAcademy(); return }
 if (b.type === 18) { openStaff(); return }
 selected.value = b
 if (b.type === 20) void loadHospital()
 if (b.type === 3) {
  storePct.value = {
   food: detail.value?.storeFoodPct ?? 25,
   stone: detail.value?.storeStonePct ?? 25,
   oil: detail.value?.storeOilPct ?? 25,
   rare: detail.value?.storeRarePct ?? 25
  }
  storageDirty.value = false
  storageMsg.value = ''
 }
 if (b.type === 15) loadTrade()
}

async function loadHospital() {
 if (!store.currentCityId) return
 hospitalErr.value = ''
 try {
  hospital.value = await hospitalApi.view(store.currentCityId)
 } catch (e: any) {
  hospital.value = null
  hospitalErr.value = e?.message ?? '医院数据加载失败'
 }
}

async function healAll() {
 if (!store.currentCityId || hospitalBusy.value || !hospital.value?.canHeal) return
 hospitalBusy.value = true
 hospitalErr.value = ''
 hospitalMsg.value = ''
 try {
  const r = await hospitalApi.healAll(store.currentCityId)
  hospitalMsg.value = `已治疗 ${Object.values(r.healed).reduce((a, b) => a + b, 0).toLocaleString()} 兵，消耗黄金 ${r.gold.toLocaleString()}`
  await load()
  await loadHospital()
 } catch (e: any) {
  hospitalErr.value = e?.message ?? '治疗失败'
 } finally {
  hospitalBusy.value = false
 }
}

async function saveStorageRatio() {
 if (storageSum.value !== 100 || storageBusy.value) return
 storageBusy.value = true
 storageMsg.value = ''
 try {
 await buildingApi.storageRatio(store.currentCityId, storePct.value.food, storePct.value.stone,
 storePct.value.oil, storePct.value.rare)
 storageDirty.value = false
 storageMsg.value = '存储配比已保存'
 await load()
 } catch (e: any) {
 storageMsg.value = e?.message ?? '保存失败'
 } finally {
 storageBusy.value = false
 }
}

async function applyTax() {
 await act(async () => {
 await cityApi.setTax(store.currentCityId, taxSel.value)
 townhallOpen.value = false
 })
}

function openTownhall() {
 taxSel.value = detail.value?.taxRate ?? 5
 townhallOpen.value = true
 reloadStaff() // 市长信息
}

async function loadPower() {
 try {
 power.value = await leaderboardApi.me()
 powerErr.value = ''
 } catch (e: any) {
 powerErr.value = e?.message ?? '战力加载失败'
 }
}

async function load() {
 try {
 if (!store.currentCityId && store.cities.length) store.switchCity(store.cities[0].id)
 if (store.currentCityId) detail.value = await cityApi.detail(store.currentCityId)
 if (detail.value && !storageDirty.value) {
 storePct.value = { food: detail.value.storeFoodPct, stone: detail.value.storeStonePct, oil: detail.value.storeOilPct, rare: detail.value.storeRarePct }
 }
 if (store.currentCityId && guardFor.value !== store.currentCityId) void loadGuard()
 if (selected.value?.type === 15) await loadTrade()
 await loadPower()
 error.value = ''
 } catch (e: any) {
 error.value = e?.message ?? '加载失败'
 } finally {
 loading.value = false
 }
}

async function act(fn: () => Promise<void>) {
 if (acting.value) return
 acting.value = true
 try {
 await fn()
 await load()
 } catch (e: any) {
 // 报错：关闭全部弹窗，错误提示置顶可见
 confirmBox.value = null
 buildZone.value = null
 selected.value = null
 townhallOpen.value = false
 error.value = e?.message ?? '操作失败'
 } finally {
 acting.value = false
 }
}

function runConfirm() {
 const box = confirmBox.value
 if (!box) return
 // 确认后立即收起确认框及其父弹窗；不要等接口和整页刷新完成，否则会像没关掉。
 confirmBox.value = null
 buildZone.value = null
 selected.value = null
 townhallOpen.value = false
 academyOpen.value = false
 staffOpen.value = false
 act(async () => {
 await box.run()
 })
}

onMounted(async () => {
 connectWs()
 window.addEventListener('ag:race-chosen', onRaceChosen)
 if (!raceStore.view) void raceStore.load()
 await store.refresh()
 await load()
 timer = window.setInterval(load, 5000)
 clock = window.setInterval(() => { now.value = Date.now() }, 1000)
})
onUnmounted(() => {
 window.removeEventListener('ag:race-chosen', onRaceChosen)
 clearInterval(timer); clearInterval(clock)
})
</script>

<template>
 <div v-if="loading" class="text-center mt-4">加载中…</div>
 <div v-else-if="detail" class="city-page">
 <div v-if="error" class="alert alert-danger py-1 small my-1">{{ error }}</div>

 <!-- 顶栏：纯文字信息条，不使用徽章/按钮盒子 -->
 <div class="city-meta mb-2">
 <span class="meta-item"><span class="meta-label">坐标</span><b>({{ detail.tileX }}, {{ detail.tileY }})</b></span>
 <button class="meta-item meta-link" @click="openTownhall">
 <span class="meta-label">市政中心</span><b>{{ detail.townhall.level }} 级</b>
 <span v-if="detail.townhall.upgradingTo" class="meta-warn">→{{ detail.townhall.upgradingTo }} {{ remaining(detail.townhall.finishAt) }}</span>
 </button>
 <span class="meta-item"><span class="meta-label">税率</span><b>{{ detail.taxRate }}%</b></span>
 <span class="meta-item" :class="{ 'meta-warn': slotsFull }"
 :title="`同时施工的建筑数量上限：基础 ${detail.buildSlots.base ?? 5}${detail.buildSlots.boost ? ` + 扩编令 ${detail.buildSlots.boost}` : ''}；建造与升级共用施工队`">
 <span class="meta-label">施工队</span><b>{{ detail.buildSlots.used }}/{{ detail.buildSlots.total }}</b>
 <span v-if="detail.buildSlots.boost" class="meta-boost">{{ detail.buildSlots.base ?? 5 }}+{{ detail.buildSlots.boost }} · {{ remaining(detail.buildSlots.boostUntil ?? undefined) }}</span>
 <span v-if="slotsFull">已满</span>
 </span>
 <span v-if="detail.wallBroken" class="meta-item meta-danger">城墙破损 60%</span>
 </div>

 <!-- 资源/人口大卡 -->
 <div class="res-cards mb-3">
 <div v-for="r in resMeta" :key="r.key" class="res-card">
 <div class="rc-icon"><GameIcon kind="resources" :id="r.icon" :size="34" /></div>
 <div class="rc-main">
 <div class="rc-head">
 <div class="rc-name">{{ r.name }}</div>
 <span class="badge rc-badge"
 :class="detail.rates[r.key] > 0 ? 'text-bg-success' : detail.rates[r.key] < 0 ? 'text-bg-danger' : 'text-bg-secondary'"
 :title="`${fullNumber(detail.rates[r.key])}/h${isCapped(r.key) ? (r.key === 'food' ? '\n已达存储上限，产出优先抵扣消耗' : '\n已达存储上限，自然产出暂停') : ''}`">
 <template v-if="r.key === 'food'">净 {{ sign(detail.rates.food) }}/h</template>
 <template v-else>{{ sign(detail.rates[r.key]) }}/h</template>
 </span>
 </div>
 <div class="rc-amount"><GameNumber :value="detail.resources[r.key]" /></div>
 <div class="rc-cap">/ <GameNumber :value="detail.caps[r.key]" />
 <span v-if="isCapped(r.key)" class="text-warning">· 已满</span>
 </div>
 </div>
 <!-- 悬浮明细框：产出/消耗拆分（人口/城内驻军/野地驻军/军官工资） -->
 <div v-if="rateLines(r.key).length" class="rc-pop">
 <div class="rc-pop-title">{{ r.name }} · 每小时</div>
 <div v-for="(l, i) in rateLines(r.key)" :key="i" :class="l.cls">{{ l.text }}</div>
 </div>

 </div>
 </div>

 <div class="res-tail mb-3">
 <div class="res-card population-card">
 <div class="rc-icon"><GameIcon kind="resources" :id="6" :size="34" /></div>
 <div class="rc-main">
 <div class="rc-head">
 <div class="rc-name">人口</div>
 <span class="badge rc-badge text-bg-success">{{ sign(Math.floor(detail.popCap * detail.popGrowthPct / 100)) }}/h</span>
 </div>
 <div class="rc-amount"><GameNumber :value="detail.population" /><span class="rc-cap"> / <GameNumber :value="detail.popCap" /></span></div>
 <div class="rc-cap" :class="detail.idlePop < 0 ? 'text-danger' : ''">
 工作 {{ compactNumber(detail.workingPop) }} · 空闲 {{ compactNumber(detail.idlePop) }}
 <span v-if="detail.idlePop < 0">（人口不足，产率自动下降）</span>
 </div>
 </div>
 </div>
 <div class="power-strip">
 <div class="power-main">
 <span class="power-label">战斗力</span>
 <b class="power-value">{{ compactNumber(power?.live.power ?? 0) }}</b>
 <span class="power-rank">全区第 {{ power?.rank ?? '—' }} 名</span>
 </div>
 <div class="power-parts">
 <span>兵力 <b>{{ compactNumber(power?.live.army ?? 0) }}</b></span>
 <span>科技 <b>{{ compactNumber(power?.live.tech ?? 0) }}</b></span>
 <span>城防 <b>{{ compactNumber(power?.live.defense ?? 0) }}</b></span>
 <span>军官 <b>{{ compactNumber(power?.live.officer ?? 0) }}</b></span>
 <span>阵法 <b>{{ compactNumber(power?.live.formation ?? 0) }}</b></span>
 </div>
 <span v-if="powerErr" class="power-error">{{ powerErr }}</span>
 <button class="btn btn-sm btn-outline-info power-link" @click="$router.push('/leaderboard')">全区排行 →</button>
 </div>
 </div>

 <!-- 地块分区：自由地块（含城墙）一行、经济地块一行 -->
 <div class="card mb-2 zone-card">
 <div class="card-header py-1 d-flex align-items-center">
 <strong>自由地块</strong>
 <span class="text-muted small ms-1">{{ detail.slots.free.used }}/{{ detail.slots.free.total }}（含城墙）</span>
 <button class="btn btn-sm btn-primary ms-auto py-0"
 :disabled="detail.slots.free.used >= detail.slots.free.total || slotsFull"
 :title="slotsFull ? '施工队已满，等待完工' : (detail.slots.free.used >= detail.slots.free.total ? '自由地块已满' : '')"
 @click="buildZone = 'free'">＋ 建造</button>
 </div>
 <div class="card-body p-2 zone-body">
 <div v-if="wallBuilding" class="b-tile" :title="wallBuilding.desc" @click="openBuilding(wallBuilding)">
 <div class="big"><GameIcon kind="buildings" :id="8" :size="44" /></div>
 <div class="nm">城墙</div>
 <div class="lv">Lv{{ wallBuilding.level }}</div>
 <div v-if="wallBuilding.upgradingTo" class="up">→{{ wallBuilding.upgradingTo }} {{ remaining(wallBuilding.finishAt) }}
 <button class="btn btn-sm btn-outline-info action-btn accel-mini" @click.stop="openAccel('building', wallBuilding.id, '城墙升级', wallBuilding.finishAt)">加速</button>
 </div>
 <div v-else-if="detail.wallBroken" class="up text-danger">破损 60%</div>
 </div>
 <div v-else class="b-tile empty" title="建造城墙（不占自由地块数）" @click="buildZone = 'wall'">
 <div class="big">＋</div>
 <div class="nm text-muted">城墙</div>
 </div>
 <div v-for="b in freeBuildings" :key="b.id" class="b-tile" :title="b.desc"
 @click="openBuilding(b)">
 <div class="big"><GameIcon kind="buildings" :id="b.type" :size="44" /></div>
 <div class="nm">{{ b.name }}</div>
 <div class="lv">Lv{{ b.level }}<span v-if="curEffect(b)" class="fx">{{ curEffect(b) }}</span></div>
 <div v-if="b.upgradingTo" class="up">→{{ b.upgradingTo }} {{ remaining(b.finishAt) }}
 <button class="btn btn-sm btn-outline-info action-btn accel-mini" @click.stop="openAccel('building', b.id, `${b.name} 升级`, b.finishAt)">加速</button>
 </div>
 </div>
 <div v-if="remainingEmpty('free') > 0" class="b-tile empty" @click="buildZone = 'free'">
 <div class="big">＋</div>
 </div>
 <div v-if="remainingEmpty('free') > 0" class="more-empty" @click="buildZone = 'free'">
 还剩 {{ remainingEmpty('free') }} 块空地块，点击建造
 </div>
 </div>
 <div class="card-footer py-1 small text-muted">
 市政中心升级前置：城墙 ≥ ⌊N/2⌋ · 生产建筑 N 座 N−1 级 · 住宅 N 座 N 级；资源地块随城市等级解锁（1 级 12 块，每级 +4）
 </div>
 </div>

 <div class="card zone-card">
 <div class="card-header py-1 d-flex align-items-center">
 <strong>经济地块</strong>
 <span class="text-muted small ms-1">{{ detail.slots.res.used }}/{{ detail.slots.res.total }}</span>
 <button class="btn btn-sm btn-primary ms-auto py-0"
 :disabled="detail.slots.res.used >= detail.slots.res.total || slotsFull"
 :title="slotsFull ? '施工队已满，等待完工' : (detail.slots.res.used >= detail.slots.res.total ? '经济地块已满' : '')"
 @click="buildZone = 'res'">＋ 建造</button>
 </div>
 <div class="card-body p-2 zone-body">
 <div v-for="b in resBuildings" :key="b.id" class="b-tile" :title="b.desc"
 @click="openBuilding(b)">
 <div class="big"><GameIcon kind="buildings" :id="b.type" :size="44" /></div>
 <div class="nm">{{ b.name }}</div>
 <div class="lv">Lv{{ b.level }}<span class="fx">+{{ b.rate }}/h</span></div>
 <div v-if="b.upgradingTo" class="up">→{{ b.upgradingTo }} {{ remaining(b.finishAt) }}
 <button class="btn btn-sm btn-outline-info action-btn accel-mini" @click.stop="openAccel('building', b.id, `${b.name} 升级`, b.finishAt)">加速</button>
 </div>
 <div v-else class="wk" :title="`工人 ${b.workPop}/${b.neededPop}`"><GameIcon kind="resources" :id="6" :size="12" />{{ b.workPop }}/{{ b.neededPop }}</div>
 </div>
 <div v-if="remainingEmpty('res') > 0" class="b-tile empty" @click="buildZone = 'res'">
 <div class="big">＋</div>
 </div>
 <div v-if="remainingEmpty('res') > 0" class="more-empty" @click="buildZone = 'res'">
 还剩 {{ remainingEmpty('res') }} 块空地块，点击建造
 </div>
 </div>
 </div>

 <!-- 防御部署：按战斗类型设置防御阵法与参战部队（城市中心） -->
<div class="card zone-card mt-2">
<div class="card-header py-1 d-flex align-items-center">
<strong>防御部署</strong>
<span class="text-muted small ms-2">按战斗类型设置防御阵法与参战部队，未配置则全部驻军+普通阵出战</span>
</div>
<div class="card-body p-2">
<div class="d-flex gap-1 mb-2">
<button v-for="bt in [1, 2, 3]" :key="bt" class="btn btn-sm"
:class="guardTab === bt ? 'btn-primary' : 'btn-outline-secondary'"
@click="guardTab = bt">{{ guardName(bt) }}</button>
</div>
<div class="row g-2">
<div class="col-12 col-md-4">
<div class="small text-muted mb-1">防御阵法</div>
<select v-model.number="guardEdit(guardTab).formationId" class="form-select form-select-sm">
<option :value="0">普通阵（无加成）</option>
<option v-for="f in guard?.formations ?? []" :key="f.id" :value="f.id">{{ f.name }} Lv{{ f.level }}</option>
</select>
</div>
<div class="col-12 col-md-8">
<div class="small text-muted mb-1">
参战部队
<span v-if="!Object.keys(guardEdit(guardTab).units).length">（未勾选=全部驻军出战）</span>
</div>
<div v-if="!(guard?.availableUnits?.length)" class="small text-muted">城内暂无驻军</div>
<div class="d-flex flex-wrap gap-3">
<div v-for="u in guard?.availableUnits ?? []" :key="u.type" class="d-flex align-items-center gap-1">
<input class="form-check-input mt-0" type="checkbox"
:checked="(guardEdit(guardTab).units[u.type] ?? 0) > 0"
@change="onGuardUnitToggle(u.type, u.count, $event)" />
<span class="small">{{ u.name }}</span>
<input v-if="(guardEdit(guardTab).units[u.type] ?? 0) > 0" v-model.number="guardEdit(guardTab).units[u.type]"
class="form-control form-control-sm" style="width:96px" type="number" min="0" :max="u.count" />
<span class="small text-muted">/{{ u.count }}</span>
</div>
</div>
</div>
</div>
<div class="d-flex align-items-center gap-2 mt-2">
<button class="btn btn-sm btn-primary" :disabled="guardBusy" @click="saveGuard()">
{{ guardBusy ? '保存中…' : '保存' + guardName(guardTab) + '部署' }}
</button>
<span v-if="guardMsg" class="small text-success">{{ guardMsg }}</span>
</div>
</div>
</div>

<!-- 建造选择弹窗 -->
 <div v-if="buildZone" class="overlay" @click.self="buildZone = null">
 <div class="dialog">
 <div class="d-flex mb-2">
 <strong>{{ buildZone === 'res' ? '经济地块' : buildZone === 'free' ? '自由地块' : '城防' }} — 选择建筑</strong>
 <button class="btn-close ms-auto" @click="buildZone = null"></button>
 </div>
 <p v-if="zoneFull" class="small text-warning fw-bold mb-2">
 该分区地块已满（{{ buildZone === 'res' ? detail.slots.res.used : detail.slots.free.used }}/{{ buildZone === 'res' ? detail.slots.res.total : detail.slots.free.total }}），无法再建造；请先拆除或降级已有建筑释放地块。
 </p>
 <p v-else-if="slotsFull" class="small text-warning fw-bold mb-2">
 施工队已满（{{ detail.buildSlots.used }}/{{ detail.buildSlots.total }}），需等待其中一个完工后才能建造。
 </p>
 <p v-else class="small text-muted mb-2">红色 = 当前资源不足；鼠标悬停查看建筑说明</p>
 <RaceBonusHint only="build" compact />
 
 <div v-for="b in zoneBuildable" :key="b.type" class="border rounded p-2 mb-2"
 :class="{ 'opt-disabled': !b.canBuild || !affordable(b.cost) }">
 <div class="d-flex align-items-center gap-2" :title="b.desc">
 <GameIcon kind="buildings" :id="b.type" :size="30" />
 <div>
 <strong>{{ b.name }}</strong>
 <div class="small">
 <span v-for="ci in costItems(b.cost)" :key="ci.key" class="me-2"
 :class="ci.ok ? 'text-muted' : 'text-danger fw-bold'">{{ ci.label }}{{ ci.val }}</span>
 <span class="text-muted">· {{ timeText(b.timeSec) }}</span>
 <span v-if="b.workerNeed" class="text-muted"> · 工人{{ b.workerNeed }}</span>
 </div>
 <div class="desc-line" :title="b.desc">{{ b.desc }}</div>
 <div v-if="b.reason" class="small text-danger">{{ b.reason }}</div>
 <div v-else-if="!affordable(b.cost)" class="small text-danger">资源不足</div>
 </div>
 <button class="btn btn-sm btn-primary ms-auto"
 :disabled="!b.canBuild || !affordable(b.cost) || acting || slotsFull || zoneFull"
 @click="askBuild(b)">建造</button>
 </div>
 </div>
 </div>
 </div>

 <!-- 建筑详情弹窗 -->
 <div v-if="selected" class="overlay" @click.self="selected = null">
 <div class="dialog trade-dialog" :title="selected.desc">
 <div class="d-flex mb-2">
 <strong class="d-inline-flex align-items-center gap-2"><GameIcon kind="buildings" :id="selected.type" :size="28" /> {{ selected.name }} Lv{{ selected.level }}</strong>
 <button class="btn-close ms-auto" @click="selected = null"></button>
 </div>
 <div class="desc-line mb-2">{{ selected.desc }}</div>

 <!-- 医院：近24小时战损治疗 -->
 <div v-if="selected.type === 20" class="hospital-box mb-2">
  <div class="d-flex align-items-center gap-2 mb-2">
   <strong>🏥 医院战损池</strong>
   <span class="small text-muted" v-if="hospital">进入比例 {{ hospital.ratePct }}% · 伤病治愈 Lv{{ hospital.techLevel }}</span>
   <button class="btn btn-sm btn-outline-secondary ms-auto py-0" :disabled="hospitalBusy" @click="loadHospital">刷新</button>
  </div>
  <div v-if="hospitalErr" class="small text-danger mb-1">{{ hospitalErr }}</div>
  <div v-if="hospitalMsg" class="small text-success mb-1">{{ hospitalMsg }}</div>
  <div v-if="!hospital" class="small text-muted">加载中…</div>
  <template v-else>
   <div class="small text-muted mb-2">
    仅显示近 {{ hospital.windowHours }} 小时内可治疗部队；当前黄金 {{ compactNumber(hospital.gold) }}。
    基础 10% + 伤病治愈每级 +5%，上限由医院等级限制。
   </div>
   <div v-if="!hospital.losses.length" class="small text-muted py-2">近24小时没有可治疗部队。</div>
   <template v-else>
    <div class="hospital-row hospital-head"><span>兵种</span><span>可治疗</span><span>单兵黄金</span><span>合计</span></div>
    <div v-for="l in hospital.losses" :key="l.troopType" class="hospital-row">
     <span><GameIcon kind="troops" :id="l.troopType" :size="18" /> {{ l.name }}</span>
     <span>{{ compactNumber(l.count) }}</span>
     <span>{{ l.goldPerUnit.toLocaleString() }}</span>
     <span>{{ compactNumber(l.gold) }}</span>
    </div>
    <div class="d-flex align-items-center gap-2 mt-2">
     <strong class="small">合计黄金 {{ hospital.totalGold.toLocaleString() }}</strong>
     <button class="btn btn-sm btn-primary ms-auto" :disabled="!hospital.canHeal || hospitalBusy" @click="healAll">
      {{ hospitalBusy ? '治疗中…' : '全部治疗回城' }}
     </button>
    </div>
    <div v-if="hospital.reason" class="small text-danger mt-1">{{ hospital.reason }}</div>
   </template>
  </template>
 </div>

 <!-- 仓储配比：仓库弹窗内，任意仓库均可调整 -->
 <div v-if="selected.type === 3" class="storage-ratio-card mb-2">
 <div class="d-flex align-items-center gap-2 mb-2">
 <strong>仓储配比</strong>
 <span class="small" :class="storageSum === 100 ? 'text-muted' : 'text-danger'">合计 {{ storageSum }}%</span>
 <span v-if="storageMsg" class="small text-info ms-2">{{ storageMsg }}</span>
 <button class="btn btn-sm btn-primary ms-auto" :disabled="storageBusy || storageSum !== 100" @click="saveStorageRatio">保存配比</button>
 </div>
 <div class="d-flex flex-wrap gap-3 align-items-center">
 <label v-for="r in storageFields" :key="r.key" class="storage-ratio-item">
 <span>{{ r.name }}</span>
 <input v-model.number="storePct[r.key]" type="number" min="0" max="100" step="1" class="form-control form-control-sm" @input="storageDirty = true" />
 <span>%</span>
 </label>
 </div>
 <div class="small text-muted mt-1">仓库基础容量按此比例拆分；生产建筑自带容量仍归对应资源。四项合计必须为 100%。</div>
 </div>

 <!-- 资源交易中心：挂单买/卖 + 珠宝卖出（第四章 1） -->
 <div v-if="selected.type === 15" class="trade-box mb-2">
 <div class="d-flex align-items-center gap-2 mb-2">
 <strong>交易中心</strong>
 <span class="small text-muted">
 挂单 {{ trade?.used ?? 0 }}/{{ trade?.slots ?? selected.level }} ·
 配送线 不限（{{ trade?.delivering ?? 0 }} 单配送中）
 </span>
 <button class="btn btn-sm btn-outline-secondary ms-auto py-0" :disabled="tradeActing" @click="loadTrade">刷新</button>
 </div>
 <div class="small text-muted mb-2">配送中的订单仍占挂单槽；送达或撤单后自动释放。</div>
 <div v-if="tradeErr" class="small text-danger mb-1">{{ tradeErr }}</div>
 <div v-if="tradeMsg" class="small text-success mb-1">{{ tradeMsg }}</div>
 <div v-if="trade" class="small text-muted mb-2">
 黄金 {{ trade.gold.toLocaleString() }} · 系统市场即时接单，配送 30~1,000 秒；资源买入价 +15%，卖出到手 85%。
 </div>
 <template v-if="trade">
 <div class="trade-tabs mb-2">
 <button class="btn btn-sm" :class="tradeTab === 'sell' ? 'btn-primary' : 'btn-outline-secondary'" @click="tradeTab = 'sell'">资源卖出</button>
 <button class="btn btn-sm" :class="tradeTab === 'buy' ? 'btn-primary' : 'btn-outline-secondary'" @click="tradeTab = 'buy'">资源买入</button>
 <button class="btn btn-sm" :class="tradeTab === 'jewel' ? 'btn-primary' : 'btn-outline-secondary'" @click="tradeTab = 'jewel'">珠宝卖出</button>
 <button class="btn btn-sm" :class="tradeTab === 'orders' ? 'btn-primary' : 'btn-outline-secondary'" @click="tradeTab = 'orders'">我的挂单</button>
 </div>

 <div v-if="tradeTab === 'sell'">
 <div v-for="r in trade.resources" :key="r.type" class="trade-row">
 <div class="trade-item">
 <div class="d-flex align-items-center gap-1"><GameIcon kind="resources" :id="r.type" :size="18" /> {{ r.name }}</div>
 <small>库存 {{ r.amount.toLocaleString() }}</small>
 </div>
 <div class="trade-price">
 <div>系统价 <strong>{{ r.price }}</strong> / 1,000，卖出到手 <strong>{{ r.sellPrice }}</strong></div>
 <small>卖出收入的 85%（系统保留 15%）</small>
 </div>
 <input v-model.number="tradeQty[r.type]" type="number" min="1" step="1"
 class="form-control form-control-sm trade-qty" />
 <button class="btn btn-sm btn-primary" :disabled="sellDisabled(r)"
 @click="submitResourceTrade('SELL', r.type)">卖出</button>
 </div>
 <div class="small text-muted">资源数量不限，输入正整数即可；挂单即扣资源，送达后黄金入城。</div>
 </div>

 <div v-else-if="tradeTab === 'buy'">
 <div v-for="r in trade.resources" :key="r.type" class="trade-row">
 <div class="trade-item">
 <div class="d-flex align-items-center gap-1"><GameIcon kind="resources" :id="r.type" :size="18" /> {{ r.name }}</div>
 <small>库存 {{ r.amount.toLocaleString() }}</small>
 </div>
 <div class="trade-price">
 <div>系统价 <strong>{{ r.price }}</strong> / 1,000，买入价 <strong>{{ r.buyPrice }}</strong></div>
 <small>本次需 {{ Math.floor(r.buyPrice * (tradeQty[r.type] || 0) / 1000).toLocaleString() }} 黄金</small>
 </div>
 <input v-model.number="tradeQty[r.type]" type="number" min="1" step="1"
 class="form-control form-control-sm trade-qty" />
 <button class="btn btn-sm btn-outline-info" :disabled="buyDisabled(r)"
 @click="submitResourceTrade('BUY', r.type)">买入</button>
 </div>
 <div class="small text-muted">资源数量不限，输入正整数即可；挂单即扣黄金，送达后资源入城。</div>
 </div>

 <div v-else-if="tradeTab === 'jewel'">
 <div v-if="!trade.jewels.length" class="small text-muted py-2">暂无可卖珠宝；珠宝只能通过采集获得。</div>
 <div v-for="j in trade.jewels" :key="j.type" class="trade-row">
 <div class="trade-item">
 <div><GameIcon kind="jewels" :id="j.type" :size="20" /> {{ j.name }}</div>
 <small>持有 {{ j.count }} 颗</small>
 </div>
 <div class="trade-price">
 <div>系统价 <strong>{{ j.price.toLocaleString() }}</strong> / 颗</div>
 <small>卖到手 {{ j.netPrice.toLocaleString() }}（扣 5%）</small>
 </div>
 <input v-model.number="jewelQty[j.type]" type="number" min="1" max="10" step="1"
 class="form-control form-control-sm trade-qty" />
 <button class="btn btn-sm btn-warning" :disabled="jewelDisabled(j)"
 @click="submitJewelTrade(j)">卖出</button>
 </div>
 <div class="small text-muted">珠宝只卖不买；单笔 1~10 颗，挂单即扣珠宝，送达后黄金入城。</div>
 </div>

 <div v-else>
 <div v-if="!trade.orders.length" class="small text-muted py-2">暂无进行中的挂单。</div>
 <div v-for="o in trade.orders" :key="o.id" class="trade-order">
 <div>
 <strong>{{ o.name }} ×{{ o.quantity.toLocaleString() }}</strong>
 <span class="small text-muted ms-2">
 {{ o.orderType === 'RESOURCE_BUY' ? '买入' : o.orderType === 'RESOURCE_SELL' ? '卖出' : '珠宝卖出' }}
 · {{ o.orderType === 'RESOURCE_BUY' ? '支付' : '到手' }} {{ o.goldAmount.toLocaleString() }} 黄金
 </span>
 </div>
 <div class="trade-order-status">
 <span :class="o.status === 'DELIVERING' ? 'text-info' : 'text-warning'">
 {{ o.status === 'DELIVERING' ? '配送中' : '排队中' }}
 </span>
 <span class="ms-2">{{ orderRemain(o) }}</span>
 <button v-if="o.status === 'QUEUED'" class="btn btn-sm btn-outline-danger ms-2 py-0"
 :disabled="tradeActing" @click="cancelTradeOrder(o)">撤单</button>
 </div>
 </div>
 </div>
 </template>
 </div>

 <!-- 城墙：城防管理入口（04-城防系统） -->
 <div v-if="selected.kind === 'wall'" class="mb-2">
 <button class="btn btn-sm btn-outline-warning" @click="$router.push('/recruit'); selected = null">
 城防管理 → 前往「我的部队」建设城防武器
 </button>
 <div class="small text-muted mt-1">城防空间 = 10,000 × 城墙等级；碉堡/反坦克炮/防空炮/榴弹炮阵地/岸防导弹在此建设。</div>
 </div>

 <template v-if="selected.kind === 'res' && selected.neededPop != null">
 <div class="small text-muted mb-1">
 满编需求 {{ selected.neededPop }} 人 · 全城劳动力比例
 <strong :class="(detail?.laborRatio ?? 1) < 1 ? 'text-warning' : 'text-success'">{{ Math.round((detail?.laborRatio ?? 1) * 100) }}%</strong>
 · 实际产量 {{ selected.rate }}/h（满产 {{ selected.fullRate }}/h）
 </div>
 <div class="small text-muted">生产建筑自动按满编岗位占用人口；人口不足时产率统一下降，人口恢复后自动回到 100%，不需要手动调整。</div>
 </template>

 <div class="border-top mt-2 pt-2">
 <template v-if="selected.upgradingTo">
 <span class="badge text-bg-warning">升级中 → {{ selected.upgradingTo }} 级（剩 {{ remaining(selected.finishAt) }}）</span>
 <button class="btn btn-sm btn-outline-info action-btn ms-2"
 @click="openAccel('building', selected.id, `${selected.name} 升级`, selected.finishAt)">加速</button>
 </template>
 <template v-else>
 <!-- 升级对比卡片 -->
 <div v-if="selected.nextCost" class="cmp-card mb-2">
 <div class="cmp-title">{{ selected.name }} · {{ selected.level }} 级 → {{ selected.level + 1 }} 级</div>
 <div v-for="row in cmpRows(selected)" :key="row.label" class="cmp-row">
 <span class="cmp-label">{{ row.label }}</span>
 <span class="cmp-val">{{ row.cur }} <span class="cmp-arrow">→</span> <strong>{{ row.next }}</strong></span>
 </div>
 <RaceBonusHint only="build" compact />
 <div class="cmp-row">
 <span class="cmp-label">时间</span>
 <span class="cmp-val">{{ timeText(selected.nextTimeSec) }}（{{ selected.nextTimeSec }} 秒）</span>
 </div>
 <div class="cmp-row">
 <span class="cmp-label">成本</span>
 <span class="cmp-val">
 <span v-for="ci in costItems(selected.nextCost)" :key="ci.key" class="me-2"
 :class="ci.ok ? '' : 'text-danger fw-bold'">{{ ci.label }} {{ compactNumber(ci.val) }}</span>
 <span v-if="!affordable(selected.nextCost)" class="text-danger">（资源不足）</span>
 </span>
 </div>
 </div>
 <div v-if="selected.reason" class="small text-danger mt-1">{{ selected.reason }}</div>
 <div v-else-if="selected.nextCost && !affordable(selected.nextCost)" class="small text-danger mt-1">资源不足</div>
 <button class="btn btn-sm btn-primary mt-1" v-if="selected.nextCost"
 :disabled="acting || !!selected.reason || !affordable(selected.nextCost) || slotsFull"
 @click="askUpgrade(selected)">升级</button>
 <div class="mt-2 d-flex align-items-center gap-2" v-if="selected.kind !== 'townhall'">
 <button v-if="selected.level > 1" class="btn btn-sm btn-outline-warning action-btn"
 :disabled="acting" @click="askDowngrade(selected)">降级到 {{ selected.level - 1 }} 级</button>
 <button v-else class="btn btn-sm btn-outline-danger action-btn" :disabled="acting" @click="askDemolish(selected)">拆除</button>
 <span class="small text-muted">降级/拆除立即生效；不返还已投入资源</span>
 </div>
 </template>
 </div>
 </div>
 </div>

 <!-- 市政中心弹窗 -->
 <div v-if="townhallOpen" class="overlay" @click.self="townhallOpen = false">
 <div class="dialog">
 <div class="d-flex mb-2">
 <strong>市政中心 {{ detail?.townhall.level }} 级</strong>
 <button class="btn-close ms-auto" @click="townhallOpen = false"></button>
 </div>

 <div class="mb-1 fw-bold small">税率调节（05-市政中心）</div>
 <div class="d-flex gap-1 mb-1">
 <button v-for="t in [0, 5, 10, 15, 20, 25]" :key="t" class="btn btn-sm"
 :class="taxSel === t ? 'btn-primary' : 'btn-outline-secondary'"
 @click="taxSel = t">{{ t }}%</button>
 </div>
 <div class="small text-muted mb-2">
 黄金 {{ Math.floor((detail?.population ?? 0) * taxSel / 100) }}/h ·
 人口增长率 {{ sign(taxGrowthRate(taxSel)) }}%/h
 <span v-if="detail && detail.population < detail.popCap * 0.8" class="text-muted">（低于 80% 上限时 ×3）</span>
 <span v-if="taxSel === 25" class="text-danger">（人口流失）</span>
 <button class="btn btn-sm btn-primary ms-2" :disabled="acting || taxSel === detail?.taxRate"
 @click="applyTax">应用税率</button>
 </div>

 <div class="mb-1 fw-bold small border-top pt-2">市长（后勤 → 资源生产系数 1 + 后勤×0.5%，07 §6）</div>
 <div v-if="mayorOfficer" class="d-flex align-items-center gap-2 mb-2">
 <span><strong>{{ mayorOfficer.nickname ?? mayorOfficer.name }}</strong>（{{ mayorOfficer.typeName }}，后勤 {{ mayorOfficer.logi }}）
 · 四资源产量 ×{{ (1 + mayorOfficer.logi * 0.005).toFixed(2) }}</span>
 <button class="btn btn-sm btn-outline-secondary py-0" @click="staffAct(() => officerApi.removeMayor(store.currentCityId))">卸任</button>
 </div>
 <div v-else class="small text-muted mb-2">未任命市长 — 点开「参谋部」选择军官任命</div>

 <div class="border-top pt-2">
 <template v-if="detail?.townhall.upgradingTo">
 <span class="badge text-bg-warning">升级中 → {{ detail.townhall.upgradingTo }} 级（剩 {{ remaining(detail.townhall.finishAt) }}）</span>
 <button class="btn btn-sm btn-outline-info action-btn ms-2"
 @click="openAccel('townhall', store.currentCityId, '市政中心升级', detail.townhall.finishAt)">加速</button>
 </template>
 <template v-else-if="detail">
 <div class="small" v-if="detail.townhall.nextCost">
 升到 {{ detail.townhall.level + 1 }} 级：
 <span v-for="ci in costItems(detail.townhall.nextCost)" :key="ci.key" class="me-2"
 :class="ci.ok ? 'text-muted' : 'text-danger fw-bold'">{{ ci.label }}{{ ci.val }}</span>
 · {{ timeText(detail.townhall.nextTimeSec) }}
 </div>
 <div v-if="detail.townhall.reason" class="small text-danger mt-1">{{ detail.townhall.reason }}</div>
 <div v-else-if="!affordable(detail.townhall.nextCost)" class="small text-danger mt-1">资源不足</div>
 <button class="btn btn-sm btn-primary mt-1"
 :disabled="acting || !detail.townhall.canUpgrade || !affordable(detail.townhall.nextCost)"
 @click="askTownhallUpgrade">升级</button>
 </template>
 </div>
 </div>
 </div>

 <!-- 军校弹窗：推荐列表（07 §1/§9） -->
 <div v-if="academyOpen" class="overlay" @click.self="academyOpen = false">
 <div class="dialog" style="max-width: 580px">
 <div class="d-flex mb-2">
 <strong>军校 {{ academy?.academyLevel ?? '' }} 级 — 推荐列表（{{ academy?.officers.length ?? 0 }}/{{ academy?.capacity ?? 0 }}）</strong>
 <button class="btn btn-sm btn-outline-primary py-0 ms-2"
 :title="slotsFull ? '施工队已满' : ''"
 :disabled="slotsFull"
 @click="upgradeFacility(17)">升级</button>
 <button class="btn-close ms-auto" @click="academyOpen = false"></button>
 </div>
 <div v-if="!academy" class="text-muted">{{ academyErr || '加载中…' }}</div>
 <template v-else>
 <div class="d-flex flex-wrap align-items-center gap-2 mb-2 small">
 <span>黄金 {{ academy.gold.toLocaleString() }}</span>
 <span class="text-muted">每日免费刷新 {{ academy.freeRefresh }}/5，用完后每次 {{ academy.refreshCost }} 黄金</span>
 <span class="text-info">每天 03:00 自动刷新（不占次数）</span>
 <button class="btn btn-sm btn-outline-primary ms-auto py-0"
 :disabled="academy.freeRefresh === 0 && academy.gold < academy.refreshCost"
 @click="doRefresh">刷新（补满 {{ academy.capacity }} 名）</button>
 </div>
 <div v-if="academyErr" class="alert alert-danger py-1 small mb-2">{{ academyErr }}</div>
 <div v-if="!academy.officers.length" class="text-muted small">
 推荐位为空（招募后空缺不自动补齐，7.1）— 点「刷新」重新生成
 </div>
 <div v-for="o in academy.officers" :key="o.id" class="officer-card" @click="expanded = expanded === o.id ? null : o.id">
 <div class="d-flex align-items-center gap-2">
 <span class="star">{{ '★'.repeat(o.star) }}{{ '☆'.repeat(5 - o.star) }}</span>
 <strong>{{ o.name }}</strong>
 <span class="badge text-bg-secondary">{{ o.typeName }}</span>
 <span class="small text-muted ms-2">军{{ o.mil }} · 识{{ o.scholar }} · 后{{ o.logi }}</span>
 <button class="btn btn-sm btn-primary ms-auto py-0"
 :disabled="o.recruitCost == null || academy.gold < o.recruitCost"
 @click.stop="recruit(o)">招募 金{{ o.recruitCost }}</button>
 </div>
 <div v-if="expanded === o.id" class="small text-muted mt-1 border-top pt-1">
 上限：军事 {{ o.milCap }} / 学识 {{ o.scholarCap }} / 后勤 {{ o.logiCap }} ·
 Lv{{ o.level }}（{{ o.exp }}/{{ o.expNeed }} 经验）·
 技能：<span v-if="o.skills.length" class="d-inline-flex flex-wrap gap-2">
 <SkillTip v-for="s in o.skills" :key="s.name" :name="s.name" :level="s.level" />
 </span><span v-else>无</span>
 </div>
 </div>
 </template>
 </div>
 </div>

 <!-- 参谋部弹窗：在编军官（07 §8） -->
 <div v-if="staffOpen" class="overlay" @click.self="staffOpen = false">
 <div class="dialog" style="max-width: 580px">
 <div class="d-flex mb-2">
 <strong>参谋部 {{ staff?.staffLevel ?? '' }} 级 — 在编军官（{{ staff?.used ?? 0 }}/{{ staff?.capacity ?? 0 }}）</strong>
 <button class="btn btn-sm btn-outline-primary py-0 ms-2"
 :title="slotsFull ? '施工队已满' : ''"
 :disabled="slotsFull"
 @click="upgradeFacility(18)">升级</button>
 <button class="btn-close ms-auto" @click="staffOpen = false"></button>
 </div>
 <div v-if="!staff" class="text-muted">{{ staffErr || '加载中…' }}</div>
 <template v-else>
 <div v-if="staffErr" class="alert alert-danger py-1 small mb-2">{{ staffErr }}</div>
 <div v-if="!staff.officers.length" class="text-muted small">参谋部暂无军官 — 先到「军校」刷新并招募</div>
 <div v-for="o in staff.officers" :key="o.id" class="officer-card"
 @click="expanded = expanded === o.id ? null : o.id">
 <div class="d-flex align-items-center gap-2">
 <span class="star">{{ '★'.repeat(o.star) }}{{ '☆'.repeat(5 - o.star) }}</span>
 <strong>{{ o.nickname ? `${o.name}（${o.nickname}）` : o.name }}</strong>
 <span class="badge text-bg-secondary">{{ o.typeName }}</span>
 <span v-if="o.mayor" class="badge text-bg-warning">市长</span>
 <span v-if="o.busy" class="badge text-bg-danger">繁忙</span>
 <span class="small text-muted ms-2">Lv{{ o.level }}</span>
 <span class="ms-auto small">军{{ o.mil }}/{{ o.milCap }} · 识{{ o.scholar }}/{{ o.scholarCap }} · 后{{ o.logi }}/{{ o.logiCap }}</span>
 </div>

 <!-- 军官详情（07 §5）：属性培养 / 技能栏 / 加成效果 -->
 <div v-if="expanded === o.id" class="off-detail mt-2 border-top pt-2" @click.stop>
 <div v-if="o.busy" class="alert alert-warning py-1 px-2 small mb-2">
 <strong>繁忙：</strong>{{ o.busyInfo?.label || '任务中' }}
 <span v-if="o.busyInfo?.endAt" class="text-muted"> · 预计 {{ fmtBusyTime(o.busyInfo.endAt) }} 结束</span>
 </div>
 <!-- 经验 -->
 <div class="small mb-2">
 经验 {{ o.exp }}/{{ o.expNeed || '满级' }}
 <span class="text-muted">（市长在任 10 点/小时；战斗胜利 100+目标等级×20）</span>
 <span v-if="o.mayor" class="badge text-bg-warning ms-1">在任中 10 exp/h</span>
 </div>

 <!-- 三维属性：当前/上限/破格额度 + 道具按钮 -->
 <div class="attr-row" v-for="a in [
 { key: 'logi', name: '后勤', cur: o.logi, cap: o.logiCap },
 { key: 'mil', name: '军事', cur: o.mil, cap: o.milCap },
 { key: 'scholar', name: '学识', cur: o.scholar, cap: o.scholarCap }
 ]" :key="a.key">
 <span class="attr-name">{{ a.name }}</span>
 <span class="attr-val">{{ a.cur }}<span class="text-muted">/{{ a.cap }}</span></span>
 <span class="text-muted small" style="min-width: 96px">
 破格 {{ o.poge?.[a.key]?.extra ?? 0 }}/{{ o.poge?.[a.key]?.quota ?? 0 }}
 </span>
 <button class="btn btn-sm btn-outline-success py-0" title="兵书残卷：随机 +0~10 当前值"
 :disabled="!itemCount(2) || a.cur >= a.cap"
 @click.stop="useItemOn(o, 2, a.key)">书+</button>
 <button class="btn btn-sm btn-outline-warning py-0" title="破格令：尝试抬高上限 +0~5"
 :disabled="!itemCount(3) || (o.poge?.[a.key]?.extra ?? 0) >= (o.poge?.[a.key]?.quota ?? 0)"
 @click.stop="useItemOn(o, 3, a.key)">锁+</button>
 </div>

 <!-- 技能栏（最多 3 个，07 §5.3） -->
 <div class="small mt-2">
 <span class="fw-bold">技能栏 {{ o.skills.length }}/3：</span>
 <span v-if="!o.skills.length" class="text-muted">无技能 — 用「悟道卷」随机领悟或「真传卷」指定学习</span>
 <div v-for="s in o.skills" :key="s.name" class="d-flex align-items-center gap-2 skill-line">
 <span><SkillTip :name="s.name" :level="s.level" /></span>
 <span class="text-muted small">{{ s.level < 3 ? `→${s.level + 1}级成功率 ${s.level === 1 ? 50 : 25}%` : '已满级' }}</span>
 <button class="btn btn-sm btn-outline-info py-0" title="演武卷：技能升 1 级"
 :disabled="!itemCount(5) || s.level >= 3"
 @click="useItemOn(o, 5, undefined, SKILL_POOL.indexOf(s.name) + 1)">攻+</button>
 </div>
 <div class="d-flex gap-2 mt-1 align-items-center">
 <button class="btn btn-sm btn-outline-info py-0" title="悟道卷：随机领悟 1 个未掌握技能"
 :disabled="!itemCount(4) || o.skills.length >= 3"
 @click.stop="useItemOn(o, 4)">悟道卷领悟</button>
 <button v-if="o.skills.length >= 3" class="btn btn-sm btn-outline-warning py-0"
 title="随机消耗当前 1 个技能，随机获得 1 个未掌握的 1 级技能；不重复"
 :disabled="skillSwapBusy" @click.stop="swapSkill(o)">
 {{ skillSwapBusy ? '更换中…' : '换技能' }}
 </button>
 <select v-if="itemCount(7) && o.skills.length < 3" class="form-select form-select-sm" style="max-width: 180px"
 v-model="zhenchuanPick">
 <option :value="null" disabled>真传卷指定学习…</option>
 <option v-for="(n, i) in SKILL_POOL" :key="n" :value="i + 1">{{ n }}</option>
 </select>
 <button v-if="zhenchuanPick" class="btn btn-sm btn-outline-info py-0"
 @click="useItemOn(o, 7, undefined, zhenchuanPick!); zhenchuanPick = null">学</button>
 </div>
 </div>

 <!-- 三属性加成效果（07 §6/§6.1/§7） -->
 <div class="small text-muted mt-2 bonus-box">
 <div>市长：资源生产 ×(1 + 后勤×0.5%) — 当前 {{ o.logi }} → ×{{ (1 + o.logi * 0.005).toFixed(3) }}</div>
 <div>出征带队：攻击 ×(1+军事×0.4%) · 装甲 ×(1+学识×0.4%) · 速度 ×(1+后勤×0.3%)</div>
 <div>采集负责：产量 ×(1 + 后勤×2%) · 运输/召回行军速度 ×(1 + 后勤×0.3%)</div>
 </div>

 <!-- 道具背包（军官道具） -->
 <div class="small mt-2 d-flex flex-wrap gap-2 align-items-center">
 <span class="fw-bold">背包：</span>
 <span v-for="it in itemBag" :key="it.type" class="bag-item">
 <GameIcon kind="items" :id="it.type" :size="20" /> {{ it.name }} ×{{ it.count }}
 </span>
 <span v-if="!itemBag.length" class="text-muted">空 — 道具来自战斗/采集掉落与升级奖励</span>
 </div>

 <!-- 升星 / 战功簿 -->
 <div class="d-flex gap-2 mt-2 align-items-center flex-wrap star-up-row">
 <span class="small">
 <span class="fw-bold">升星：</span>
 <span v-if="o.star < 5">{{ o.star }}★ → {{ o.star + 1 }}★ · 成功率 {{ ['100%', '80%', '60%', '40%'][o.star - 1] }} · 将星令 {{ itemCount(1) }}</span>
 <span v-else>已达 5 星</span>
 </span>
 <button class="btn btn-sm btn-outline-warning py-0" title="消耗 1 个将星令，按概率提升 1 星；失败也会消耗道具"
 :disabled="!itemCount(1) || o.star >= 5"
 @click.stop="useItemOn(o, 1)">升星</button>
 <button class="btn btn-sm btn-outline-success py-0" title="战功簿：立即 +500 经验"
 :disabled="!itemCount(6) || o.level >= 30"
 @click.stop="useItemOn(o, 6)">战功簿 +500 exp</button>
 </div>
 <div v-if="itemMsg" class="small alert alert-info py-1 mt-2 mb-0">{{ itemMsg }}</div>
 </div>

 <div class="d-flex gap-2 mt-1">
 <button v-if="!o.mayor" class="btn btn-sm btn-outline-primary py-0"
 @click.stop="staffAct(() => officerApi.appointMayor(store.currentCityId, o.id))">任命市长</button>
 <button v-else class="btn btn-sm btn-outline-secondary py-0"
 @click.stop="staffAct(() => officerApi.removeMayor(store.currentCityId))">卸任</button>
 <button class="btn btn-sm btn-outline-secondary py-0" @click.stop="editNickname(o)">外号</button>
 <button class="btn btn-sm btn-outline-danger py-0 ms-auto" :disabled="o.mayor"
 @click.stop="staffAct(() => officerApi.dismiss(o.id))">解雇</button>
 </div>
 </div>
 </template>
 </div>
 </div>

 <!-- 二次确认弹窗 -->
 <div v-if="confirmBox" class="overlay" @click.self="confirmBox = null">
 <div class="dialog" style="max-width: 380px">
 <strong>{{ confirmBox.title }}</strong>
 <p class="small mt-2 mb-1">{{ confirmBox.text }}</p>
 <p class="mb-3 small" v-if="confirmBox.cost">
 消耗：
 <span v-for="ci in costItems(confirmBox.cost)" :key="ci.key" class="me-2"
 :class="ci.ok ? '' : 'text-danger fw-bold'">{{ ci.label }}{{ ci.val }}</span>
 <span v-if="!affordable(confirmBox.cost)" class="text-danger">（资源不足）</span>
 </p>
 <div class="d-flex justify-content-end gap-2">
 <button class="btn btn-sm btn-outline-secondary" @click="confirmBox = null">取消</button>
 <button class="btn btn-sm btn-primary" :disabled="acting || (confirmBox.cost && !affordable(confirmBox.cost))"
 @click="runConfirm">确认</button>
 </div>
 </div>
 </div>

 <AccelDialog v-if="accel" :city-id="store.currentCityId" :target-type="accel.targetType"
 :target-id="accel.targetId" :label="accel.label" :finish-at="accel.finishAt"
 @close="accel = null" @applied="onAccelApplied" />

 <RacePicker v-if="raceUpgradeOpen && raceStore.view" :view="raceStore.view" mode="choose"
 :busy="raceUpgradeBusy" @select="confirmUpgradeRace" @close="raceUpgradeOpen = false; pendingUpgrade = false" />
 </div>
</template>

<style scoped>
.accel-mini { border: 1px solid #3a4b5d; background: #1a232c; color: #dbe8f5; padding: 0 .4rem; font-size: .7rem; border-radius: 6px; line-height: 1.1; cursor: var(--game-cursor-pointer, pointer); }
.up { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; }
.city-page { cursor: var(--game-cursor-default, default); }
.city-meta {
 display: flex;
 flex-wrap: wrap;
 align-items: center;
 gap: 0;
 color: #aab8c6;
 font-size: 0.8rem;
 line-height: 1.35;
}
.meta-item {
 display: inline-flex;
 align-items: center;
 gap: 5px;
 padding: 0 11px;
 border-right: 1px solid #2a3038;
 white-space: nowrap;
}
.meta-item:first-child { padding-left: 0; }
.meta-item:last-child { border-right: 0; }
.meta-label { color: #7f8c99; font-size: 0.72rem; }
.meta-item b { color: #e7edf3; font-weight: 700; }
.meta-link { border: 0; background: none; color: inherit; }
.meta-link:hover b { color: #7db8ff; }
.meta-warn { color: #ffd166; }
.meta-danger { color: #ff9aa2; }
.meta-boost { color: #ffd166; font-size: 0.72rem; }
.builder-boost {
 color: #ffd166;
 font-weight: 600;
 margin-left: 2px;
}
.res-cards {
 display: grid;
 grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
 gap: 8px;
 overflow: visible; /* 悬停明细浮框可溢出卡片行 */
}
.res-card {
 display: flex;
 align-items: flex-start;
 gap: 9px;
 min-width: 0;
 background: #1b1f24;
 border: 1px solid #2a2f36;
 border-radius: 10px;
 padding: 9px 11px;
}
.rc-icon { width: 38px; height: 38px; display: flex; align-items: center; justify-content: center; flex: none; margin-top: 2px; }
.rc-main { flex: 1; min-width: 0; }
.rc-head { display: flex; align-items: center; gap: 4px; min-width: 0; }
.rc-name { font-size: 0.74rem; color: #9daab8; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rc-amount {
  font-size: 1.16rem;
  font-weight: 700;
  line-height: 1.12;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.rc-cap { font-size: 0.69rem; line-height: 1.35; color: #8b939d; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
/* 悬浮明细框：默认隐藏，悬停资源卡时浮出 */
.res-card { position: relative; }
.rc-pop {
 display: none;
 position: absolute;
 left: 0;
 top: calc(100% + 6px);
 z-index: 30;
 min-width: 210px;
 background: #10141a;
 border: 1px solid #2a2f36;
 border-radius: 8px;
 box-shadow: 0 6px 18px rgba(0, 0, 0, 0.5);
 padding: 8px 10px;
 font-size: 0.72rem;
 line-height: 1.5;
 white-space: nowrap;
}
.res-card:hover .rc-pop { display: block; }
.rc-pop-title { color: #adb5bd; font-weight: bold; margin-bottom: 2px; }
.rc-pop .rl-in { color: #6ee7a0; }
.rc-pop .rl-out { color: #ff8b8b; }
.rc-pop .rl-cap { color: #f5c451; }
.rc-badge { margin-left: auto; flex: none; font-size: 0.64rem; padding: 0.2rem 0.35rem; }
.res-tail {
  display: flex;
  align-items: stretch;
  gap: 12px;
  min-width: 0;
}
.res-tail .population-card {
  flex: 0 0 230px;
  max-width: 230px;
  margin-bottom: 0;
}
.res-tail .power-strip {
  flex: 1 1 auto;
  min-width: 0;
  margin-bottom: 0;
}
@media (max-width: 700px) {
  .res-tail { flex-wrap: wrap; }
  .res-tail .population-card, .res-tail .power-strip { flex: 1 1 100%; max-width: none; }
}
.power-strip {
  display: flex;
  align-items: center;
  gap: 18px;
  flex-wrap: wrap;
  padding: 10px 14px;
  border: 1px solid #2a3038;
  border-radius: 10px;
  background: linear-gradient(90deg, #171c22 0%, #131820 65%, #1b2028 100%);
}
.power-main { display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap; }
.power-label { font-size: 0.72rem; color: #9daab8; letter-spacing: 0.08em; }
.power-value { font-size: 1.35rem; line-height: 1; color: #f0d89a; font-weight: 800; font-variant-numeric: tabular-nums; }
.power-rank { font-size: 0.72rem; color: #8b939d; }
.power-parts { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; font-size: 0.72rem; color: #9daab8; }
.power-parts b { color: #d7e4f1; font-weight: 600; font-variant-numeric: tabular-nums; margin-left: 3px; }
.power-error { font-size: 0.72rem; color: #ff8b8b; }
.power-link { margin-left: auto; }
@media (max-width: 860px) {
  .power-parts { width: 100%; }
  .power-link { margin-left: 0; }
}
.b-tile {
 min-height: 120px;
 max-height: none;
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 cursor: var(--game-cursor-pointer, pointer);
 text-align: center;
 padding: 6px 3px 5px;
 user-select: none;
 overflow: hidden;
}
.b-tile:hover { border-color: #0d6efd; }
.b-tile.empty { border-style: dashed; opacity: 0.55; }
.b-tile.empty .big { line-height: 1; height: 48px; }
.b-tile .fx { color: #6ee7a0; font-weight: 600; }
.b-tile .big { height: 48px; display: flex; align-items: center; justify-content: center; font-size: 1.3rem; line-height: 1; }
.b-tile .nm {
  color: #edf4fa;
  font-size: 0.74rem;
  font-weight: 600;
  line-height: 1.25;
  margin-top: 1px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.b-tile .lv { font-size: 0.68rem; line-height: 1.3; color: #b6c2ce; }
.b-tile .up { font-size: 0.64rem; line-height: 1.3; color: #ffc107; }
.b-tile .wk { display: flex; align-items: center; justify-content: center; gap: 2px; font-size: 0.64rem; line-height: 1.3; color: #8fb9e0; }
.zone-card { background: #15181c; }
.zone-body {
 display: grid;
 grid-template-columns: repeat(auto-fill, minmax(72px, 1fr));
 gap: 8px;
 align-content: start;
}
.more-empty {
 grid-column: 1 / -1;
 border: 1px dashed #2a2f36;
 border-radius: 8px;
 color: #8b939d;
 font-size: 0.78rem;
 text-align: center;
 padding: 6px;
 cursor: var(--game-cursor-pointer, pointer);
 user-select: none;
}
.more-empty:hover { border-color: #0d6efd; color: #adb5bd; }
.desc-line {
 font-size: 0.72rem;
 color: #8b939d;
 max-width: 300px;
 white-space: nowrap;
 overflow: hidden;
 text-overflow: ellipsis;
}
.overlay {
 position: fixed; inset: 0;
 background: rgba(0, 0, 0, 0.55);
 display: flex; align-items: center; justify-content: center;
 z-index: 1050;
}
.dialog {
 background: #212529;
 border: 1px solid #2a2f36;
 border-radius: 10px;
 padding: 16px;
 width: 90%;
 max-width: 460px;
 max-height: 80vh;
 overflow-y: auto;
}
.opt-disabled { opacity: 0.75; }
.dialog.trade-dialog { max-width: 680px; }
.trade-box {
 background: #1b1f24;
 border: 1px solid #2a2f36;
 border-radius: 8px;
 padding: 10px;
}
.trade-tabs { display: flex; flex-wrap: wrap; gap: 4px; }
.trade-row {
 display: flex; align-items: center; gap: 8px;
 border: 1px solid #2a2f36; border-radius: 6px;
 padding: 6px 8px; margin-bottom: 6px;
}
.trade-item { flex: 1; min-width: 110px; }
.trade-item small { color: #8b939d; }
.trade-price { width: 150px; font-size: .8rem; color: #cfd4da; }
.trade-price small { display: block; color: #8b939d; }
.trade-qty { width: 100px; }
.trade-order {
 display: flex; justify-content: space-between; align-items: center; gap: 8px;
 border-bottom: 1px dashed #2a2f36; padding: 6px 0;
}
.trade-order:last-child { border-bottom: 0; }
.trade-order-status { font-size: .82rem; white-space: nowrap; }
.cmp-card {
 background: #1b1f24;
 border: 1px solid #2a2f36;
 border-radius: 8px;
 padding: 8px 10px;
}
.cmp-title { font-size: 0.85rem; font-weight: 700; margin-bottom: 6px; }
.cmp-row {
 display: flex;
 align-items: baseline;
 font-size: 0.82rem;
 padding: 2px 0;
}
.cmp-label { width: 100px; color: #8b939d; flex-shrink: 0; }
.cmp-val { flex: 1; }
.cmp-arrow { color: #ffc107; margin: 0 4px; }
.officer-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 padding: 8px 10px;
 margin-bottom: 8px;
 cursor: var(--game-cursor-pointer, pointer);
 user-select: none;
}
.officer-card:hover { border-color: #0d6efd; }
.officer-card .star { color: #ffc107; letter-spacing: 1px; }
.off-detail { background: #15181d; border-radius: 8px; padding: 8px 10px; }
.attr-row { display: flex; align-items: center; gap: 8px; font-size: .875rem; margin-bottom: 3px; }
.attr-name { min-width: 40px; font-weight: 600; }
.attr-val { min-width: 64px; }
.skill-line { margin-bottom: 2px; }
.bonus-box { border-top: 1px dashed #2a2f36; padding-top: 5px; line-height: 1.5; }
.bag-item { background: #1f242b; border: 1px solid #2a2f36; border-radius: 6px; padding: 1px 7px; }


/* 仓储配比 */
.storage-ratio-card .card-header { min-height: 34px; }
.storage-ratio-item { display: inline-flex; align-items: center; gap: 5px; font-size: .78rem; color: #b9c6d4; }
.storage-ratio-item input { width: 64px; text-align: right; }


.hospital-box { border: 1px solid #2e4a63; border-radius: 10px; padding: .7rem .8rem; background: #0f1d29; }
.hospital-row { display: grid; grid-template-columns: 1.6fr .8fr .8fr .8fr; gap: .5rem; align-items: center; padding: .28rem .1rem; border-bottom: 1px dashed #22384a; font-size: .78rem; }
.hospital-row:last-child { border-bottom: 0; }
.hospital-head { color: #8ea9bf; font-size: .7rem; border-bottom: 1px solid #2e4a63; }
</style>
