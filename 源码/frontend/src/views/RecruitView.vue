<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import {
 defenseApi, expeditionApi, officerApi, productionApi,
 type DefenseView, type OfficerTransferView, type ProductionView, type TroopInfo
} from '@/api/game'
import { useCityStore } from '@/stores/city'
import AccelDialog from '@/components/AccelDialog.vue'
import GameIcon from '@/components/GameIcon.vue'
import GameNumber from '@/components/GameNumber.vue'

// 我的部队 / 征兵（04 §兵工厂与部队生产系统、08-兵种系统、第四章城防系统）
// 主页面优先展示本城已有部队；右上「征兵」打开兵种选择；「城防建设」管理城防武器。
// 部队/城防卡片点击 → 详情弹窗（雷达图 + 详细参数）。
const store = useCityStore()
const data = ref<ProductionView | null>(null)
const err = ref('')
const actionErr = ref('')
const reallocateBusy = ref(false)
const canReallocate = computed(() => (data.value?.factories ?? []).some(f => (f.orders?.length ?? 0) > 0))
const okMsg = ref('')
const recruitOpen = ref(false)
const orderUnit = ref<TroopInfo | null>(null)
const orderOpen = ref(false)
const count = ref(100)
const factoryId = ref<number | null>(null)
const rapid = ref(false)
const busy = ref(false)
const catTab = ref<'all' | 'land' | 'air' | 'sea'>('all')
const accel = ref<{ targetType: string; targetId: number; label: string; finishAt: number } | null>(null)

function openAccel(targetType: string, targetId: number, label: string, finishAt: number) {
 accel.value = { targetType, targetId, label, finishAt }
}

async function onAccelApplied(message: string, finished = false) {
 if (finished) accel.value = null
 okMsg.value = message
 await load()
}

const disbandUnit = ref<(TroopInfo & { owned: number }) | null>(null)
const disbandOpen = ref(false)
const disbandCount = ref(1)
const disbandBusy = ref(false)

// 城市间部队调动（目标必须是己方另一座城市；不携带资源，抵达后并入目标城）
const transferOpen = ref(false)
const transferDest = ref<number | null>(null)
const transferCounts = ref<Record<number, number>>({})
const transferPreview = ref<{
 distance: number; speed: number; marchSec: number; oilCost: number;
 load: number; carry: number; cityOil: number; residentHalf?: boolean
} | null>(null)
const transferBusy = ref(false)
const transferErr = ref('')
let transferTimer: number | undefined
let transferSeq = 0

// 城际资源运输：系统运输队，不占玩家部队；资源抵达目标城后直接入库
type SupplyKey = 'food' | 'stone' | 'oil' | 'rare' | 'gold'
const SUPPLY_KEYS: SupplyKey[] = ['food', 'stone', 'oil', 'rare', 'gold']
const SUPPLY_LABELS: Record<SupplyKey, string> = {
 food: '粮食', stone: '矿产', oil: '石油', rare: '稀土', gold: '黄金'
}
const supplyOpen = ref(false)
const supplyDest = ref<number | null>(null)
const supplyCargo = ref<Record<SupplyKey, number>>({ food: 0, stone: 0, oil: 0, rare: 0, gold: 0 })
const supplyPreview = ref<{
 distance: number; speed: number; marchSec: number; oilCost: number;
 load: number; carry: number; cityOil: number; residentHalf?: boolean
} | null>(null)
const supplyBusy = ref(false)
const supplyErr = ref('')
let supplyTimer: number | undefined
let supplySeq = 0

// 军官跨城调动（目标城参谋部有空位即可，直接到岗、不耗资源）
const offTransferOpen = ref(false)
const offTransfer = ref<OfficerTransferView | null>(null)
const offPick = ref<number | null>(null)
const offDest = ref<number | null>(null)
const offBusy = ref(false)
const offErr = ref('')

// 部队详情弹窗（点击卡片）
const detail = ref<TroopInfo | null>(null)

// 城防建设（第四章「城防系统」）
const defv = ref<DefenseView | null>(null)
const defOpen = ref(false)
const defOrder = ref<DefenseView['weapons'][number] | null>(null)
const defDetail = ref<DefenseView['weapons'][number] | null>(null)
const defCount = ref(10)
const now = ref(Date.now())
let timer: number | undefined
let refreshTimer: number | undefined

const CAT_NAMES: Record<string, string> = { land: '陆军', air: '空军', sea: '海军' }
const CAT_ICON_ID: Record<string, number> = { all: 1, land: 2, air: 3, sea: 4 }

const DESC: Record<number, string> = {
 1: '基础徒步步兵，便宜量足，前期主力',
 3: '运输卡车，负重极高，搬运资源的核心',
 4: '轮式装甲车，攻 50、对地 ×1.35、对海 ×0.45、对城 ×0.5，装甲加强后可压制轻甲',
 5: '已退役的轻型坦克，仅供存量部队与旧战报',
 6: '中程突击炮，射程 13、攻 80、对城 ×1.97，兼顾攻城',
 7: '主战坦克，重甲高血，陆战突破核心（对海 ×0.85）',
 8: '重型陆基导弹，射程 20、速度 4，对地/对海/攻城；停车发射，皮薄',
 9: '侦察机，速度 21 全场最快，射程 2、载重 300，专责侦查',
 10: '歼击机，制空王牌（对空 ×2.7，射程 9）',
 11: '轰炸机，对地 ×1.44 / 对海 ×1.22 / 攻城 ×1.76',
 13: '驱逐舰，无强项的均衡填充，样样能打、样样不拔尖',
 14: '护卫舰，防空+扛伤的舰队保姆（对空 ×3.92、装甲 190、攻 70），负重 400',
 15: '潜艇，高速脆皮反舰刺客（对海 ×3.94、速度 12），兼拆城',
 16: '战列舰，对城/对地第一的轰岸拆城台（对城 ×2.11）',
 17: '航空母舰，程 16／攻 266 全场第一的玻璃炮台',
 18: '无人机，便宜量大，反轻甲/反步兵，打不动重甲',
 19: '机器狗，低价量产，对空/对地/拆城防的万金油',
 20: '空天机甲，对战列舰级重装机器人，对地/对海/拆城强'
}

const RADAR_AXES = ['攻', '甲', '血', '速', '程', '载']
const RADAR_KEYS = ['atk', 'armor', 'hp', 'speed', 'range', 'load'] as const
const MAXES = { atk: 266, armor: 190, hp: 3800, speed: 21, range: 20, load: 700 }

function radarPoints(t: TroopInfo, cx: number, cy: number, r: number) {
 return RADAR_KEYS.map((k, i) => {
 const ratio = 0.18 + 0.82 * Math.sqrt((t as any)[k] / (MAXES as any)[k])
 const ang = (-90 + i * 60) * Math.PI / 180
 return `${(cx + r * ratio * Math.cos(ang)).toFixed(1)},${(cy + r * ratio * Math.sin(ang)).toFixed(1)}`
 }).join(' ')
}

function axisLabelPos(i: number, cx: number, cy: number, r: number) {
 const ang = (-90 + i * 60) * Math.PI / 180
 return { x: cx + (r + 9) * Math.cos(ang), y: cy + (r + 9) * Math.sin(ang) + 3 }
}

// 城防五维：攻击 / 装甲 / 血量 / 射程 / 克制（取对空、对地、对海最高系数）
const DEF_RADAR_AXES = ['攻', '甲', '血', '程', '克']
const DEF_RADAR_MAX = [80, 25, 400, 12, 2.5]
function defRadarValues(w: DefenseView['weapons'][number]) {
 return [w.atk, w.armor, w.hp, w.range, Math.max(w.vsAir, w.vsGround, w.vsSea)]
}
function defRadarPoints(w: DefenseView['weapons'][number], cx = 50, cy = 47, r = 36) {
 return defRadarValues(w).map((v, i) => {
 const ratio = 0.12 + 0.88 * Math.sqrt(Math.min(1, v / DEF_RADAR_MAX[i]))
 const ang = (-90 + i * 72) * Math.PI / 180
 return `${(cx + r * ratio * Math.cos(ang)).toFixed(1)},${(cy + r * ratio * Math.sin(ang)).toFixed(1)}`
 }).join(' ')
}
function defRadarGrid(scale: number, cx = 50, cy = 47, r = 36) {
 return DEF_RADAR_AXES.map((_, i) => {
 const ang = (-90 + i * 72) * Math.PI / 180
 return `${(cx + r * scale * Math.cos(ang)).toFixed(1)},${(cy + r * scale * Math.sin(ang)).toFixed(1)}`
 }).join(' ')
}
function defAxisLabelPos(i: number, cx = 50, cy = 47, r = 36) {
 const ang = (-90 + i * 72) * Math.PI / 180
 return { x: cx + (r + 9) * Math.cos(ang), y: cy + (r + 9) * Math.sin(ang) + 3 }
}

const shownTroops = computed(() =>
 (data.value?.troops ?? []).filter(t => catTab.value === 'all' || t.category === catTab.value))

const ownedTroops = computed(() =>
 (data.value?.units ?? [])
 .map(u => {
 const def = data.value!.troops.find(t => t.id === u.unittype)
 return def && u.unitcount > 0 ? { ...def, owned: u.unitcount } : null
 })
 .filter(Boolean)
 .sort((a, b) => (b as any).owned - (a as any).owned) as (TroopInfo & { owned: number })[])

function owned(t: TroopInfo): number {
 return (data.value?.units ?? []).find(u => u.unittype === t.id)?.unitcount ?? 0
}

const canRecruit = computed(() => (data.value?.factories?.length ?? 0) > 0)


const ownedDefenses = computed(() => (defv.value?.weapons ?? []).filter(w => w.count > 0))

const otherCities = computed(() => store.cities.filter(c => c.id !== store.currentCity?.id))
const transferDestCity = computed(() => store.cities.find(c => c.tileId === transferDest.value))
const transferUnits = computed(() => {
 const out: Record<string, number> = {}
 for (const t of ownedTroops.value) {
 const n = Math.floor(Number(transferCounts.value[t.id]) || 0)
 if (n > 0) out[String(t.id)] = Math.min(n, t.owned)
 }
 return out
})
const transferTotal = computed(() => Object.values(transferUnits.value).reduce((a, b) => a + b, 0))
// 调动只运兵，不携带资源；carry 是负重余量，1 架飞机时可能为负，不能作为拦截条件
const transferReady = computed(() => !!transferDest.value && transferTotal.value > 0 &&
 !!transferPreview.value && transferPreview.value.oilCost <= transferPreview.value.cityOil)
const transferBlockReason = computed(() => {
 if (!transferDest.value) return '请选择目的地城市'
 if (transferTotal.value <= 0) return '请选择至少 1 个兵种'
 if (transferErr.value) return transferErr.value
 if (!transferPreview.value) return '正在测算行军…'
 if (transferPreview.value.oilCost > transferPreview.value.cityOil) {
 return `石油不足：需 ${transferPreview.value.oilCost.toLocaleString()}，城内只有 ${transferPreview.value.cityOil.toLocaleString()}`
 }
 return ''
})

const supplyDestCity = computed(() => store.cities.find(c => c.tileId === supplyDest.value))
const supplyTotal = computed(() => SUPPLY_KEYS.reduce((n, k) => n + Math.max(0, Math.floor(Number(supplyCargo.value[k]) || 0)), 0))
const supplyBlockReason = computed(() => {
 if (!supplyDest.value) return '请选择目的地城市'
 if (supplyTotal.value <= 0) return '请填写至少一种要运输的资源'
 if (supplyErr.value) return supplyErr.value
 if (!supplyPreview.value) return '正在测算行军…'
 if (supplyPreview.value.oilCost > supplyPreview.value.cityOil) {
 return `石油不足：需 ${supplyPreview.value.oilCost.toLocaleString()}，城内只有 ${supplyPreview.value.cityOil.toLocaleString()}`
 }
 const res = data.value?.resources
 if (res) {
 for (const k of SUPPLY_KEYS) {
 const n = Math.max(0, Math.floor(Number(supplyCargo.value[k]) || 0))
 if (n > res[k]) return `${SUPPLY_LABELS[k]}不足：最多可运 ${res[k].toLocaleString()}`
 }
 }
 return ''
})
const supplyReady = computed(() => supplyBlockReason.value === '' && !supplyBusy.value)

const offDestCity = computed(() => offTransfer.value?.destinations.find(d => d.id === offDest.value) ?? null)
const offSelected = computed(() => offTransfer.value?.officers.find(o => o.id === offPick.value) ?? null)
const offReady = computed(() => !!offSelected.value && !!offDestCity.value &&
 !offSelected.value.busy && offDestCity.value.free > 0 && !offBusy.value)
const offBlockReason = computed(() => {
 if (!offTransfer.value) return offErr.value || '加载中…'
 if (!offDestCity.value) return '请选择目的地城市'
 if (offDestCity.value.staffLevel < 1) return '目的地参谋部尚未建造'
 if (offDestCity.value.free <= 0) return `目的地参谋部已满（${offDestCity.value.used}/${offDestCity.value.capacity}）`
 if (!offSelected.value) return '请选择要调动的军官'
 if (offSelected.value.busy) return '该军官正在带队或采集，结束任务后才能调动'
 if (offSelected.value.mayor) return '该军官是市长，调动后会自动卸任'
 return ''
})

async function openOfficerTransfer() {
 offTransferOpen.value = true
 offTransfer.value = null
 offPick.value = null
 offDest.value = null
 offErr.value = ''
 try {
 offTransfer.value = await officerApi.transferOptions(store.currentCityId)
 offDest.value = offTransfer.value.destinations.find(d => d.free > 0)?.id
 ?? offTransfer.value.destinations[0]?.id ?? null
 } catch (e: any) {
 offErr.value = e?.message ?? '加载军官列表失败'
 }
}

async function submitOfficerTransfer() {
 if (!offReady.value || !offDestCity.value || !offSelected.value) return
 offBusy.value = true
 offErr.value = ''
 try {
 const r = await officerApi.transfer(offSelected.value.id, offDestCity.value.id)
 okMsg.value = `${r.officerName} 已调入 ${r.toCityName} 参谋部（${r.used}/${r.capacity}）`
 + (r.mayorCleared ? '，原城市已自动卸任市长' : '')
 offTransferOpen.value = false
 await load()
 await store.refresh()
 } catch (e: any) {
 offErr.value = e?.message ?? '军官调动失败'
 } finally {
 offBusy.value = false
 }
}

async function reallocateProduction() {
  if (reallocateBusy.value || !canReallocate.value) return
  reallocateBusy.value = true
  okMsg.value = ''
  actionErr.value = ''
  try {
    const r = await productionApi.reallocate(store.currentCityId)
    okMsg.value = r.message || `已重新调配 ${r.moved} 个订单，达标兵工厂已并行生产`
    await load()
  } catch (e: any) {
    actionErr.value = (e?.message ?? '重新调配失败').replace(/^\d+:\s*/, '')
  } finally {
    reallocateBusy.value = false
  }
}

async function load() {
 err.value = ''
 if (!store.cities.length) await store.refresh()
 try {
 data.value = await productionApi.view(store.currentCityId)
 } catch (e: any) {
 err.value = e?.message ?? '加载失败'
 }
 // 城防和部队一样常驻展示，不能等打开建设面板才加载
 await loadDefense()
}

async function loadDefense() {
 try {
 defv.value = await defenseApi.view(store.currentCityId)
 } catch (e: any) {
 actionErr.value = e?.message ?? '城防加载失败'
 }
}

async function toggleDefense() {
 defOpen.value = !defOpen.value
 actionErr.value = ''
 if (defOpen.value) await loadDefense()
}

async function openDefOrder(w: DefenseView['weapons'][number]) {
 defOrder.value = w
 // 默认 10 座，但不超过当前空间/资源允许的最大数量
 defCount.value = Math.min(10, Math.max(1, calcDefMax(w)))
 actionErr.value = ''
}

/** 当前城防剩余可建空间：基础空间 - 已建 - 队列中的订单占用 */
const defQueuedSpace = computed(() => {
 const v = defv.value
 if (!v) return 0
 return v.orders.reduce((sum, o) => {
 const w = v.weapons.find(x => x.id === o.weapon)
 return sum + (w?.space ?? 0) * o.count
 }, 0)
})

const defFreeSpace = computed(() => {
 const v = defv.value
 if (!v) return 0
 return Math.max(0, v.space - v.used - defQueuedSpace.value)
})

function calcDefMax(w: DefenseView['weapons'][number]) {
 const v = defv.value
 if (!v) return 0
 const bySpace = Math.floor(defFreeSpace.value / Math.max(1, w.space))
 const byStone = w.cost.stone > 0 ? Math.floor(v.resources.stone / w.cost.stone) : Infinity
 const byOil = w.cost.oil > 0 ? Math.floor(v.resources.oil / w.cost.oil) : Infinity
 const byRare = w.cost.rare > 0 ? Math.floor(v.resources.rare / w.cost.rare) : Infinity
 return Math.max(0, Math.min(bySpace, byStone, byOil, byRare))
}

const defMax = computed(() => defOrder.value ? calcDefMax(defOrder.value) : 0)

function clampDefCount() {
 const n = Number(defCount.value)
 if (!Number.isFinite(n)) { defCount.value = Math.max(1, defMax.value); return }
 defCount.value = Math.min(Math.max(1, Math.floor(n)), Math.max(1, defMax.value))
}

function setDefCount(n: number) {
 defCount.value = Math.min(Math.max(1, n), Math.max(1, defMax.value))
}

function useMaxDef() {
 defCount.value = Math.max(1, defMax.value)
}

function openDefDetail(w: DefenseView['weapons'][number]) {
 defDetail.value = w
 actionErr.value = ''
}

function buildFromDefDetail(w: DefenseView['weapons'][number]) {
 defDetail.value = null
 openDefOrder(w)
}

const defTotal = computed(() => {
 const w = defOrder.value
 if (!w) return null
 return {
 stone: w.cost.stone * defCount.value, oil: w.cost.oil * defCount.value,
 rare: w.cost.rare * defCount.value, space: w.space * defCount.value,
 timeSec: w.buildSec * defCount.value
 }
})

async function submitDefense() {
 if (!defOrder.value) return
 if (defMax.value < 1) {
 actionErr.value = '当前城防空间或资源不足，无法建设'
 return
 }
 if (defCount.value > defMax.value) {
 actionErr.value = `最多只能建设 ${defMax.value} 座`
 return
 }
 busy.value = true
 actionErr.value = ''
 try {
 await defenseApi.build(store.currentCityId, defOrder.value.id, defCount.value)
 okMsg.value = `城防建设已排队：${defOrder.value.name} ×${defCount.value}（完成后入城防）`
 defOrder.value = null
 await loadDefense()
 } catch (e: any) {
 actionErr.value = e?.message ?? '建设失败'
 } finally {
 busy.value = false
 }
}

async function cancelDefenseOrder(id: number) {
 actionErr.value = ''
 try {
 await defenseApi.cancel(id)
 okMsg.value = '城防订单已取消，资源全额返还'
 await loadDefense()
 } catch (e: any) {
 actionErr.value = e?.message ?? '取消失败'
 }
}

function openDetail(t: TroopInfo) {
 detail.value = t
}

function defRemain(finishAt: number) {
 return fmtTime(Math.max(0, Math.floor((finishAt - now.value) / 1000)))
}

function openRecruit() {
 actionErr.value = ''
 recruitOpen.value = true
}

function openOrder(t: TroopInfo) {
 if (!t.unlocked) return
 orderUnit.value = t
 count.value = 100
 factoryId.value = null
 rapid.value = false
 actionErr.value = ''
 okMsg.value = ''
 recruitOpen.value = false
 orderOpen.value = true
}

function openDisband(t: TroopInfo & { owned: number }) {
 disbandUnit.value = t
 disbandCount.value = Math.max(1, Math.min(1, t.owned))
 actionErr.value = ''
 disbandOpen.value = true
}

function clampDisbandCount() {
 const max = Math.max(1, disbandUnit.value?.owned ?? 1)
 const n = Math.floor(Number(disbandCount.value) || 0)
 disbandCount.value = Math.min(max, Math.max(1, n))
}

watch(disbandCount, (value) => {
 if (!disbandUnit.value) return
 const max = Math.max(1, disbandUnit.value.owned)
 const n = Math.floor(Number(value) || 0)
 if (n < 1) disbandCount.value = 1
 else if (n > max) disbandCount.value = max
})

function clampTransfer(t: TroopInfo & { owned: number }) {
 const n = Math.floor(Number(transferCounts.value[t.id]) || 0)
 transferCounts.value[t.id] = Math.min(Math.max(0, n), Math.max(0, t.owned))
}

function setTransferMax(t: TroopInfo & { owned: number }) {
 transferCounts.value[t.id] = t.owned
}

function scheduleTransferPreview() {
 if (transferTimer) window.clearTimeout(transferTimer)
 if (!transferDest.value || transferTotal.value <= 0) {
 transferPreview.value = null
 transferErr.value = ''
 return
 }
 transferTimer = window.setTimeout(loadTransferPreview, 250)
}

async function loadTransferPreview() {
 if (!transferDest.value || transferTotal.value <= 0) return
 const seq = ++transferSeq
 transferErr.value = ''
 try {
 const p = await expeditionApi.preview({
 cityId: store.currentCityId,
 toTileId: transferDest.value,
 units: transferUnits.value
 })
 if (seq === transferSeq) transferPreview.value = p
 } catch (e: any) {
 if (seq === transferSeq) {
 transferPreview.value = null
 transferErr.value = e?.message ?? '行军测算失败'
 }
 }
}

watch([transferDest, transferCounts], scheduleTransferPreview, { deep: true })

async function openTransfer() {
 transferErr.value = ''
 transferPreview.value = null
 transferCounts.value = {}
 transferOpen.value = true
 if (!store.cities.length) await store.refresh()
 transferDest.value = otherCities.value[0]?.tileId ?? null
}

async function submitTransfer() {
 if (!transferReady.value || !transferDest.value) return
 transferBusy.value = true
 transferErr.value = ''
 try {
 await expeditionApi.create({
 type: 7,
 cityId: store.currentCityId,
 toTileId: transferDest.value,
 units: transferUnits.value,
 idempotentKey: `transfer-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
 })
 okMsg.value = `已发出调动：${transferDestCity.value?.name ?? '目标城市'}，抵达后部队并入该城`
 transferOpen.value = false
 await load()
 } catch (e: any) {
 transferErr.value = e?.message ?? '调动失败'
 } finally {
 transferBusy.value = false
 }
}

function clampSupply(k: SupplyKey) {
 const n = Math.floor(Number(supplyCargo.value[k]) || 0)
 supplyCargo.value[k] = Math.max(0, n)
}

function scheduleSupplyPreview() {
 if (supplyTimer) window.clearTimeout(supplyTimer)
 if (!supplyDest.value) {
 supplyPreview.value = null
 supplyErr.value = ''
 return
 }
 supplyTimer = window.setTimeout(loadSupplyPreview, 250)
}

async function loadSupplyPreview() {
 if (!supplyDest.value) return
 const seq = ++supplySeq
 supplyErr.value = ''
 try {
 const p = await expeditionApi.preview({
 cityId: store.currentCityId,
 toTileId: supplyDest.value,
 units: { '3': 1 }
 })
 if (seq === supplySeq) supplyPreview.value = p
 } catch (e: any) {
 if (seq === supplySeq) {
 supplyPreview.value = null
 supplyErr.value = e?.message ?? '行军测算失败'
 }
 }
}

watch(supplyDest, scheduleSupplyPreview)

async function openSupply() {
 supplyErr.value = ''
 supplyPreview.value = null
 supplyOpen.value = true
 supplyCargo.value = { food: 0, stone: 0, oil: 0, rare: 0, gold: 0 }
 if (!store.cities.length) await store.refresh()
 supplyDest.value = otherCities.value[0]?.tileId ?? null
 if (supplyDest.value) await loadSupplyPreview()
}

async function submitSupply() {
 if (!supplyReady.value || !supplyDest.value) return
 supplyBusy.value = true
 supplyErr.value = ''
 try {
 const cargo: Record<string, number> = {}
 for (const k of SUPPLY_KEYS) {
 const n = Math.max(0, Math.floor(Number(supplyCargo.value[k]) || 0))
 if (n > 0) cargo[k] = n
 }
 await expeditionApi.create({
 type: 8,
 cityId: store.currentCityId,
 toTileId: supplyDest.value,
 units: { '3': 1 },
 cargo,
 idempotentKey: `supply-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
 })
 okMsg.value = `已发出资源运输：预计抵达 ${supplyDestCity.value?.name ?? '目标城市'}，资源到达后直接入库`
 supplyOpen.value = false
 await load()
 } catch (e: any) {
 supplyErr.value = e?.message ?? '资源运输失败'
 } finally {
 supplyBusy.value = false
 }
}

function fmtTime(sec: number) {
 if (sec >= 3600) return `${Math.floor(sec / 3600)}时${Math.floor((sec % 3600) / 60)}分`
 if (sec >= 60) return `${Math.floor(sec / 60)}分${sec % 60}秒`
 return `${sec}秒`
}

function fmtC(v: number | undefined): string {
 return v == null ? '—' : String(v)
}

const eligibleFactories = computed(() => {
 const req = orderUnit.value?.factoryReq ?? 1
 return (data.value?.factories ?? []).filter(f => f.level >= req)
})
const noEligibleFactory = computed(() =>
 !!orderUnit.value && (data.value?.factories?.length ?? 0) > 0 && eligibleFactories.value.length === 0)
const emptySlots = computed(() =>
 eligibleFactories.value.reduce((sum, f) => sum + Math.max(0, f.cap - f.used), 0))
const allQueuesFull = computed(() =>
 eligibleFactories.value.length > 0 && emptySlots.value === 0)
watch(eligibleFactories, (fs) => {
 if (factoryId.value != null && !fs.some(f => f.id === factoryId.value)) factoryId.value = null
})
const perSlotCount = computed(() => Math.max(0, Math.floor(Number(count.value) || 0)))
const maxCount = computed(() => {
 const t = orderUnit.value
 if (!t || !data.value) return 0
 const r = data.value.resources
 const limits: number[] = []
 const addLimit = (available: number, unitCost: number) => {
 if (unitCost > 0) limits.push(Math.max(0, Math.floor(available / unitCost)))
 }
 addLimit(r.stone, t.cost.stone)
 addLimit(r.oil, t.cost.oil)
 addLimit(r.rare, t.cost.rare)
 addLimit(data.value.idlePop, t.cost.pop)
 if (limits.length === 0) return 0
 const total = Math.min(...limits)
 if (noEligibleFactory.value) return 0
 if (rapid.value && emptySlots.value === 0) return 0
 return rapid.value ? Math.floor(total / Math.max(1, emptySlots.value)) : total
})
const rapidTotal = computed(() => rapid.value ? perSlotCount.value * emptySlots.value : perSlotCount.value)

function clampRecruitCount() {
 const n = Math.floor(Number(count.value) || 0)
 count.value = Math.max(0, Math.min(n, maxCount.value))
}
function setRecruitCount(n: number) {
 count.value = Math.max(0, Math.min(n, maxCount.value))
}
function useMaxCount() {
 count.value = maxCount.value
}

watch([maxCount, rapid], () => {
 if (count.value > maxCount.value) count.value = maxCount.value
})

const totalCost = computed(() => {
 const t = orderUnit.value
 if (!t) return null
 const n = rapidTotal.value
 return {
 stone: t.cost.stone * n, oil: t.cost.oil * n,
 rare: t.cost.rare * n, pop: t.cost.pop * n,
 totalCount: n,
 timeSec: t.buildSec * perSlotCount.value
 }
})

function remaining(finishAt: number) {
 return fmtTime(Math.max(0, Math.floor((finishAt - Date.now()) / 1000)))
}

async function submit() {
 if (!orderUnit.value) return
 if (noEligibleFactory.value) {
 actionErr.value = `没有达到 ${orderUnit.value.factoryReq} 级的兵工厂，无法生产${orderUnit.value.name}`
 return
 }
 if (allQueuesFull.value) {
 actionErr.value = '该兵种可用的兵工厂队列已满，新订单直接拒绝'
 return
 }
 if (rapid.value && emptySlots.value === 0) {
 actionErr.value = '没有空闲队列，无法快速暴兵'
 return
 }
 if (perSlotCount.value < 1) {
 actionErr.value = '数量必须大于 0'
 return
 }
 if (perSlotCount.value > maxCount.value) {
 actionErr.value = `当前最多只能${rapid.value ? '每槽' : ''}训练 ${maxCount.value.toLocaleString()} 个`
 return
 }
 busy.value = true
 actionErr.value = ''
 try {
 if (rapid.value) {
 const r = await productionApi.rapid(store.currentCityId, orderUnit.value.id, perSlotCount.value)
 okMsg.value = `快速暴兵：占用 ${r.orders} 个空闲队列，每槽 ${r.perSlot}，共 ${r.totalCount.toLocaleString()} 个 ${orderUnit.value.name}`
 } else {
 await productionApi.create(store.currentCityId, orderUnit.value.id, perSlotCount.value, factoryId.value)
 okMsg.value = `订单已排入生产线：${orderUnit.value.name} ×${perSlotCount.value}（完成后一次性发放）`
 }
 orderOpen.value = false
 await load()
 } catch (e: any) {
 actionErr.value = e?.message ?? '下单失败'
 } finally {
 busy.value = false
 }
}

async function submitDisband() {
 if (!disbandUnit.value) return
 clampDisbandCount()
 const n = Math.floor(Number(disbandCount.value))
 if (n < 1 || n > disbandUnit.value.owned) return
 disbandBusy.value = true
 actionErr.value = ''
 try {
 const r = await productionApi.disband(store.currentCityId, disbandUnit.value.id, n)
 okMsg.value = `已解散 ${disbandUnit.value.name} ×${r.count}，返还人口 ${r.popReturned.toLocaleString()}`
 disbandOpen.value = false
 await load()
 } catch (e: any) {
 actionErr.value = e?.message ?? '解散失败'
 } finally {
 disbandBusy.value = false
 }
}

async function cancelOrder(id: number) {
 actionErr.value = ''
 try {
 await productionApi.cancel(id)
 okMsg.value = '订单已取消，资源与人口全额返还'
 await load()
 } catch (e: any) {
 actionErr.value = e?.message ?? '取消失败'
 }
}

onMounted(() => {
 load()
 timer = window.setInterval(() => { now.value = Date.now() }, 1000)
})
onUnmounted(() => {
 clearInterval(timer)
 if (refreshTimer) window.clearInterval(refreshTimer)
 if (transferTimer) window.clearTimeout(transferTimer)
 if (supplyTimer) window.clearTimeout(supplyTimer)
})
</script>

<template>
 <div class="container py-3" style="max-width: 1200px">
 <div class="d-flex align-items-center mb-2">
 <h5 class="mb-0">我的部队
 <span class="text-muted small">兵工厂 {{ data?.factoryLevel ?? '—' }} 级 · 队列容量 = 兵工厂等级 + 1</span>
 </h5>
 <div class="ms-auto d-flex gap-2">
 <button class="btn btn-sm btn-primary" :disabled="!canRecruit" @click="openRecruit">征兵</button>
 <button class="btn btn-sm btn-primary" @click="toggleDefense">城防建设</button>
 <button class="btn btn-sm btn-outline-info action-btn"
 :disabled="otherCities.length === 0 || !ownedTroops.length"
 @click="openTransfer">调动</button>
 <button class="btn btn-sm btn-outline-success action-btn"
 :disabled="otherCities.length === 0"
 @click="openSupply">资源运输</button>
 <button class="btn btn-sm btn-outline-warning action-btn"
 :disabled="otherCities.length === 0"
 @click="openOfficerTransfer">军官调动</button>
 <button class="btn btn-sm btn-outline-light" @click="load">刷新</button>
 </div>
 </div>

 <div v-if="err" class="alert alert-warning py-2">
 {{ err }}
 <div class="small text-muted mt-1">前往「城市内政」建造兵工厂后即可征兵。</div>
 </div>

 <template v-else-if="data">
 <div v-if="okMsg" class="alert alert-success py-1 small">{{ okMsg }}</div>
 <div v-if="actionErr" class="alert alert-danger py-1 small">{{ actionErr }}</div>

 <!-- 生产线 -->
 <div class="mb-3 p-2 border rounded" style="background:#1b1f24">
 <div class="d-flex align-items-center gap-2 mb-1">
 <div class="fw-bold small">生产线（每厂 1 条串行线 · 订单完成后一次性发放 · 取消全额返还）</div>
 <button class="btn btn-sm btn-outline-info action-btn ms-auto"
 :disabled="reallocateBusy || !canReallocate"
 title="把现有订单重新分配到所有达标且空闲的兵工厂，缩短排队；不额外扣资源"
 @click="reallocateProduction">
 {{ reallocateBusy ? '调配中…' : '重新调配' }}
 </button>
 </div>
 <div v-if="!data.factories.length" class="small text-muted">还没有兵工厂。</div>
 <div class="d-flex gap-2 flex-wrap">
 <div v-for="f in data.factories" :key="f.id" class="factory-card">
 <div class="small">兵工厂 #{{ f.id }} · {{ f.level }} 级</div>
 <div class="small" :class="f.used >= f.cap ? 'text-warning' : 'text-muted'">队列 {{ f.used }}/{{ f.cap }}</div>
 <div v-for="o in f.orders" :key="o.id" class="order-line small">
 <GameIcon kind="troops" :id="(o as any).unitType" :size="20" /> {{ o.name }} ×{{ o.count }}（剩 {{ remaining(o.finishAt) }}）
 <button class="btn btn-sm btn-outline-info action-btn" @click.stop="openAccel('production', o.id, `征兵 · ${o.name} ×${o.count}`, o.finishAt)">加速</button>
 <button class="btn btn-sm btn-outline-danger action-btn" @click.stop="cancelOrder(o.id)">取消</button>
 </div>
 </div>
 </div>
 </div>

 <!-- 已有部队优先 -->
 <div class="d-flex align-items-center mb-2">
 <strong>本城已有部队</strong>
 <span class="text-muted small ms-2">空闲人口 {{ data.idlePop.toLocaleString() }} · 解散按当前兵数返还人口</span>
 </div>

 <div v-if="!ownedTroops.length" class="alert alert-secondary py-4 text-center">
 本城还没有部队。点右上「征兵」选择兵种和兵工厂开始训练。
 </div>

 <div v-else class="row g-2">
 <div v-for="t in ownedTroops" :key="t.id" class="col-12 col-md-6 col-xl-4">
 <div class="troop-card owned-card" @click="openDetail(t)">
 <div class="d-flex align-items-center">
 <span class="troop-icon"><GameIcon kind="troops" :id="t.id" :size="40" /></span>
 <div>
 <strong>{{ t.name }} · {{ t.alias }}</strong>
 <div class="small text-muted">{{ t.desc || DESC[t.id] }}</div>
 </div>
 <span class="badge ms-auto" :class="{
 'text-bg-secondary': t.category === 'land',
 'text-bg-primary': t.category === 'air',
 'text-bg-info': t.category === 'sea'
 }">{{ CAT_NAMES[t.category] }}</span>
 </div>
 <div class="d-flex align-items-end mt-1">
 <div class="owned-count"><GameNumber :value="t.owned" /></div>
 <div class="small text-muted ms-2 mb-1">个</div>
 <div class="ms-auto d-flex gap-1">
 <button class="btn btn-sm btn-outline-primary py-0" @click.stop="openOrder(t)">补充</button>
 <button class="btn btn-sm btn-outline-danger py-0" @click.stop="openDisband(t)">解散</button>
 </div>
 </div>
 <div class="small text-muted mt-1">
 攻{{ t.atk }} · 甲{{ t.armor }} · 血{{ t.hp }} · 速{{ t.speed }} · 程{{ t.range }} · 载{{ t.load }}
 </div>
 <div class="small text-muted">耗粮 {{ t.foodPerUnit }}/h/个 · 训练 {{ fmtTime(t.buildSec) }}/个</div>
 <div class="small cost-line mt-1">矿{{ t.cost.stone }} 油{{ t.cost.oil }} 稀{{ t.cost.rare }} 人{{ t.cost.pop }}</div>
 <div class="small text-primary mt-1">点击卡片看雷达图与详细参数 →</div>
 </div>
 </div>
 </div>

 <!-- 第二行：已有城防（常驻展示，和部队卡片一致） -->
 <div class="d-flex align-items-center mt-3 mb-2">
 <strong>已有城防</strong>
 <span v-if="defv" class="badge ms-2" :class="defv.used >= defv.space ? 'text-bg-danger' : 'text-bg-success'">
 {{ defv.used.toLocaleString() }} / {{ defv.space.toLocaleString() }} 空间
 </span>
 <span v-if="defv" class="text-muted small ms-2">城墙 {{ defv.wallLevel || 0 }} 级 · 基础空间 = 10,000 × 城墙等级 · 建成后不耗粮不耗油</span>
 </div>

 <div v-if="!defv" class="small text-muted mb-2">城防加载中…</div>
 <div v-else-if="!ownedDefenses.length" class="alert alert-secondary py-2 small mb-2">
 还没有城防。点右上「城防建设」建设碉堡 / 反坦克炮 / 防空炮 / 榴弹炮阵地 / 岸防导弹。
 </div>
 <div v-else class="row g-2">
 <div v-for="w in ownedDefenses" :key="`owned-${w.id}`" class="col-12 col-md-6 col-xl-4">
 <div class="troop-card w-card" @click="openDefDetail(w)">
 <div class="d-flex align-items-center">
 <span class="troop-icon"><GameIcon kind="defenses" :id="w.id" :size="40" /></span>
 <div>
 <strong>{{ w.name }}</strong>
 <div class="small text-muted">{{ w.desc }}</div>
 </div>
 <span class="badge text-bg-secondary ms-auto">占 {{ w.space }} 空间/座</span>
 </div>
 <div class="d-flex align-items-end mt-1">
 <div class="owned-count"><GameNumber :value="w.count" /></div>
 <div class="small text-muted ms-2 mb-1">座</div>
 <div class="ms-auto small">攻{{ w.atk }} · 甲{{ w.armor }} · 血{{ w.hp }} · 程{{ w.range }}</div>
 </div>
 <div class="counter-line small mt-1">
 <span :class="{ strong: w.vsAir >= 1, best: w.vsAir >= 2.5 }">空×{{ fmtC(w.vsAir) }}</span>
 <span :class="{ strong: w.vsGround >= 1, best: w.vsGround >= 2.5 }">地×{{ fmtC(w.vsGround) }}</span>
 <span :class="{ strong: w.vsSea >= 1, best: w.vsSea >= 2.5 }">海×{{ fmtC(w.vsSea) }}</span>
 </div>
 <div class="small cost-line mt-1">矿{{ w.cost.stone.toLocaleString() }} 油{{ w.cost.oil.toLocaleString() }} 稀{{ w.cost.rare.toLocaleString() }} / 座 · {{ fmtTime(w.buildSec) }}/座</div>
 <div class="small text-primary mt-1">点击查看五维雷达图 / 建设 →</div>
 </div>
 </div>
 </div>

 <!-- 城防建设：和征兵一样用弹框 -->
 <div v-if="defOpen" class="overlay" @click.self="defOpen = false">
 <div class="dialog" style="max-width: 1100px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">城防建设</strong>
 <span class="text-muted small ms-2">选择武器建设，订单串行完成</span>
 <button class="btn-close ms-auto" @click="defOpen = false"></button>
 </div>
 <div v-if="defv" class="small text-muted mb-2">
 城墙 {{ defv.wallLevel || 0 }} 级 · 城防空间 {{ defv.used.toLocaleString() }} / {{ defv.space.toLocaleString() }} · 建成后不耗粮不耗油
 </div>
 <template v-if="defv">
 <div v-for="o in defv.orders" :key="o.id" class="small mb-1 def-order">
 {{ o.name }} ×{{ o.count }}（完成剩 {{ defRemain(o.finishAt) }}）
 <button class="btn btn-sm btn-outline-info action-btn" @click="openAccel('defense', o.id, `城防 · ${o.name} ×${o.count}`, o.finishAt)">加速</button>
 <button class="btn btn-sm btn-outline-danger action-btn" @click="cancelDefenseOrder(o.id)">取消（全额返还）</button>
 </div>
 <div class="row g-2">
 <div v-for="w in defv.weapons" :key="`build-${w.id}`" class="col-6 col-md-4">
 <div class="troop-card w-card" :class="{ empty: w.count === 0 }" @click="openDefDetail(w)">
 <div class="d-flex align-items-center">
 <span class="troop-icon"><GameIcon kind="defenses" :id="w.id" :size="40" /></span>
 <div>
 <strong>{{ w.name }}</strong>
 <div class="small text-muted">{{ w.desc }}</div>
 </div>
 <span class="badge text-bg-secondary ms-auto">占 {{ w.space }} 空间</span>
 </div>
 <div class="d-flex align-items-center mt-1">
 <span class="owned-count" style="font-size:1.3rem"><GameNumber :value="w.count" /></span>
 <span class="small text-muted ms-1">座</span>
 <span class="ms-auto small">攻{{ w.atk }} · 甲{{ w.armor }} · 血{{ w.hp }} · 程{{ w.range }}</span>
 </div>
 <div class="counter-line small">
 <span :class="{ strong: w.vsAir >= 1, best: w.vsAir >= 2.5 }">空×{{ fmtC(w.vsAir) }}</span>
 <span :class="{ strong: w.vsGround >= 1, best: w.vsGround >= 2.5 }">地×{{ fmtC(w.vsGround) }}</span>
 <span :class="{ strong: w.vsSea >= 1, best: w.vsSea >= 2.5 }">海×{{ fmtC(w.vsSea) }}</span>
 </div>
 <div class="small cost-line">矿{{ w.cost.stone.toLocaleString() }} 油{{ w.cost.oil.toLocaleString() }} 稀{{ w.cost.rare.toLocaleString() }} / 座 · {{ fmtTime(w.buildSec) }}/座</div>
 <div class="small text-primary mt-1">点击查看五维雷达图 / 建设 →</div>
 </div>
 </div>
 </div>
 </template>
 <div v-else class="small text-muted">城防加载中…</div>
 </div>
 </div>

 <!-- 征兵：先选兵种，再下单 -->
 <div v-if="recruitOpen" class="overlay" @click.self="recruitOpen = false">
 <div class="dialog" style="max-width: 1100px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">征兵 · 选择兵种</strong>
 <span class="text-muted small ms-2">所有兵种由兵工厂生产；默认自动分配到各厂</span>
 <button class="btn-close ms-auto" @click="recruitOpen = false"></button>
 </div>
 <div class="d-flex gap-2 mb-2">
 <button v-for="c in ['all', 'land', 'air', 'sea']" :key="c" class="btn btn-sm d-inline-flex align-items-center gap-1"
 :class="catTab === c ? 'btn-primary' : 'btn-outline-secondary'"
 @click="catTab = c as any">
 <GameIcon kind="categories" :id="CAT_ICON_ID[c]" :size="18" />
 {{ c === 'all' ? '全部' : CAT_NAMES[c] }}
 </button>
 <span class="ms-auto small text-muted align-self-center">空闲人口 {{ data.idlePop.toLocaleString() }}</span>
 </div>
 <div class="row g-2">
 <div v-for="t in shownTroops" :key="t.id" class="col-6 col-md-4 col-lg-4">
 <div class="troop-card" :class="{ locked: !t.unlocked }" @click="openOrder(t)">
 <div class="d-flex align-items-center">
 <span class="troop-icon"><GameIcon kind="troops" :id="t.id" :size="40" /></span>
 <div>
 <strong>{{ t.name }} · {{ t.alias }}</strong>
 <div class="small text-muted">{{ t.desc || DESC[t.id] }}</div>
 </div>
 <span class="badge ms-auto" :class="{
 'text-bg-secondary': t.category === 'land',
 'text-bg-primary': t.category === 'air',
 'text-bg-info': t.category === 'sea'
 }">{{ CAT_NAMES[t.category] }}</span>
 <span class="owned-badge" :class="{ zero: owned(t) === 0 }"><GameNumber :value="owned(t)" /></span>
 </div>
 <div class="d-flex align-items-center">
 <svg width="92" height="86" viewBox="0 0 100 94">
 <polygon :points="radarPoints(t, 50, 47, 36)"
 fill="rgba(13,110,253,0.25)" stroke="#4d94ff" stroke-width="1.5" />
 <polygon :points="'50,11 81.6,29 81.6,65 50,83 18.4,65 18.4,29'"
 fill="none" stroke="#3a4149" stroke-width="1" />
 <line v-for="i in 6" :key="i" :x1="50" :y1="47"
 :x2="50 + 36 * Math.cos((-90 + (i - 1) * 60) * Math.PI / 180)"
 :y2="47 + 36 * Math.sin((-90 + (i - 1) * 60) * Math.PI / 180)"
 stroke="#3a4149" stroke-width="0.5" />
 <text v-for="(a, i) in RADAR_AXES" :key="a" :x="axisLabelPos(i, 50, 47, 36).x"
 :y="axisLabelPos(i, 50, 47, 36).y" class="radar-label">{{ a }}</text>
 </svg>
 <div class="ms-2 flex-grow-1">
 <div class="small">攻 {{ t.atk }} · 甲 {{ t.armor }} · 血 {{ t.hp }}</div>
 <div class="small">速 {{ t.speed }} · 程 {{ t.range }} · 载 {{ t.load }}</div>
 <div class="small text-muted">{{ fmtTime(t.buildSec) }}/个 · 耗粮 {{ t.foodPerUnit }}/h</div>
 </div>
 </div>
 <div class="counter-line small">
 <span :class="{ strong: t.vsAir >= 1, best: t.vsAir >= 2.5 }">空×{{ fmtC(t.vsAir) }}</span>
 <span :class="{ strong: t.vsGround >= 1, best: t.vsGround >= 2.5 }">地×{{ fmtC(t.vsGround) }}</span>
 <span :class="{ strong: t.vsSea >= 1, best: t.vsSea >= 2.5 }">海×{{ fmtC(t.vsSea) }}</span>
 <span :class="{ strong: t.vsFort >= 1, best: t.vsFort >= 2.5 }">城×{{ fmtC(t.vsFort) }}</span>
 </div>
 <div class="small cost-line">矿{{ t.cost.stone }} 油{{ t.cost.oil }} 稀{{ t.cost.rare }} 人{{ t.cost.pop }}</div>
 <div v-if="!t.unlocked" class="small text-warning">{{ t.reason }}</div>
 <div v-else class="small text-primary mt-1">点击下单 →</div>
 </div>
 </div>
 </div>
 </div>
 </div>

 <!-- 下单弹窗 -->
 <div v-if="orderOpen && orderUnit" class="overlay" @click.self="orderOpen = false">
 <div class="dialog" style="max-width: 560px">
 <div class="d-flex align-items-center mb-2">
 <span class="troop-icon me-2"><GameIcon kind="troops" :id="orderUnit.id" :size="42" /></span>
 <strong class="fs-5">{{ orderUnit.name }} · {{ orderUnit.alias }}</strong>
 <span class="badge ms-2" :class="{
 'text-bg-secondary': orderUnit.category === 'land',
 'text-bg-primary': orderUnit.category === 'air',
 'text-bg-info': orderUnit.category === 'sea'
 }">{{ CAT_NAMES[orderUnit.category] }}</span>
 <button class="btn-close ms-auto" @click="orderOpen = false"></button>
 </div>
 <div class="text-muted small mb-2">{{ orderUnit.desc || DESC[orderUnit.id] }}</div>
 <div v-if="orderUnit.lore" class="lore-box mb-2">{{ orderUnit.lore }}</div>
 <div class="d-flex">
 <svg width="150" height="140" viewBox="0 0 100 94">
 <polygon points="50,11 81.6,29 81.6,65 50,83 18.4,65 18.4,29" fill="none" stroke="#3a4149" />
 <polygon :points="radarPoints(orderUnit, 50, 47, 36)"
 fill="rgba(13,110,253,0.35)" stroke="#4d94ff" stroke-width="1.5" />
 <line v-for="i in 6" :key="i" :x1="50" :y1="47"
 :x2="50 + 36 * Math.cos((-90 + (i - 1) * 60) * Math.PI / 180)"
 :y2="47 + 36 * Math.sin((-90 + (i - 1) * 60) * Math.PI / 180)"
 stroke="#3a4149" stroke-width="0.5" />
 <text v-for="(a, i) in RADAR_AXES" :key="a" :x="axisLabelPos(i, 50, 47, 36).x"
 :y="axisLabelPos(i, 50, 47, 36).y" class="radar-label">{{ a }}</text>
 </svg>
 <div class="ms-3 flex-grow-1 small">
 <div>攻击 <strong>{{ orderUnit.atk }}</strong></div>
 <div>装甲 <strong>{{ orderUnit.armor }}</strong></div>
 <div>血量 <strong>{{ orderUnit.hp }}</strong></div>
 <div>速度 <strong>{{ orderUnit.speed }}</strong></div>
 <div>射程 <strong>{{ orderUnit.range }}</strong></div>
 <div>负重 <strong>{{ orderUnit.load }}</strong></div>
 <div class="mt-1 counter-line">
 <span class="text-muted">克制：</span>
 <span :class="{ strong: orderUnit.vsAir >= 1, best: orderUnit.vsAir >= 2.5 }">空×{{ fmtC(orderUnit.vsAir) }}</span>
 <span :class="{ strong: orderUnit.vsGround >= 1, best: orderUnit.vsGround >= 2.5 }">地×{{ fmtC(orderUnit.vsGround) }}</span>
 <span :class="{ strong: orderUnit.vsSea >= 1, best: orderUnit.vsSea >= 2.5 }">海×{{ fmtC(orderUnit.vsSea) }}</span>
 <span :class="{ strong: orderUnit.vsFort >= 1, best: orderUnit.vsFort >= 2.5 }">城防×{{ fmtC(orderUnit.vsFort) }}</span>
 </div>
 <div class="mt-1">已有存量 <strong><GameNumber :value="owned(orderUnit)" /></strong></div>
 </div>
 </div>
 <div v-if="actionErr" class="alert alert-danger py-1 small mt-2">{{ actionErr }}</div>
 <div class="form-check mt-2">
 <input id="rapidRecruit" v-model="rapid" class="form-check-input" type="checkbox" :disabled="emptySlots === 0" />
 <label class="form-check-label small" for="rapidRecruit">
 快速暴兵
 <span class="text-muted">— 每个空闲队列各下 1 单，一次填满所有兵工厂卡槽</span>
 </label>
 </div>
 <div v-if="noEligibleFactory" class="small text-danger mt-1">
 没有达到 {{ orderUnit.factoryReq }} 级的兵工厂，无法生产 {{ orderUnit.name }}。
 </div>
 <div v-else-if="rapid" class="small mt-1" :class="emptySlots === 0 ? 'text-danger' : 'text-info'">
 <template v-if="emptySlots > 0">
 将占用 {{ emptySlots }} 个可用空闲队列，每槽 {{ count }} 个，共 {{ rapidTotal.toLocaleString() }} 个；
 资源与人口按总量扣除，全部可用队列填满后新订单直接拒绝。
 </template>
 <template v-else>该兵种可用的兵工厂队列已满，无法快速暴兵（新订单直接拒绝）。</template>
 </div>
 <div v-else-if="allQueuesFull" class="small text-danger mt-1">
 该兵种可用的兵工厂队列已满，新订单直接拒绝。
 </div>
 <div class="d-flex gap-3 align-items-end flex-wrap mt-2">
 <div>
 <label class="form-label small mb-0">{{ rapid ? '每槽数量' : '数量' }}</label>
 <input v-model.number="count" type="number" min="0" :max="maxCount" class="form-control form-control-sm" style="width: 120px" @input="clampRecruitCount" />
 <div class="btn-group btn-group-sm mt-1">
 <button class="btn btn-outline-secondary py-0" @click="setRecruitCount(10)">10</button>
 <button class="btn btn-outline-secondary py-0" @click="setRecruitCount(100)">100</button>
 <button class="btn btn-outline-secondary py-0" @click="setRecruitCount(500)">500</button>
 <button class="btn btn-outline-info py-0" @click="useMaxCount">最多</button>
 </div>
 <div class="small text-muted mt-1">
 {{ rapid ? '每槽最多' : '最多' }} {{ maxCount.toLocaleString() }}
 </div>
 <div v-if="maxCount === 0" class="small text-danger mt-1">
 {{ noEligibleFactory ? '没有可用等级的兵工厂' : '当前资源或空闲人口不足' }}
 </div>
 </div>
 <div>
 <label class="form-label small mb-0">生产线</label>
 <select v-model.number="factoryId" class="form-select form-select-sm" style="width: 220px" :disabled="rapid">
 <option :value="null">{{ rapid ? '快速暴兵：自动填满可用兵工厂' : '自动分配（可用兵工厂均分）' }}</option>
 <option v-for="f in eligibleFactories" :key="f.id" :value="f.id">
 兵工厂 #{{ f.id }}（{{ f.level }} 级 · 队列 {{ f.used }}/{{ f.cap }}）</option>
 </select>
 <div class="small text-muted mt-1" v-if="orderUnit">
 需兵工厂 {{ orderUnit.factoryReq }} 级；当前可用 {{ eligibleFactories.length }} 座。
 </div>
 </div>
 <div class="small flex-grow-1" v-if="totalCost">
 消耗：<span class="cost-line">矿{{ totalCost.stone.toLocaleString() }} / 油{{ totalCost.oil.toLocaleString() }} /
 稀{{ totalCost.rare.toLocaleString() }} / 人{{ totalCost.pop }}</span>
 <div class="text-muted">
 共 {{ totalCost.totalCount.toLocaleString() }} 个 · {{ rapid ? '每槽' : '总' }}时长 {{ fmtTime(totalCost.timeSec) }}（粮食黄金不参与训练）
 </div>
 </div>
 <button class="btn btn-primary" :disabled="busy || count < 1 || noEligibleFactory || allQueuesFull || (rapid && emptySlots === 0)" @click="submit">
 {{ busy ? '下单中…' : (rapid ? '快速暴兵' : '确认下单') }}
 </button>
 </div>
 </div>
 </div>

 <!-- 部队详情弹窗（点击卡片：雷达图 + 详细参数） -->
 <div v-if="detail" class="overlay" @click.self="detail = null">
 <div class="dialog" style="max-width: 560px">
 <div class="d-flex align-items-center mb-2">
 <span class="troop-icon me-2"><GameIcon kind="troops" :id="detail.id" :size="42" /></span>
 <div>
 <strong class="fs-5">{{ detail.name }} · {{ detail.alias }}</strong>
 <div class="small text-muted">{{ detail.desc || DESC[detail.id] }}</div>
 </div>
 <button class="btn-close ms-auto" @click="detail = null"></button>
 </div>
 <div v-if="detail.lore" class="lore-box">{{ detail.lore }}</div>
 <div class="d-flex">
 <svg width="150" height="140" viewBox="0 0 100 94">
 <polygon points="50,11 81.6,29 81.6,65 50,83 18.4,65 18.4,29" fill="none" stroke="#3a4149" />
 <polygon :points="radarPoints(detail, 50, 47, 36)"
 fill="rgba(13,110,253,0.35)" stroke="#4d94ff" stroke-width="1.5" />
 <line v-for="i in 6" :key="i" :x1="50" :y1="47"
 :x2="50 + 36 * Math.cos((-90 + (i - 1) * 60) * Math.PI / 180)"
 :y2="47 + 36 * Math.sin((-90 + (i - 1) * 60) * Math.PI / 180)"
 stroke="#3a4149" stroke-width="0.5" />
 <text v-for="(a, i) in RADAR_AXES" :key="a" :x="axisLabelPos(i, 50, 47, 36).x"
 :y="axisLabelPos(i, 50, 47, 36).y" class="radar-label">{{ a }}</text>
 </svg>
 <div class="ms-3 flex-grow-1 small">
 <div>攻击 <strong>{{ detail.atk }}</strong></div>
 <div>装甲 <strong>{{ detail.armor }}</strong></div>
 <div>血量 <strong>{{ detail.hp }}</strong></div>
 <div>速度 <strong>{{ detail.speed }}</strong></div>
 <div>射程 <strong>{{ detail.range }}</strong></div>
 <div>负重 <strong>{{ detail.load }}</strong></div>
 <div class="mt-1">油耗耗油 {{ detail.cost.oil }}·格 / 粮食耗粮 {{ detail.foodPerUnit }}/h / 时间训练 {{ fmtTime(detail.buildSec) }}/个</div>
 <div class="mt-1 counter-line">
 <span class="text-muted">克制：</span>
 <span :class="{ strong: detail.vsAir >= 1, best: detail.vsAir >= 2.5 }">空×{{ fmtC(detail.vsAir) }}</span>
 <span :class="{ strong: detail.vsGround >= 1, best: detail.vsGround >= 2.5 }">地×{{ fmtC(detail.vsGround) }}</span>
 <span :class="{ strong: detail.vsSea >= 1, best: detail.vsSea >= 2.5 }">海×{{ fmtC(detail.vsSea) }}</span>
 <span :class="{ strong: detail.vsFort >= 1, best: detail.vsFort >= 2.5 }">城防×{{ fmtC(detail.vsFort) }}</span>
 </div>
 <div class="mt-1">本城存量 <strong><GameNumber :value="owned(detail)" /></strong></div>
 </div>
 </div>
 <div class="d-flex justify-content-end gap-2 mt-2">
 <button v-if="detail.unlocked" class="btn btn-sm btn-primary" @click="openOrder(detail); detail = null">补充生产</button>
 <button v-else class="btn btn-sm btn-outline-secondary" disabled>{{ detail.reason }}</button>
 </div>
 </div>
 </div>

 <!-- 城防武器详情弹窗（和部队一样：五维雷达图 + 详细参数） -->
 <div v-if="defDetail" class="overlay" @click.self="defDetail = null">
 <div class="dialog" style="max-width: 620px">
 <div class="d-flex align-items-center mb-2">
 <span class="troop-icon me-2"><GameIcon kind="defenses" :id="defDetail.id" :size="42" /></span>
 <div>
 <strong class="fs-5">{{ defDetail.name }}</strong>
 <div class="small text-muted">{{ defDetail.desc }}</div>
 </div>
 <span class="badge text-bg-secondary ms-auto">占 {{ defDetail.space }} 空间/座</span>
 <button class="btn-close ms-2" @click="defDetail = null"></button>
 </div>
 <div class="d-flex">
 <svg width="170" height="155" viewBox="0 0 100 94">
 <polygon v-for="i in 5" :key="`def-grid-${i}`" :points="defRadarGrid(i / 5)"
 fill="none" stroke="#3a4149" stroke-width="0.7" />
 <line v-for="i in 5" :key="`def-axis-${i}`" x1="50" y1="47"
 :x2="50 + 36 * Math.cos((-90 + (i - 1) * 72) * Math.PI / 180)"
 :y2="47 + 36 * Math.sin((-90 + (i - 1) * 72) * Math.PI / 180)"
 stroke="#3a4149" stroke-width="0.5" />
 <polygon :points="defRadarPoints(defDetail)"
 fill="rgba(255,193,7,0.25)" stroke="#ffc107" stroke-width="1.7" />
 <text v-for="(a, i) in DEF_RADAR_AXES" :key="a"
 :x="defAxisLabelPos(i).x" :y="defAxisLabelPos(i).y"
 class="radar-label">{{ a }}</text>
 </svg>
 <div class="ms-3 flex-grow-1 small">
 <div>攻击 <strong>{{ defDetail.atk }}</strong></div>
 <div>装甲 <strong>{{ defDetail.armor }}</strong></div>
 <div>血量 <strong>{{ defDetail.hp }}</strong></div>
 <div>射程 <strong>{{ defDetail.range }}</strong> 格</div>
 <div>占地 <strong>{{ defDetail.space }}</strong> 空间/座</div>
 <div>建造建设 <strong>{{ fmtTime(defDetail.buildSec) }}</strong>/座</div>
 <div class="mt-1">矿{{ defDetail.cost.stone.toLocaleString() }} · 油{{ defDetail.cost.oil.toLocaleString() }} · 稀{{ defDetail.cost.rare.toLocaleString() }} / 座</div>
 <div class="mt-1 counter-line">
 <span class="text-muted">克制：</span>
 <span :class="{ strong: defDetail.vsAir >= 1, best: defDetail.vsAir >= 2.5 }">空×{{ fmtC(defDetail.vsAir) }}</span>
 <span :class="{ strong: defDetail.vsGround >= 1, best: defDetail.vsGround >= 2.5 }">地×{{ fmtC(defDetail.vsGround) }}</span>
 <span :class="{ strong: defDetail.vsSea >= 1, best: defDetail.vsSea >= 2.5 }">海×{{ fmtC(defDetail.vsSea) }}</span>
 </div>
 <div class="mt-1">已有 <strong>{{ defDetail.count.toLocaleString() }}</strong> 座</div>
 <div class="small text-muted mt-1">五维口径：攻 / 甲 / 血 / 程 / 克（对空、对地、对海最高系数）</div>
 </div>
 </div>
 <div class="d-flex justify-content-end gap-2 mt-2">
 <button class="btn btn-sm btn-primary" @click="buildFromDefDetail(defDetail)">建设更多</button>
 <button class="btn btn-sm btn-outline-secondary" @click="defDetail = null">关闭</button>
 </div>
 </div>
 </div>

 <!-- 城防下单弹窗 -->
 <div v-if="defOrder" class="overlay" @click.self="defOrder = null">
 <div class="dialog" style="max-width: 520px">
 <div class="d-flex align-items-center mb-2">
 <span class="troop-icon me-2"><GameIcon kind="defenses" :id="defOrder.id" :size="42" /></span>
 <strong class="fs-5">{{ defOrder.name }}</strong>
 <span class="badge text-bg-secondary ms-2">占 {{ defOrder.space }} 空间/座</span>
 <button class="btn-close ms-auto" @click="defOrder = null"></button>
 </div>
 <div class="text-muted small mb-2">{{ defOrder.desc }}</div>
 <div class="small">
 攻 {{ defOrder.atk }} · 甲 {{ defOrder.armor }} · 血 {{ defOrder.hp }} · 程 {{ defOrder.range }} ·
 <span class="counter-line" style="display:inline-flex">
 <span :class="{ strong: defOrder.vsAir >= 1, best: defOrder.vsAir >= 2.5 }">空×{{ fmtC(defOrder.vsAir) }}</span>
 <span :class="{ strong: defOrder.vsGround >= 1, best: defOrder.vsGround >= 2.5 }">地×{{ fmtC(defOrder.vsGround) }}</span>
 <span :class="{ strong: defOrder.vsSea >= 1, best: defOrder.vsSea >= 2.5 }">海×{{ fmtC(defOrder.vsSea) }}</span>
 </span>
 </div>
 <div class="small text-muted mt-1">
 射程有限（{{ defOrder.range }} 格）：进攻方进入距城墙 R 格内才会被开火；同类武器合并为一个战斗编队。
 </div>
 <div v-if="actionErr" class="alert alert-danger py-1 small mt-2">{{ actionErr }}</div>
 <div class="d-flex gap-3 align-items-end flex-wrap mt-2">
 <div>
 <label class="form-label small mb-0">座数</label>
 <input v-model.number="defCount" type="number" min="1" :max="Math.max(1, defMax)"
 class="form-control form-control-sm" style="width: 120px" @input="clampDefCount" />
 <div class="btn-group btn-group-sm mt-1">
 <button class="btn btn-outline-secondary py-0" @click="setDefCount(10)">10</button>
 <button class="btn btn-outline-secondary py-0" @click="setDefCount(100)">100</button>
 <button class="btn btn-outline-secondary py-0" @click="setDefCount(1000)">1000</button>
 <button class="btn btn-outline-secondary py-0" @click="useMaxDef" :disabled="defMax < 1">最多</button>
 </div>
 <div class="small mt-1" :class="defMax < 1 ? 'text-danger' : 'text-muted'">
 剩余空间 {{ defFreeSpace.toLocaleString() }} · 最多 {{ defMax.toLocaleString() }} 座
 <span v-if="defMax < 1">（空间或资源不足）</span>
 </div>
 </div>
 <div class="small flex-grow-1" v-if="defTotal">
 消耗：<span class="cost-line">矿{{ defTotal.stone.toLocaleString() }} / 油{{ defTotal.oil.toLocaleString() }} / 稀{{ defTotal.rare.toLocaleString() }}</span>
 <div class="text-muted">占空间 {{ defTotal.space.toLocaleString() }} · 总时长 {{ fmtTime(defTotal.timeSec) }}（单线串行排队，不含粮/黄金/人口）</div>
 </div>
 <button class="btn btn-primary" :disabled="busy || defMax < 1 || defCount < 1 || defCount > defMax" @click="submitDefense">确认建设</button>
 </div>
 </div>
 </div>

 <!-- 城市间部队调动：只运兵，不携带资源；抵达即并入目标城市 -->
 <div v-if="transferOpen" class="overlay" @click.self="!transferBusy && (transferOpen = false)">
 <div class="dialog" style="max-width: 700px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">部队调动</strong>
 <span class="text-muted small ms-2">从 {{ store.currentCity?.name }} 调往己方另一座城市</span>
 <button class="btn-close ms-auto" :disabled="transferBusy" @click="transferOpen = false"></button>
 </div>
 <div v-if="!otherCities.length" class="alert alert-secondary py-2 small">
 没有其他己方城市。先按「建城」流程建立第二座城市，或切换到有部队的城市。
 </div>
 <template v-else>
 <div class="mb-2">
 <label class="form-label small mb-0">目的地</label>
 <select v-model.number="transferDest" class="form-select form-select-sm">
 <option v-for="c in otherCities" :key="c.id" :value="c.tileId">
 {{ c.name }}（{{ c.tileX }}, {{ c.tileY }}）· 市政中心 {{ c.townhallLevel }} 级
 </option>
 </select>

 </div>
 <div class="table-responsive" style="max-height: 280px; overflow: auto">
 <table class="table table-sm align-middle mb-0">
 <thead><tr><th>兵种</th><th class="text-end">现有</th><th style="width: 190px">调出数量</th></tr></thead>
 <tbody>
 <tr v-for="t in ownedTroops" :key="`transfer-${t.id}`">
 <td>
 <GameIcon kind="troops" :id="t.id" :size="20" class="me-1" />{{ t.name }}
 <span class="text-muted small">{{ t.alias }}</span>
 </td>
 <td class="text-end small">{{ t.owned.toLocaleString() }}</td>
 <td>
 <div class="d-flex gap-1">
 <input v-model.number="transferCounts[t.id]" type="number" min="0" :max="t.owned" step="1"
 class="form-control form-control-sm" style="width: 100px"
 @input="clampTransfer(t)" @change="clampTransfer(t)" />
 <button class="btn btn-sm btn-outline-secondary py-0" @click="setTransferMax(t)">全部</button>
 </div>
 </td>
 </tr>
 </tbody>
 </table>
 </div>
 <div v-if="transferErr" class="alert alert-danger py-1 small mt-2">{{ transferErr }}</div>
 <div v-if="transferPreview" class="small mt-2" :class="transferPreview.oilCost > transferPreview.cityOil ? 'text-danger' : 'text-muted'">
 路程 {{ transferPreview.distance.toFixed(1) }} 格 · 最慢速度 {{ transferPreview.speed.toFixed(2) }}
 · 预计行军 <strong>{{ fmtTime(transferPreview.marchSec) }}</strong>
 · 耗油 <strong>{{ transferPreview.oilCost.toLocaleString() }}</strong> / 城内有 {{ transferPreview.cityOil.toLocaleString() }}
 <span v-if="transferPreview.residentHalf" class="badge text-bg-info ms-1">行军时间 ×0.5 · 石油单程</span>
 <div v-if="transferPreview.oilCost > transferPreview.cityOil" class="mt-1">石油不足，无法调动。</div>
 </div>
 <div v-else-if="transferTotal > 0" class="small text-muted mt-2">行军测算中…</div>
 <div v-if="transferBlockReason" class="small mt-1" :class="transferReady ? 'text-warning' : 'text-danger'">
 {{ transferBlockReason }}
 </div>
 <div class="small text-muted mt-2">
 调动只运兵，不携带资源；抵达后部队并入目标城市并结束，不返程。调动期间占 1 个指挥部卡槽。
 </div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" :disabled="transferBusy" @click="transferOpen = false">取消</button>
 <button class="btn btn-primary btn-sm"
 :disabled="transferBusy || !transferReady || !transferDest"
 @click="submitTransfer">
 {{ transferBusy ? '调动中…' : `确认调动（${transferTotal.toLocaleString()} 兵）` }}
 </button>
 </div>
 </template>
 </div>
 </div>

 <!-- 城际资源运输：系统运输队，不占玩家部队，资源到达后直接入城 -->
 <div v-if="supplyOpen" class="overlay" @click.self="!supplyBusy && (supplyOpen = false)">
 <div class="dialog" style="max-width: 640px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">资源运输</strong>
 <span class="text-muted small ms-2">从 {{ store.currentCity?.name }} 运往己方另一座城市</span>
 <button class="btn-close ms-auto" :disabled="supplyBusy" @click="supplyOpen = false"></button>
 </div>
 <div v-if="!otherCities.length" class="alert alert-secondary py-2 small">
 没有其他己方城市，暂时无法运输资源。
 </div>
 <template v-else>
 <div class="mb-2">
 <label class="form-label small mb-0">目的地</label>
 <select v-model.number="supplyDest" class="form-select form-select-sm">
 <option v-for="c in otherCities" :key="c.id" :value="c.tileId">
 {{ c.name }}（{{ c.tileX }}, {{ c.tileY }}）· 市政中心 {{ c.townhallLevel }} 级
 </option>
 </select>
 </div>
 <div class="table-responsive" style="max-height: 260px; overflow: auto">
 <table class="table table-sm align-middle mb-0">
 <thead><tr><th>资源</th><th class="text-end">现有</th><th style="width: 180px">运输数量</th></tr></thead>
 <tbody>
 <tr v-for="k in SUPPLY_KEYS" :key="`supply-${k}`">
 <td>{{ SUPPLY_LABELS[k] }}</td>
 <td class="text-end small">{{ (data?.resources[k] ?? 0).toLocaleString() }}</td>
 <td>
 <input v-model.number="supplyCargo[k]" type="number" min="0"
 :max="data?.resources[k] ?? 0" step="1"
 class="form-control form-control-sm" style="width: 140px"
 @input="clampSupply(k)" @change="clampSupply(k)" />
 </td>
 </tr>
 </tbody>
 </table>
 </div>
 <div v-if="supplyErr" class="alert alert-danger py-1 small mt-2">{{ supplyErr }}</div>
 <div v-if="supplyPreview" class="small mt-2" :class="supplyPreview.oilCost > supplyPreview.cityOil ? 'text-danger' : 'text-muted'">
 路程 {{ supplyPreview.distance.toFixed(1) }} 格 · 预计行军 <strong>{{ fmtTime(supplyPreview.marchSec) }}</strong>
 · 耗油 <strong>{{ supplyPreview.oilCost.toLocaleString() }}</strong> / 城内有 {{ supplyPreview.cityOil.toLocaleString() }}
 <span v-if="supplyPreview.residentHalf" class="badge text-bg-info ms-1">行军时间 ×0.5 · 石油单程</span>
 </div>
 <div v-else class="small text-muted mt-2">正在测算行军…</div>
 <div v-if="supplyBlockReason" class="small mt-1 text-danger">{{ supplyBlockReason }}</div>
 <div class="small text-muted mt-2">
 资源运输由系统运输队执行，不消耗部队、不占兵力上限；抵达后资源直接并入目标城市，不返程。运输期间占 1 个指挥部卡槽。
 </div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" :disabled="supplyBusy" @click="supplyOpen = false">取消</button>
 <button class="btn btn-success btn-sm"
 :disabled="supplyBusy || !supplyReady || !supplyDest"
 @click="submitSupply">
 {{ supplyBusy ? '运输中…' : `确认运输（${supplyTotal.toLocaleString()} 资源）` }}
 </button>
 </div>
 </template>
 </div>
 </div>

 <!-- 军官跨城调动：目标城参谋部有空位即可，直接到岗、不耗资源 -->
 <div v-if="offTransferOpen" class="overlay" @click.self="!offBusy && (offTransferOpen = false)">
 <div class="dialog" style="max-width: 620px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">军官调动</strong>
 <span class="text-muted small ms-2">从 {{ store.currentCity?.name }} 参谋部调往己方另一座城市</span>
 <button class="btn-close ms-auto" :disabled="offBusy" @click="offTransferOpen = false"></button>
 </div>
 <div v-if="!offTransfer" class="text-muted small">{{ offErr || '加载中…' }}</div>
 <template v-else>
 <div v-if="offErr" class="alert alert-danger py-1 small">{{ offErr }}</div>
 <div class="small text-muted mb-2">
 当前参谋部 {{ offTransfer.used }}/{{ offTransfer.capacity }}；调动无资源消耗，立即到岗、不产生行军。
 市长调动会自动卸任原城市长；带队/采集中的军官不能调动。
 </div>
 <label class="form-label small mb-0">目的地城市（只看参谋部空位）</label>
 <select v-model.number="offDest" class="form-select form-select-sm mb-2">
 <option v-for="d in offTransfer.destinations" :key="`offdest-${d.id}`" :value="d.id" :disabled="d.free <= 0">
 {{ d.name }} · 参谋部 Lv{{ d.staffLevel }} · {{ d.used }}/{{ d.capacity }} · 空位 {{ d.free }}
 </option>
 </select>
 <div class="small fw-bold mb-1">选择军官</div>
 <div v-if="!offTransfer.officers.length" class="small text-muted mb-2">
 当前城市参谋部没有军官，先去「城市内政 → 参谋部」招募。
 </div>
 <div v-for="o in offTransfer.officers" :key="`off-${o.id}`"
 class="border rounded p-2 mb-1 d-flex align-items-center gap-2 off-officer-row"
 :class="offPick === o.id ? 'border-warning' : ''"
 @click="offPick = o.id">
 <span>{{ '★'.repeat(o.star) }}{{ '☆'.repeat(5 - o.star) }}</span>
 <strong>{{ o.nickname ? `${o.name}（${o.nickname}）` : o.name }}</strong>
 <span class="badge text-bg-secondary">{{ o.typeName }}</span>
 <span class="small text-muted">Lv{{ o.level }}</span>
 <span v-if="o.mayor" class="badge text-bg-warning">市长</span>
 <span v-if="o.busy" class="badge text-bg-danger">任务中</span>
 <span v-if="o.busy" class="small text-warning">{{ o.busyInfo?.label }}</span>
 <span class="ms-auto small text-muted">军{{ o.mil }} · 识{{ o.scholar }} · 后{{ o.logi }}</span>
 </div>
 <div v-if="offBlockReason" class="small mt-2" :class="offReady ? 'text-warning' : 'text-danger'">
 {{ offBlockReason }}
 </div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" :disabled="offBusy" @click="offTransferOpen = false">取消</button>
 <button class="btn btn-warning btn-sm" :disabled="!offReady" @click="submitOfficerTransfer">
 {{ offBusy ? '调动中…' : '确认调动军官' }}
 </button>
 </div>
 </template>
 </div>
 </div>

 <!-- 解散弹窗 -->
 <div v-if="disbandOpen && disbandUnit" class="overlay" @click.self="disbandOpen = false">
 <div class="dialog" style="max-width: 460px">
 <div class="d-flex align-items-center mb-2">
 <span class="troop-icon me-2"><GameIcon kind="troops" :id="disbandUnit.id" :size="42" /></span>
 <strong class="fs-5">解散 {{ disbandUnit.name }}</strong>
 <button class="btn-close ms-auto" @click="disbandOpen = false"></button>
 </div>
 <div class="small text-muted mb-2">
 当前存量 {{ disbandUnit.owned.toLocaleString() }}；主动解散按当前兵数返还训练人口，被歼灭不返还。
 </div>
 <label class="form-label small mb-0">解散数量（1–{{ disbandUnit.owned.toLocaleString() }}）</label>
 <input v-model.number="disbandCount" type="number" min="1" :max="disbandUnit.owned" step="1"
 class="form-control form-control-sm" style="width: 180px"
 @input="clampDisbandCount" @change="clampDisbandCount" />
 <div class="small text-muted mt-1">
 预计返还人口 {{ (Math.min(disbandCount, disbandUnit.owned) * disbandUnit.cost.pop).toLocaleString() }}
 </div>
 <div v-if="actionErr" class="alert alert-danger py-1 small mt-2">{{ actionErr }}</div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" @click="disbandOpen = false">取消</button>
 <button class="btn btn-danger btn-sm"
 :disabled="disbandBusy || disbandCount < 1 || disbandCount > disbandUnit.owned"
 @click="submitDisband">
 {{ disbandBusy ? '解散中…' : '确认解散' }}
 </button>
 </div>
 </div>
 </div>
 </template>

 <AccelDialog v-if="accel" :city-id="store.currentCityId" :target-type="accel.targetType"
 :target-id="accel.targetId" :label="accel.label" :finish-at="accel.finishAt"
 @close="accel = null" @applied="onAccelApplied" />
 </div>
</template>

<style scoped>
.factory-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #22272e;
 padding: 8px 10px;
 min-width: 230px;
}
.order-line { border-top: 1px dashed #2a2f36; margin-top: 4px; padding-top: 2px; }
.troop-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 padding: 10px;
 height: 100%;
 cursor: var(--game-cursor-pointer, pointer);
 user-select: none;
}
.troop-card:hover { border-color: #0d6efd; }
.troop-card.locked { opacity: 0.65; cursor: not-allowed; }
.owned-card { cursor: var(--game-cursor-default, default); }
.owned-card:hover { border-color: #2a2f36; }
.owned-count { font-size: 1.8rem; font-weight: 700; color: #6ee7a0; line-height: 1; }
.troop-icon { display: inline-flex; width: 44px; height: 44px; align-items: center; justify-content: center; flex: none; margin-right: 8px; }
.desc-line { font-size: 0.72rem; min-height: 2em; }
.lore-box {
 font-size: 0.78rem; line-height: 1.6; color: #c7b89a;
 border-left: 2px solid #6b5431; background: rgba(107, 84, 49, .12);
 border-radius: 0 6px 6px 0; padding: 7px 10px; margin: 6px 0 10px;
}
.counter-line { color: #8b939d; display: flex; gap: 8px; }
.counter-line .strong { color: #6ee7a0; font-weight: bold; }
.counter-line .best { color: #ffd43b; text-shadow: 0 0 6px rgba(255, 212, 67, .4); }
.owned-badge {
 margin-left: 6px; font-size: .7rem; color: #6ee7a0;
 background: rgba(110, 231, 160, .1); border: 1px solid rgba(110, 231, 160, .35);
 border-radius: 6px; padding: 1px 6px; white-space: nowrap;
}
.owned-badge.zero { color: #8b939d; background: transparent; border-color: #2a2f36; }
.w-card { border-color: #3d3320; background: #24201a; }
.w-card:hover { border-color: #ffc107; }
.w-card.empty { opacity: 0.75; }
.def-order { border-bottom: 1px dashed #3d3320; padding-bottom: 2px; }
.cost-line { color: #6ee7a0; }
.radar-label { font-size: 7px; fill: #8b939d; text-anchor: middle; }
.overlay {
 position: fixed; inset: 0; background: rgba(0,0,0,0.6);
 display: flex; align-items: center; justify-content: center; z-index: 1050;
}
.dialog {
 background: #1b1f24; border: 1px solid #2a2f36; border-radius: 10px;
 padding: 16px; max-height: 85vh; overflow-y: auto; width: 92%;
}
</style>
