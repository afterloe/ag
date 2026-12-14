<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { expeditionApi, jewelApi, officerApi, productionApi, wildlandApi, type CollectJewelLog, type CollectStopResult, type JewelRollDetail, type OfficerInfo, type ProductionView, type TroopInfo, type WildlandGarrison, type WildlandInfo, type WildlandView } from '@/api/game'
import { useCityStore } from '@/stores/city'
import GameIcon from '@/components/GameIcon.vue'
import GameNumber from '@/components/GameNumber.vue'

// 01 §10：己方已占领野地。加成只看归属，不需要驻军；
// 页内直接支持派遣/运输/采集，避免每次都跳地图。
const router = useRouter()
const store = useCityStore()
const view = ref<WildlandView | null>(null)
const loading = ref(true)
const error = ref('')
const busy = ref('')
const cityFilter = ref(0)
const filteredWildlands = computed(() => {
 const list = view.value?.wildlands ?? []
 const filtered = cityFilter.value ? list.filter(w => w.cityId === cityFilter.value) : list
 const cur = store.currentCityId
 return [...filtered].sort((a, b) =>
   (a.cityId === cur ? -1 : 0) - (b.cityId === cur ? -1 : 0) || a.cityId - b.cityId)
})

const sortedCities = computed(() => {
 const cur = store.currentCityId
 return [...(view.value?.cities ?? [])].sort((a, b) =>
   (a.id === cur ? -1 : 0) - (b.id === cur ? -1 : 0) || a.id - b.id)
})

const harvestReady = computed(() =>
  filteredWildlands.value.filter(w => !!collectInfoOf(w)?.capped && w.garrison.length > 0)
)

const RES_LABEL: Record<string, string> = { food: '粮', stone: '矿', oil: '油', rare: '稀', gold: '金' }
const RES_ID: Record<string, number> = { food: 1, stone: 2, oil: 3, rare: 4, gold: 5 }
const FOUND_RESOURCES = ['food', 'stone', 'oil', 'rare', 'gold'] as const
const RES_KEYS = ['food', 'stone', 'oil', 'rare', 'gold'] as const
const nowMs = ref(Date.now())
let clockTimer: number | null = null

type OpType = 4 | 5
const OP_META: Record<OpType, { name: string; hint: string }> = {
 4: { name: '派遣', hint: '抵达后部队留在野地驻守，不返程；之后才能运输/采集。' },
 5: { name: '运输', hint: '从本城扣资源，送到目的地驻军携带池；运输队卸货后返程。' }
}

const notice = ref('')
const opOpen = ref(false)
const opTarget = ref<WildlandInfo | null>(null)
const opType = ref<OpType>(4)
const opBusy = ref(false)
const opErr = ref('')
const opMarch = ref<Awaited<ReturnType<typeof expeditionApi.preview>> | null>(null)
const collectOpen = ref(false)
const collectTarget = ref<WildlandInfo | null>(null)
const collectG = ref<WildlandGarrison | null>(null)
const collectOfficerId = ref<number | null>(null)
const collectBusy = ref(false)
const collectErr = ref('')
const prod = ref<ProductionView | null>(null)
const prodLoading = ref(false)
const sel = ref<Record<number, number>>({})
const cargo = ref<Record<string, number>>({ food: 0, stone: 0, oil: 0, rare: 0, gold: 0 })
const officers = ref<OfficerInfo[]>([])
const officerId = ref<number | null>(null)

interface JewelReward { type: number; name: string; icon: string; count: number }
const slotOpen = ref(false)
const slotSpinning = ref(false)
const slotRewards = ref<JewelReward[]>([])
const slotRollCount = ref(0)
const slotHitCount = ref(0)
const slotElapsedHours = ref(0)
const slotRollDetails = ref<JewelRollDetail[]>([])
const slotRevealed = ref(0) // 已揭晓的判定次数（逐次播放）
const slotGuaranteed = ref(false)
const slotGuaranteedJewel = ref<JewelRollDetail['jewel'] | null>(null)
const slotTimer = ref<number | null>(null)
const SLOT_STRIP = [1, 2, 3, 4, 5, 1, 2, 3, 4, 5, 1, 2, 3, 4]

// 摇奖记录（12.2）：可回溯每次采集到底摇了几次、哪次命中、是否兜底
const logOpen = ref(false)
const logs = ref<CollectJewelLog[]>([])
const logLoading = ref(false)
const logErr = ref('')

async function openLogs() {
 logOpen.value = true
 logLoading.value = true
 logErr.value = ''
 try {
 logs.value = await jewelApi.collectLogs(20)
 } catch (e: any) {
 logErr.value = e?.message ?? '记录加载失败'
 } finally {
 logLoading.value = false
 }
}

function fmtLogTime(ts: number | null) {
 if (!ts) return '—'
 const d = new Date(ts)
 return `${d.getMonth() + 1}/${d.getDate()} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

const opMeta = computed(() => OP_META[opType.value])
const ownedTroops = computed(() =>
 (prod.value?.units ?? [])
 .map(u => {
 const def = prod.value!.troops.find(t => t.id === u.unittype)
 return def && u.unitcount > 0 ? { ...def, owned: u.unitcount } : null
 })
 .filter(Boolean)
 .sort((a, b) => (b as any).owned - (a as any).owned) as (TroopInfo & { owned: number })[])
const totalSel = computed(() => Object.values(sel.value).reduce((a, b) => a + (Number(b) || 0), 0))
const cargoTotal = computed(() => Object.values(cargo.value).reduce((a, b) => a + (Number(b) || 0), 0))

async function load() {
 loading.value = true
 try {
 view.value = await wildlandApi.list()
 if (cityFilter.value && !view.value.cities.some(c => c.id === cityFilter.value)) cityFilter.value = 0
 error.value = ''
 } catch (e: any) {
 error.value = e?.message ?? '野地加载失败'
 } finally {
 loading.value = false
 }
}

function bonusRows(w: WildlandInfo) {
 const out: { key: string; label: string; pct: number }[] = []
 for (const k of ['food', 'stone', 'oil', 'rare'] as const) {
 const v = w.bonus[k] ?? 0
 if (v > 0) out.push({ key: k, label: RES_LABEL[k] ?? k, pct: v })
 }
 return out
}

function decayLabel(w: WildlandInfo) {
 if (w.level <= 1) return '已达到最低等级 Lv1，不再降级'
 if (!w.nextDecayAt) return '下次降级时间待结算'
 const left = Date.parse(w.nextDecayAt) - nowMs.value
 if (!Number.isFinite(left)) return '下次降级时间待结算'
 if (left <= 0) return '正在结算降级…'
 const h = Math.floor(left / 3600000)
 const m = Math.floor((left % 3600000) / 60000)
 const text = h > 0 ? `${h}小时${m}分` : `${Math.max(1, m)}分`
 return `下次降级：${text}后（Lv${w.level} → Lv${Math.max(1, w.level - 1)}）`
}

function totalUnits(g: WildlandGarrison) {
 return g.units.reduce((n, u) => n + u.count, 0)
}

function garrisonResourceRows(g: WildlandGarrison) {
 return (['food', 'stone', 'oil', 'rare', 'gold'] as const)
 .filter(k => (g.resources[k] ?? 0) > 0)
 .map(k => ({ key: k, label: RES_LABEL[k] ?? k, amount: g.resources[k] ?? 0 }))
}

function garrisonResourceText(g: WildlandGarrison) {
 return garrisonResourceRows(g).map(r => `${r.label} ${r.amount.toLocaleString()}`).join(' · ')
}

function isCollecting(w: WildlandInfo) {
 return w.collecting || w.garrison.some(g => g.collecting)
}

function canFoundCity(w: WildlandInfo) {
 return w.terrain === 1 && !isCollecting(w) && w.garrison.some(g => FOUND_RESOURCES.every(k => (g.resources[k] ?? 0) >= 5_000))
}

function foundCityHint(w: WildlandInfo) {
 if (w.terrain !== 1) return '只有平原可以建城'
 if (!w.hasGarrison) return '需先派遣驻军并携带五类资源各 5,000（含黄金）'
 if (isCollecting(w)) return '请先停止采集'
 if (!w.garrison.some(g => FOUND_RESOURCES.every(k => (g.resources[k] ?? 0) >= 5_000)))
 return '驻军携带的粮食、矿产、石油、稀土、黄金均需至少 5,000'
 return '消耗驻军五类资源各 5,000，剩余资源与部队、军官全部转入新城'
}

function collectingGarrison(w: WildlandInfo): WildlandGarrison | undefined {
 return w.garrison.find(g => g.collecting)
}

function liveElapsedSec(g?: WildlandGarrison | null): number {
 const c = g?.collect
 if (!c) return 0
 if (!c.startAt) return c.elapsedSec ?? 0
 return Math.max(0, Math.floor((nowMs.value - c.startAt) / 1000))
}

function collectDuration(sec: number) {
 const h = Math.floor(sec / 3600)
 const m = Math.floor((sec % 3600) / 60)
 const s = Math.floor(sec % 60)
 if (h > 0) return `${h}小时${m}分${String(s).padStart(2, '0')}秒`
 if (m > 0) return `${m}分${String(s).padStart(2, '0')}秒`
 return `${s}秒`
}

function collectInfoOf(w: WildlandInfo) {
 const g = collectingGarrison(w)
 const c = g?.collect
 if (!g || !c) return null
 const elapsed = liveElapsedSec(g)
 const total = c.projectedTotal
 ?? Math.floor(0.01 * 8 * c.W * c.L * (1 + (c.Lg ?? 0) * 0.02) * c.R)
 const per = c.projectedPer ?? (c.N > 0 ? Math.floor(total / c.N) : 0)
 const keys = c.keys?.length
 ? c.keys
 : (['food', 'stone', 'oil', 'rare'] as const).filter(k => (w.bonus[k] ?? 0) > 0)
 return {
 g, c, elapsed, total, per, keys,
 progress: Math.min(100, (elapsed / (8 * 3600)) * 100),
 capped: elapsed >= 8 * 3600,
 rows: keys.map(k => ({
 key: k,
 id: RES_ID[k] ?? 6,
 label: RES_LABEL[k] ?? k,
 amount: per,
 current: c.N > 0 ? Math.floor(c.credited / c.N) : 0
 }))
 }
}

function collectMilestonesOf(w: WildlandInfo) {
 const info = collectInfoOf(w)
 const hours = info ? info.elapsed / 3600 : 0
 return [
 { at: 8, title: '8h', text: '第 1 次判定 · 20%', done: hours >= 8 },
 { at: 16, title: '16h', text: '第 2 次判定 · 20%', done: hours >= 16 },
 { at: 24, title: '24h', text: '第 3 次判定 · 20%（全不中才兜底 1 颗）', done: hours >= 24 }
 ]
}

function collectElapsedOf(w: WildlandInfo) { return collectInfoOf(w)?.elapsed ?? 0 }
function collectTotalOf(w: WildlandInfo) { return collectInfoOf(w)?.total ?? 0 }
function collectRowsOf(w: WildlandInfo) { return collectInfoOf(w)?.rows ?? [] }
function collectProgressOf(w: WildlandInfo) { return collectInfoOf(w)?.progress ?? 0 }
function collectCappedOf(w: WildlandInfo) {
 return !!collectInfoOf(w)?.capped
}
function collectCreditedOf(w: WildlandInfo) {
 return collectingGarrison(w)?.collect?.credited ?? 0
}

function jewelCandidatesOf(w: WildlandInfo) {
 return w.jewelCandidates ?? []
}

function nextJewelOf(w: WildlandInfo) {
 const elapsed = collectElapsedOf(w)
 const next = [8, 16, 24].find(h => elapsed < h * 3600)
 if (next == null) return '已满 24h：3 次判定封顶；若 3 次全不中，才补 1 颗随机兜底'
 return `下一次判定在 ${next}h，还需 ${collectDuration(next * 3600 - elapsed)}`
}

function locate(w: WildlandInfo) {
 router.push({ path: '/map', query: { x: String(w.x), y: String(w.y) } })
}

function maxCargo(k: string): number {
 return Math.max(0, Number(prod.value?.resources?.[k as 'food' | 'stone' | 'oil' | 'rare' | 'gold'] ?? 0))
}

async function refreshOpMarch() {
 opMarch.value = null
 if (!opOpen.value || opType.value !== 4 || !opTarget.value || totalSel.value <= 0) return
 const units: Record<string, number> = {}
 for (const [k, v] of Object.entries(sel.value)) if (Number(v) > 0) units[k] = Number(v)
 try {
 opMarch.value = await expeditionApi.preview({
 cityId: opTarget.value.cityId, toTileId: opTarget.value.tileId, units
 })
 } catch { /* 预览失败不阻断，提交时后端仍会校验 */ }
}

const cargoOver = computed(() =>
 opType.value === 4 && !!opMarch.value && cargoTotal.value > opMarch.value.carry)

async function loadProd(cityId: number) {
 prodLoading.value = true
 try {
 prod.value = await productionApi.view(cityId)
 } catch (e: any) {
 opErr.value = e?.message ?? '本城部队/资源加载失败'
 } finally {
 prodLoading.value = false
 }
}

async function loadOfficers(cityId: number) {
 officers.value = []
 try {
 const staff = await officerApi.staff(cityId)
 officers.value = staff.officers.filter(o => !o.mayor)
 } catch {
 officers.value = []
 }
}

function busyText(o: OfficerInfo) {
  if (!o.busy) return ''
  return `（繁忙：${o.busyInfo?.label || '任务中'}）`
}

function openOp(w: WildlandInfo, type: OpType) {
 if (type === 5 && !w.hasGarrison) {
 error.value = '该野地还没有驻军，请先用「派遣」派兵过去'
 return
 }
 opTarget.value = w
 opType.value = type
 opOpen.value = true
 opErr.value = ''
 sel.value = {}
 cargo.value = { food: 0, stone: 0, oil: 0, rare: 0, gold: 0 }
 opMarch.value = null
 officerId.value = null
 void loadOfficers(w.cityId)
 void loadProd(w.cityId)
}

function closeOp() {
 opOpen.value = false
 opTarget.value = null
 opMarch.value = null
}

watch([sel, opTarget, officerId], () => { void refreshOpMarch() }, { deep: true })

function maxOut(id: number, owned: number) {
 sel.value[id] = owned
}

async function submitOp() {
 if (!opTarget.value) return
 if (totalSel.value <= 0) {
 opErr.value = '请选择至少一个兵种'
 return
 }
 if (opType.value === 5 && cargoTotal.value <= 0) {
 opErr.value = '运输任务至少要选择一种资源'
 return
 }
 if (opType.value === 4) {
 await refreshOpMarch()
 if (opMarch.value && cargoTotal.value > opMarch.value.carry) {
 opErr.value = `派遣携带资源超过部队可用载重：可用 ${opMarch.value.carry.toLocaleString()}，携带 ${cargoTotal.value.toLocaleString()}`
 return
 }
 }
 const units: Record<string, number> = {}
 for (const [k, v] of Object.entries(sel.value)) if (Number(v) > 0) units[k] = Number(v)
 const body: any = {
 type: opType.value,
 cityId: opTarget.value.cityId,
 toTileId: opTarget.value.tileId,
 units,
 idempotentKey: `${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
 }
 if (opType.value === 4 || opType.value === 5) {
 const payload = Object.fromEntries(
 Object.entries(cargo.value).filter(([, v]) => Number(v) > 0).map(([k, v]) => [k, Number(v)]))
 if (Object.keys(payload).length) body.cargo = payload
 }
 if (officerId.value) body.officerId = officerId.value
 opBusy.value = true
 opErr.value = ''
 try {
 const data = await expeditionApi.create(body)
 notice.value = data.duplicate
 ? '重复提交已被幂等拦截'
 : `${opMeta.value.name}已出发，预计 ${new Date(data.arriveAt!).toLocaleTimeString()} 抵达`
 opOpen.value = false
 opTarget.value = null
 await load()
 } catch (e: any) {
 opErr.value = e?.message ?? `${opMeta.value.name}失败`
 } finally {
 opBusy.value = false
 }
}

function openCollect(w: WildlandInfo) {
 if (!w.hasGarrison) {
 error.value = '该野地还没有驻军，请先用「派遣」派兵过去'
 return
 }
 const g = w.garrison[0]
 if (!g) return
 collectTarget.value = w
 collectG.value = g
 collectOfficerId.value = g.officer?.id ?? null
 collectErr.value = ''
 collectOpen.value = true
}

function closeCollect() {
 collectOpen.value = false
 collectTarget.value = null
 collectG.value = null
}

async function submitCollect() {
 if (!collectTarget.value || !collectG.value) return
 if (collectG.value.officer && !collectOfficerId.value) {
 collectErr.value = '该驻军有驻扎军官，必须勾选该军官后再开始采集'
 return
 }
 collectBusy.value = true
 collectErr.value = ''
 try {
 await wildlandApi.startCollect(collectTarget.value.tileId, collectG.value.expeditionId,
 collectOfficerId.value)
 notice.value = collectG.value.officer
 ? `采集已开始：负责军官 ${collectG.value.officer.name}（后勤 ${collectG.value.officer.logi}，产量 ×${(1 + collectG.value.officer.logi * 0.02).toFixed(2)}）`
 : '采集已开始：未指派军官（后勤 ×1.0）'
 closeCollect()
 await load()
 } catch (e: any) {
 collectErr.value = e?.message ?? '开始采集失败'
 } finally {
 collectBusy.value = false
 }
}

/** 12.2：用后端返回的真实时长与逐次判定明细逐条播放，不再用前端快照推算次数。 */
function showSlot(result: CollectStopResult) {
 slotRewards.value = (result.jewels ?? []) as JewelReward[]
 slotElapsedHours.value = result.jewelElapsedHours ?? 0
 slotRollCount.value = result.jewelRollCount ?? 0
 slotHitCount.value = result.jewelHitCount ?? 0
 slotRollDetails.value = result.jewelRolls ?? []
 slotGuaranteed.value = !!result.jewelGuaranteed
 slotGuaranteedJewel.value = result.jewelGuaranteedJewel ?? null
 slotOpen.value = true
 slotRevealed.value = 0
 slotSpinning.value = slotRollCount.value > 0
 if (slotTimer.value !== null) window.clearInterval(slotTimer.value)

 if (slotSpinning.value) {
 // 每 750ms 揭晓一次判定，让「摇三次」可见
 slotTimer.value = window.setInterval(() => {
 slotRevealed.value++
 if (slotRevealed.value >= slotRollCount.value) {
 window.clearInterval(slotTimer.value!)
 slotTimer.value = null
 slotSpinning.value = false
 }
 }, 750)
 } else {
 slotTimer.value = null
 }
}

function closeSlot() {
 if (slotSpinning.value) {
 // 允许跳过动画：立即揭晓全部
 if (slotTimer.value !== null) window.clearInterval(slotTimer.value)
 slotTimer.value = null
 slotRevealed.value = slotRollCount.value
 slotSpinning.value = false
 return
 }
 slotOpen.value = false
}

function revealedRolls() {
 return slotRollDetails.value.slice(0, slotRevealed.value)
}

onUnmounted(() => {
 if (slotTimer.value !== null) window.clearInterval(slotTimer.value)
 if (clockTimer !== null) window.clearInterval(clockTimer)
})

async function stopCollect(w: WildlandInfo) {
 const g = collectingGarrison(w)
 if (!g) return
 busy.value = `collect-${w.tileId}`
 error.value = ''
 try {
 const data = await wildlandApi.stopCollect(w.tileId, g.expeditionId)
 const r = (data as any).resources
 const jewels = (data.jewels ?? []) as JewelReward[]
 const jewelText = jewels.length
 ? `；珠宝 +${jewels.map(j => `${j.name}×${j.count}`).join(' ')}`
 : `；${data.jewelRollCount} 次判定未命中，无珠宝`
 notice.value = (r
 ? `采集已停止，资源留在驻军携带池：${(['food','stone','oil','rare','gold'] as const).filter(k => (r[k] ?? 0) > 0).map(k => `${RES_LABEL[k]} ${(r[k] ?? 0).toLocaleString()}`).join(' · ') || '无'}`
 : '采集已停止，资源留在驻军携带池') + jewelText
 await load()
 showSlot(data)
 } catch (e: any) {
 error.value = e?.message ?? '停止采集失败'
 } finally {
 busy.value = ''
 }
}

async function recall(w: WildlandInfo) {
 if (!w.garrison.length) return
 const ids = w.garrison.map(g => g.expeditionId)
 const collecting = isCollecting(w)
 const cg = collectingGarrison(w)
 const hint = collecting ? '\n\n当前正在采集，会先停止采集并结算资源与珠宝。' : ''
 if (!window.confirm(`召回 (${w.x},${w.y}) 的驻军？部队与携带资源将返回「${w.cityName}」，行军期间占用 1 个指挥部卡槽。${hint}`)) return
 busy.value = `recall-${w.tileId}`
 try {
 let stopData: CollectStopResult | null = null
 if (collecting) stopData = await wildlandApi.stopCollect(w.tileId, cg?.expeditionId)
 for (const id of ids) await expeditionApi.retreat(id)
 const carried = w.garrison.map(g => garrisonResourceText(g)).filter(Boolean).join(' · ')
 const jewels = (stopData?.jewels ?? []) as JewelReward[]
 const jewelText = jewels.length
 ? `；珠宝 +${jewels.map(j => `${j.name}×${j.count}`).join(' ')}`
 : ''
 notice.value = `召回已发起${carried ? `：携带 ${carried}` : ''}。部队、军官与资源将返程至「${w.cityName}」，抵达后自动入库，不会丢失；可在「指挥部」查看返程。${jewelText}`
 await load()
 if (stopData) showSlot(stopData)
 } catch (e: any) {
 error.value = e?.message ?? '召回失败'
 } finally {
 busy.value = ''
 }
}

async function harvestAll() {
  const targets = harvestReady.value
  if (!targets.length || busy.value) return
  const lines = targets.map(w => {
    const info = collectInfoOf(w)
    return `${w.terrainName} (${w.x},${w.y}) · 已采集 ${collectDuration(info?.elapsed ?? 0)}`
  })
  if (!window.confirm(`一键收获 ${targets.length} 块已满 8 小时的野地？\n\n${lines.join('\n')}\n\n会先停止采集并结算资源/珠宝，再召回该野地全部驻军。`)) return
  busy.value = 'harvest'
  error.value = ''
  let stopped = 0
  let recalled = 0
  const failed: string[] = []
  const gain: Record<string, number> = {}
  const jewels = new Map<string, JewelReward>()
  for (const w of targets) {
    const g = collectingGarrison(w)
    if (!g) continue
    let data: CollectStopResult
    try {
      data = await wildlandApi.stopCollect(w.tileId, g.expeditionId)
    } catch (e: any) {
      failed.push(`(${w.x},${w.y}) 停止采集失败：${e?.message ?? '未知错误'}`)
      continue
    }
    stopped++
    const resources = (data as any).resources as Record<string, number> | undefined
    if (resources) {
      for (const k of RES_KEYS) {
        if ((resources[k] ?? 0) > 0) gain[k] = (gain[k] ?? 0) + (resources[k] ?? 0)
      }
    }
    for (const j of (data.jewels ?? []) as JewelReward[]) {
      const prev = jewels.get(j.name)
      if (prev) prev.count += j.count
      else jewels.set(j.name, { ...j })
    }
    try {
      for (const gg of w.garrison) {
        await expeditionApi.retreat(gg.expeditionId)
        recalled++
      }
    } catch (e: any) {
      failed.push(`(${w.x},${w.y}) 召回失败：${e?.message ?? '未知错误'}`)
    }
  }
  await load()
  const gainText = RES_KEYS
    .filter(k => (gain[k] ?? 0) > 0)
    .map(k => `${RES_LABEL[k]} ${(gain[k] ?? 0).toLocaleString()}`)
    .join(' · ')
  const jewelText = [...jewels.values()].map(j => `${j.name}×${j.count}`).join(' ')
  const summary = `一键收获完成：停止采集 ${stopped} 块，召回驻军 ${recalled} 支${gainText ? `；结算资源 ${gainText}` : ''}${jewelText ? `；珠宝 ${jewelText}` : ''}。资源在驻军携带池中，随返程抵达城市后入库。`
  if (failed.length) {
    error.value = `${summary} 失败 ${failed.length} 项：${failed.join('；')}`
    notice.value = ''
  } else {
    notice.value = summary
  }
  busy.value = ''
}

async function foundCity(w: WildlandInfo) {
 if (w.terrain !== 1) {
 error.value = '只有平原可以建城'
 return
 }
 if (!w.hasGarrison) {
 error.value = '建城需要先在平原野地驻扎部队，并携带五类资源各 5,000（含黄金）'
 return
 }
 if (!w.garrison.some(g => FOUND_RESOURCES.every(k => (g.resources[k] ?? 0) >= 5_000))) {
 error.value = '驻军携带的粮食、矿产、石油、稀土、黄金均需至少 5,000'
 return
 }
 const name = window.prompt('新城名称', `新城${w.x}·${w.y}`)
 if (name === null) return
 if (!name.trim()) {
 error.value = '请填写新城名称'
 return
 }
 if (!window.confirm(`在 (${w.x},${w.y}) 建立「${name.trim()}」？\n\n将消耗驻军携带的粮食、矿产、石油、稀土、黄金各 5,000；剩余资源、驻军部队与军官全部转入新城。`)) return
 busy.value = `found-${w.tileId}`
 error.value = ''
 try {
 const data = await wildlandApi.foundCity(w.tileId, {
 name: name.trim(), troopAbbr: name.trim().slice(0, 2)
 })
 const left = FOUND_RESOURCES.map(k => `${RES_LABEL[k]} ${data[k].toLocaleString()}`).join(' · ')
 const troopTotal = Object.values(data.troops ?? {}).reduce((n, c) => n + c, 0)
 notice.value = `新城「${data.name}」已建立：1 级市政中心、人口 100；扣除建城消耗后资源 ${left}；驻军 ${troopTotal.toLocaleString()} 兵与军官已转入新城`
 window.dispatchEvent(new Event('ag:rank-changed'))
 await store.refresh()
 await load()
 } catch (e: any) {
 error.value = e?.message ?? '建城失败'
 } finally {
 busy.value = ''
 }
}

async function abandon(w: WildlandInfo) {
 if (w.hasGarrison) {
 error.value = '该野地仍有驻军，请先召回驻军后再放弃'
 return
 }
 if (!window.confirm(`放弃 (${w.x},${w.y}) 的 Lv${w.level} ${w.terrainName}？\n\n放弃后立即变为无主地块，加成失效、名额释放，且不返还投入。`)) return
 busy.value = `abandon-${w.tileId}`
 try {
 await wildlandApi.abandon(w.tileId)
 await load()
 } catch (e: any) {
 error.value = e?.message ?? '放弃失败'
 } finally {
 busy.value = ''
 }
}

onMounted(async () => {
 nowMs.value = Date.now()
 clockTimer = window.setInterval(() => { nowMs.value = Date.now() }, 1000)
 await store.refresh()
 await load()
})
</script>

<template>
 <div class="page-hero">
 <div class="page-hero-icon"><GameIcon kind="nav" :id="5" :size="26" /></div>
 <div>
 <div class="page-title">我的野地</div>
 <div class="page-sub">已占领地块的持续资源加成只看归属；派遣、运输、采集可直接在下方操作</div>
 </div>
 <div class="page-hero-actions">
 <select v-model.number="cityFilter" class="form-select form-select-sm" style="width:auto">
 <option :value="0">全部城市（{{ view?.total ?? 0 }}）</option>
 <option v-for="c in view?.cities ?? []" :key="c.id" :value="c.id">
 {{ c.name }}（{{ c.count }}）
 </option>
 </select>
 <button class="btn btn-sm btn-success"
 :disabled="!harvestReady.length || !!busy"
 :title="harvestReady.length ? '停止满8小时采集并召回全部驻军' : '暂无可收获的野地（需采集满8小时）'"
 @click="harvestAll">
 ⚡ 一键收获<span v-if="harvestReady.length"> ({{ harvestReady.length }})</span>
 </button>
 <button class="btn btn-sm btn-outline-secondary" @click="openLogs">摇奖记录</button>
 <button class="btn btn-sm btn-outline-secondary" :disabled="loading" @click="load">刷新</button>
 </div>
 </div>

 <div class="card">
 <div class="card-body">
 <div v-if="error" class="alert alert-danger py-2 small">{{ error }}</div>
 <div v-if="notice" class="alert alert-success py-2 small">{{ notice }}</div>
 <div v-if="loading" class="text-center py-5">加载中…</div>

 <template v-else-if="view">
 <div class="d-flex flex-wrap gap-2 mb-3">
 <span class="badge text-bg-primary">共 {{ view.total }} 块</span>
 <button v-for="c in sortedCities" :key="c.id" type="button" class="badge city-badge"
 :class="{ active: cityFilter === c.id }"
 @click="cityFilter = cityFilter === c.id ? 0 : c.id">
 {{ c.name }}：{{ c.count }}/{{ c.cap }}（市政中心 {{ c.townhallLevel }} 级）
 </button>
 <span v-if="cityFilter" class="badge text-bg-secondary">当前显示 {{ filteredWildlands.length }} 块</span>
 </div>

 <div v-if="!view.wildlands.length" class="alert alert-secondary py-4 text-center">
 还没有已占领野地。去「世界地图」侦查、掠夺或征服一块野地吧。
 </div>
 <div v-else-if="!filteredWildlands.length" class="alert alert-secondary py-4 text-center">
 当前筛选城市暂无已占领野地。
 </div>

 <div v-else class="row g-3">
 <div v-for="w in filteredWildlands" :key="w.tileId" class="col-md-6 col-xl-4">
 <div class="card h-100 wild-card">
 <div class="card-header py-2 d-flex align-items-center">
 <strong>{{ w.terrainName }}</strong>
 <span class="badge text-bg-secondary ms-2">Lv{{ w.level }}</span>
 <span class="text-muted small ms-auto">({{ w.x }}, {{ w.y }})</span>
 </div>
 <div class="card-body py-2">
 <div class="small text-muted mb-2">归属：{{ w.cityName }} · 城市 #{{ w.cityId }}</div>
 <div class="small mb-2" :class="w.level <= 1 ? 'text-muted' : 'text-warning'">{{ decayLabel(w) }}</div>

 <div class="mb-2">
 <span v-for="b in bonusRows(w)" :key="b.key" class="badge text-bg-success bonus-chip me-1 mb-1">
 <GameIcon kind="resources" :id="RES_ID[b.key]" :size="14" /> {{ b.label }} +{{ b.pct }}%
 </span>
 <span v-if="!bonusRows(w).length" class="small text-muted">该地形无资源加成</span>
 </div>

 <div v-if="w.hasGarrison" class="garrison-box mb-2">
 <div class="small fw-bold mb-1">驻军（{{ w.garrison.length }} 支）</div>
 <div v-for="g in w.garrison" :key="g.expeditionId" class="small mb-1">
 <span class="text-info">共 <GameNumber :value="totalUnits(g)" /> 兵</span>
 <span class="text-muted"> · </span>
 <span v-for="u in g.units" :key="u.unitType" class="me-2 d-inline-flex align-items-center gap-1">
 <GameIcon kind="troops" :id="u.unitType" :size="16" /> {{ u.name }}×<GameNumber :value="u.count" />
 </span>
 <div v-if="g.officer" class="text-info">驻扎军官：{{ g.officer.name }} · 后勤 {{ g.officer.logi }}</div>
 <div v-if="garrisonResourceRows(g).length" class="text-warning">
 携带：
 <span v-for="r in garrisonResourceRows(g)" :key="r.key" class="gr-chip">
 <GameIcon kind="resources" :id="RES_ID[r.key]" :size="14" /> {{ r.label }} <GameNumber :value="r.amount" />
 </span>
 </div>
 </div>
 </div>
 <div v-else class="small text-muted mb-2">无驻军（野地加成仍然生效）</div>

 <div class="d-flex flex-wrap gap-1">
 <button class="btn btn-sm btn-outline-secondary action-btn" @click="locate(w)">查看地图</button>
 <button class="btn btn-sm btn-outline-primary action-btn" @click="openOp(w, 4)">派遣</button>
 <button class="btn btn-sm btn-outline-success action-btn" :disabled="!w.hasGarrison"
 :title="w.hasGarrison ? '' : '先派遣驻军'" @click="openOp(w, 5)">运输</button>
 <button v-if="!isCollecting(w)" class="btn btn-sm btn-outline-warning action-btn"
 :disabled="!w.hasGarrison" :title="w.hasGarrison ? '' : '先派遣驻军'"
 @click="openCollect(w)">采集</button>
 <button v-else class="btn btn-sm btn-outline-warning action-btn"
 :disabled="busy === `collect-${w.tileId}`" @click="stopCollect(w)">
 {{ busy === `collect-${w.tileId}` ? '结算中…' : '停止采集' }}
 </button>
 <button v-if="w.terrain === 1" class="btn btn-sm btn-outline-warning action-btn"
 :disabled="!canFoundCity(w) || busy === `found-${w.tileId}`"
 :title="foundCityHint(w)"
 @click="foundCity(w)">
 {{ busy === `found-${w.tileId}` ? '建城中…' : '建城' }}
 </button>
 <button v-if="w.hasGarrison" class="btn btn-sm btn-outline-info action-btn"
 :disabled="busy === `recall-${w.tileId}`" @click="recall(w)">
 {{ busy === `recall-${w.tileId}` ? '召回中…' : '召回驻军' }}
 </button>
 <button class="btn btn-sm btn-outline-danger action-btn"
 :disabled="w.hasGarrison || busy === `abandon-${w.tileId}`"
 :title="w.hasGarrison ? '请先召回驻军' : ''" @click="abandon(w)">
 {{ busy === `abandon-${w.tileId}` ? '放弃中…' : '放弃' }}
 </button>
 </div>
 <div v-if="!w.hasGarrison" class="small text-muted mt-1">
 运输/采集不可用：请先「派遣」驻军。
 </div>
 <div v-else-if="isCollecting(w)" class="collect-panel mt-2">
 <div class="d-flex flex-wrap justify-content-between align-items-center gap-1">
 <span class="collect-clock">
 时间 已采集 <strong>{{ collectDuration(collectElapsedOf(w)) }}</strong>
 <span v-if="collectCappedOf(w)" class="text-warning">（资源已封顶）</span>
 </span>
 <span class="collect-estimate">
 满 8h 预计 <strong><GameNumber :value="collectTotalOf(w)" /></strong>
 </span>
 </div>
 <div class="progress collect-progress mt-1">
 <div class="progress-bar bg-warning"
 :style="{ width: collectProgressOf(w) + '%' }"></div>
 </div>
 <div class="small text-muted mt-1">
 已入池 <GameNumber :value="collectCreditedOf(w)" /> / 预计 <GameNumber :value="collectTotalOf(w)" />
 </div>
 <div class="collect-res-row mt-1">
 <span v-for="r in collectRowsOf(w)" :key="r.key" class="collect-res">
 <GameIcon kind="resources" :id="r.id" :size="14" /> {{ r.label }} 约 <GameNumber :value="r.amount" />
 <span class="text-muted">（已入 <GameNumber :value="r.current" />）</span>
 </span>
 </div>

 <div class="jewel-preview mt-2">
 <div class="small fw-bold">珠宝判定</div>
 <div class="collect-milestones">
 <span v-for="m in collectMilestonesOf(w)" :key="m.at"
 class="milestone" :class="{ done: m.done }">
 {{ m.done ? '✓' : '待' }} {{ m.title }} {{ m.text }}
 </span>
 </div>
 <div class="small text-warning mt-1">{{ nextJewelOf(w) }}</div>
 <div v-if="jewelCandidatesOf(w).length" class="small text-muted mt-1">
 可能珠宝：
 <span v-for="j in jewelCandidatesOf(w)" :key="j.type" class="jewel-chip"
 :title="j.desc"><GameIcon kind="jewels" :id="j.type" :size="20" /> {{ j.name }}</span>
 </div>
 <div v-else class="small text-muted mt-1">该地形没有可产出珠宝。</div>
 <div class="small text-muted mt-1">
 满 8h 起判定，满 24h 必得 1 颗，最多 4 颗；停止或召回时一次性结算。
 </div>
 </div>

 <div v-if="collectingGarrison(w)?.collect?.officerName" class="small text-info mt-1">
 负责军官：{{ collectingGarrison(w)?.collect?.officerName }}（后勤 {{ collectingGarrison(w)?.collect?.Lg }}）。
 </div>
 </div>
 <div v-else class="small text-muted mt-1">
 采集可用：直接使用驻军开始计时，不需要从城市再派兵。
 </div>
 </div>
 </div>
 </div>
 </div>

 <div class="small text-muted mt-3">
 派遣/运输在本页弹窗内完成；采集直接使用驻军开始计时，不需要从城市派兵。
 采集资源按秒进入驻军携带池，停止采集后仍留在池里，召回时一并带回城市。
 放弃会立即失去该地块加成并释放名额，驻军需先召回。
 </div>
 </template>
 </div>

 <!-- 页内派遣/运输/采集 -->
 <div v-if="opOpen && opTarget" class="overlay" @click.self="closeOp">
 <div class="dialog" style="max-width: 620px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">{{ opMeta.name }}</strong>
 <span class="text-muted small ms-2">目标 ({{ opTarget.x }}, {{ opTarget.y }}) · {{ opTarget.terrainName }} Lv{{ opTarget.level }}</span>
 <button class="btn-close ms-auto" @click="closeOp"></button>
 </div>
 <div class="alert alert-secondary py-2 small">{{ opMeta.hint }}</div>

 <div class="small text-muted mb-1">
 归属城市：{{ opTarget.cityName }} · 城市 #{{ opTarget.cityId }}
 <span v-if="(opType === 4 || opType === 5) && prod"> · 城市资源：
 <span v-for="k in RES_KEYS" :key="k" class="gr-chip">
 <GameIcon kind="resources" :id="RES_ID[k]" :size="14" /> <GameNumber :value="maxCargo(k)" />
 </span>
 </span>
 </div>

 <div v-if="prodLoading" class="small text-muted py-2">正在读取本城部队与资源…</div>
 <template v-else>
 <div class="fw-bold small mt-2 mb-1">编成（只可用本城存量）</div>
 <div v-if="!ownedTroops.length" class="alert alert-warning py-2 small">本城没有存量部队，先去「我的部队」征兵。</div>
 <div v-for="t in ownedTroops" :key="t.id" class="d-flex align-items-center gap-2 mb-1 small">
 <span style="min-width: 130px">{{ t.name }} <span class="text-muted">×<GameNumber :value="t.owned" /></span></span>
 <input v-model.number="sel[t.id]" type="number" min="0" :max="t.owned"
 class="form-control form-control-sm" style="width: 100px" />
 <button class="btn btn-sm btn-outline-secondary py-0" @click="maxOut(t.id, t.owned)">全派</button>
 </div>

 <template v-if="opType === 4 || opType === 5">
 <div class="fw-bold small mt-3 mb-1">
 {{ opType === 4 ? '携带资源（可选，抵达后进入驻军携带池）' : '运输资源（卸到目的地驻军携带池）' }}
 </div>
 <div v-for="k in RES_KEYS" :key="k" class="d-flex align-items-center gap-2 mb-1 small">
 <span style="min-width: 100px" class="d-inline-flex align-items-center gap-1"><GameIcon kind="resources" :id="RES_ID[k]" :size="16" /> {{ RES_LABEL[k] }}</span>
 <input v-model.number="cargo[k]" type="number" min="0" :max="maxCargo(k)"
 class="form-control form-control-sm" style="width: 130px" />
 <span class="text-muted">库存 <GameNumber :value="maxCargo(k)" /></span>
 <button class="btn btn-sm btn-outline-secondary py-0" @click="cargo[k] = maxCargo(k)">全部</button>
 </div>
 <div class="small text-muted">
 合计 <GameNumber :value="cargoTotal" />；{{ opType === 5 ? '运输队兵力仍需选择。' : '不选资源则只派兵驻守。' }}
 </div>
 <div v-if="opType === 4" class="small mt-1" :class="cargoOver ? 'text-danger fw-bold' : 'text-muted'">
 {{ opMarch ? '可用载重 ' : '选择部队后计算可用载重' }}<GameNumber v-if="opMarch" :value="opMarch.carry" />；已携带 <GameNumber :value="cargoTotal" />
 <template v-if="cargoOver"> — 超出可用载重，请减少资源或增加部队</template>
 </div>
 <div v-if="opType === 4 && opMarch" class="small text-muted mt-1">
 时间预计行军 {{ Math.ceil(opMarch.marchSec / 60) }} 分钟；油耗 {{ opMarch.oilCost }}；己方目的地时间与油耗均 ×0.5
 </div>
 </template>

 <div class="fw-bold small mt-3 mb-1">带队军官（可空）</div>
 <div class="d-flex flex-wrap gap-1">
 <button type="button" class="btn btn-sm" :class="officerId === null ? 'btn-primary' : 'btn-outline-secondary'"
 @click="officerId = null">不指派</button>
 <button v-for="o in officers" :key="o.id" type="button" class="btn btn-sm"
 :class="officerId === o.id ? 'btn-primary' : 'btn-outline-secondary'"
 :disabled="o.busy" :title="o.busy ? busyText(o) : ''"
 @click="officerId = o.id">
 {{ o.name }} · 后勤 {{ o.logi }}<span v-if="o.busy" class="small">（繁忙）</span>
 </button>
 </div>
 <div v-if="!officers.length" class="small text-muted mt-1">本城参谋部没有在编军官，可不选。</div>
 <div v-else class="small text-muted mt-1">点选带队军官（后勤加快运输/派遣速度）；灰色=繁忙，悬停查看原因。</div>

 <div v-if="opErr" class="alert alert-danger py-1 small mt-2">{{ opErr }}</div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" @click="closeOp">取消</button>
 <button class="btn btn-primary btn-sm"
 :disabled="opBusy || totalSel <= 0 || (opType === 5 && cargoTotal <= 0) || cargoOver"
 @click="submitOp">
 {{ opBusy ? '出发中…' : `发起${opMeta.name}` }}
 </button>
 </div>
 </template>
 </div>
 </div>

 <!-- 采集：从驻军选负责军官 -->
 <div v-if="collectOpen && collectTarget && collectG" class="overlay" @click.self="closeCollect">
 <div class="dialog" style="max-width: 520px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">开始采集</strong>
 <span class="text-muted small ms-2">目标 ({{ collectTarget.x }}, {{ collectTarget.y }}) · {{ collectTarget.terrainName }} Lv{{ collectTarget.level }}</span>
 <button class="btn-close ms-auto" @click="closeCollect"></button>
 </div>
 <div class="alert alert-secondary py-2 small">
 采集直接使用该野地驻军，不占指挥部卡槽、不从城市派兵。产量 = 0.01 × 时长 × 驻军总负重 × 野地等级 × (1 + 后勤 × 2%) × 档位，最多 8 小时。
 </div>

 <div class="small mb-2">
 驻军：<GameNumber :value="totalUnits(collectG)" /> 兵 · 携带：
 <span v-for="r in garrisonResourceRows(collectG)" :key="r.key" class="gr-chip">
 <GameIcon kind="resources" :id="RES_ID[r.key]" :size="14" /> {{ r.label }} <GameNumber :value="r.amount" />
 </span>
 <span v-if="!garrisonResourceRows(collectG).length" class="text-muted">无</span>
 </div>

 <div v-if="collectG.officer" class="mb-2">
 <div class="fw-bold small mb-1">驻扎军官（必须勾选）</div>
 <select v-model="collectOfficerId" class="form-select form-select-sm" disabled>
 <option :value="collectG.officer.id">
 {{ collectG.officer.name }} · 后勤 {{ collectG.officer.logi }}（产量 ×{{ (1 + collectG.officer.logi * 0.02).toFixed(2) }}）
 </option>
 </select>
 <div class="small text-muted mt-1">该驻军有驻扎军官，采集必须由该军官负责；后勤在开始采集时写入快照，采集中不可换。</div>
 </div>
 <div v-else class="alert alert-secondary py-2 small">
 该驻军没有驻扎军官，可不选；无军官时后勤按 ×1.0 计算。
 </div>

 <div v-if="collectErr" class="alert alert-danger py-1 small mt-2">{{ collectErr }}</div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-outline-secondary btn-sm" @click="closeCollect">取消</button>
 <button class="btn btn-warning btn-sm" :disabled="collectBusy" @click="submitCollect">
 {{ collectBusy ? '开始中…' : '开始采集' }}
 </button>
 </div>
 </div>
 </div>

 <!-- 珠宝摇奖（12.2）：每满 8h 一次独立 20% 判定，最多 3 次；全不中才补 1 颗随机兜底 -->
 <div v-if="slotOpen" class="overlay" @click.self="closeSlot">
 <div class="slot-dialog">
 <div class="d-flex align-items-center mb-1">
 <strong class="fs-5">珠宝摇奖</strong>
 <button class="btn-close ms-auto" @click="closeSlot"></button>
 </div>
 <div class="slot-meta">
 采集 <b>{{ slotElapsedHours }}</b> 小时 → 共 <b>{{ slotRollCount }}</b> 次独立判定（每满 8h 一次，24h 封顶）
 <span v-if="slotRollCount === 0">：不足 8h，本次无判定</span>
 <span v-else>：命中 {{ slotHitCount }} 次</span>
 </div>

 <div class="roll-list">
 <div v-for="r in slotRollDetails" :key="r.index" class="roll-row"
 :class="{ pending: r.index > slotRevealed, hit: r.index <= slotRevealed && r.hit, miss: r.index <= slotRevealed && !r.hit }">
 <span class="roll-idx">第 {{ r.index }} 次 <small>({{ r.hours }}h)</small></span>
 <span v-if="r.index > slotRevealed" class="roll-val">摇奖中…</span>
 <span v-else-if="r.hit" class="roll-val hit">
 <GameIcon kind="jewels" :id="r.jewel?.type" :size="24" /> ×1
 </span>
 <span v-else class="roll-val miss" title="未命中">✕</span>
 </div>
 <div v-if="!slotRollDetails.length" class="roll-row miss">
 <span class="roll-idx">—</span><span class="roll-val">采集不足 8 小时，无判定</span>
 </div>
 <div v-if="slotGuaranteed" class="roll-row guaranteed"
 :class="{ pending: slotSpinning }">
 <span class="roll-idx">兜底</span>
 <span class="roll-val">
 <template v-if="slotSpinning">等待 3 次判定结果…</template>
 <template v-else>
 <GameIcon v-if="slotGuaranteedJewel" kind="jewels" :id="slotGuaranteedJewel.type" :size="24" /> ×1
 </template>
 </span>
 </div>
 </div>

 <div class="slot-machine" :class="{ spinning: slotSpinning, empty: !slotSpinning && !slotRewards.length }">
 <div class="slot-window">
 <div v-if="slotSpinning" class="slot-strip">
 <GameIcon v-for="(icon, i) in SLOT_STRIP" :key="i" kind="jewels" :id="icon" :size="60" />
 </div>
 <div v-else class="slot-final">
 <GameIcon v-if="slotRewards[0]" kind="jewels" :id="slotRewards[0].type" :size="120" />
 <span v-else>?</span>
 </div>
 </div>
 </div>

 <div v-if="slotSpinning" class="slot-status">逐次揭晓中…（点击收下可跳过）</div>
 <template v-else>
 <div v-if="slotRewards.length" class="slot-result-title">本次共获得</div>
 <div v-if="slotRewards.length" class="slot-rewards">
 <div v-for="(j, i) in slotRewards" :key="i" class="slot-reward">
 <span class="slot-reward-icon"><GameIcon kind="jewels" :id="j.type" :size="34" /></span>
 <span>×{{ j.count }}</span>
 </div>
 </div>
 <div v-else class="slot-status">本次没有掉落珠宝</div>
 <div class="small text-muted mt-2">
 规则：每次判定独立 20%，命中各得 1 颗；满 24h 且 3 次全不中才随机补 1 颗兜底（不是无条件多送 1 颗）。
 </div>
 <div class="d-flex gap-2 mt-3">
 <button class="btn btn-outline-info btn-sm" @click="openLogs">查看摇奖记录</button>
 <button class="btn btn-warning btn-sm flex-grow-1" @click="closeSlot">收下</button>
 </div>
 </template>
 </div>
 </div>

 <!-- 摇奖记录：结算后 collect 标记会被删除，这里是唯一可回溯的逐次判定记录 -->
 <div v-if="logOpen" class="overlay" @click.self="logOpen = false">
 <div class="dialog" style="max-width: 720px">
 <div class="d-flex align-items-center mb-2">
 <strong class="fs-5">采集摇奖记录</strong>
 <button class="btn btn-sm btn-outline-light ms-auto" @click="openLogs">刷新</button>
 <button class="btn-close ms-2" @click="logOpen = false"></button>
 </div>
 <div v-if="logErr" class="alert alert-danger py-1 small">{{ logErr }}</div>
 <div v-if="logLoading" class="text-muted small">加载中…</div>
 <div v-else-if="!logs.length" class="text-muted small">暂无采集结算记录。</div>
 <div v-else class="log-list">
 <div v-for="l in logs" :key="l.id" class="log-card">
 <div class="d-flex flex-wrap gap-2 small">
 <span class="badge text-bg-secondary">地块 {{ l.tileId }}</span>
 <span class="text-muted">{{ fmtLogTime(l.startAt) }} → {{ fmtLogTime(l.endAt) }}</span>
 <b>采集 {{ l.elapsedHours }}h</b>
 <span class="badge" :class="l.rollCount ? 'text-bg-primary' : 'text-bg-secondary'">
 {{ l.rollCount }} 次判定
 </span>
 <span class="badge" :class="l.hitCount ? 'text-bg-success' : 'text-bg-secondary'">
 命中 {{ l.hitCount }}
 </span>
 <span v-if="l.guaranteed" class="badge text-bg-warning">兜底 +1</span>
 </div>
 <div class="roll-list compact mt-1">
 <div v-for="r in (l.detail?.rolls ?? [])" :key="r.index" class="roll-row"
 :class="r.hit ? 'hit' : 'miss'">
 <span class="roll-idx">第 {{ r.index }} 次 <small>({{ r.hours }}h)</small></span>
 <span class="roll-val">
 <template v-if="r.hit"><GameIcon kind="jewels" :id="r.jewel?.type" :size="20" /> ×1</template>
 <template v-else>✕</template>
 </span>
 </div>
 <div v-if="l.guaranteed" class="roll-row guaranteed">
 <span class="roll-idx">兜底</span>
 <span class="roll-val"><GameIcon v-if="l.detail?.guaranteedJewel" kind="jewels" :id="l.detail.guaranteedJewel.type" :size="20" /> ×1</span>
 </div>
 <div v-if="!l.rollCount && !l.guaranteed" class="roll-row miss">
 <span class="roll-idx">—</span><span class="roll-val">不足 8h / 无判定</span>
 </div>
 </div>
 </div>
 </div>
 <div class="small text-muted mt-2">记录由后端在每次停止/召回采集时落库，可核对「60 小时到底摇了几次」。</div>
 </div>
 </div>
 </div>
</template>

<style scoped>
.wild-card { border-color: #2a2f36; }
.city-badge {
 border: 1px solid #34414e;
 background: #18212b;
 color: #c6d5e4;
 padding: .36rem .55rem;
 font-weight: 500;
 cursor: var(--game-cursor-pointer, pointer);
}
.city-badge:hover { border-color: #6286a3; }
.city-badge.active { background: #1f5f8a; border-color: #3b8cbe; color: #fff; }
.garrison-box {
 border: 1px dashed #2a2f36;
 border-radius: 6px;
 padding: 6px 8px;
 background: #1b1f24;
}
.overlay {
 position: fixed; inset: 0; background: rgba(0,0,0,.62);
 display: flex; align-items: center; justify-content: center; z-index: 1050;
}
.dialog {
 background: #1b1f24; border: 1px solid #2a2f36; border-radius: 10px;
 padding: 16px; max-height: 88vh; overflow-y: auto; width: 92%;
}
.slot-dialog {
 background: #1b1f24;
 border: 1px solid #4b3f1f;
 border-radius: 14px;
 padding: 18px;
 width: min(92%, 380px);
 text-align: center;
 cursor: var(--game-cursor-default, default);
 box-shadow: 0 0 28px rgba(255, 193, 7, 0.18);
}
.slot-meta { font-size: 0.78rem; color: #8b939d; margin-bottom: 10px; }
.roll-list { display: flex; flex-direction: column; gap: 4px; margin-bottom: 12px; }
.roll-list.compact { margin-bottom: 0; }
.roll-row {
 display: flex; align-items: center; justify-content: space-between;
 border: 1px solid #2a2f36; border-radius: 6px; padding: 5px 9px;
 font-size: .8rem; background: #1b1f24;
}
.roll-row.hit { border-color: rgba(110,231,160,.45); background: rgba(110,231,160,.08); }
.roll-row.miss { opacity: .72; }
.roll-row.guaranteed { border-color: #ffc107; background: rgba(255,193,7,.1); }
.roll-row.pending { opacity: .45; }
.roll-idx { color: #8b939d; }
.roll-idx small { font-size: .7rem; }
.roll-val.hit, .roll-row.hit .roll-val { color: #6ee7a0; font-weight: 700; }
.roll-val.miss, .roll-row.miss .roll-val { color: #8b939d; }
.log-list { max-height: 60vh; overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
.log-card { border: 1px solid #2a2f36; border-radius: 8px; padding: 8px 10px; background: #1b1f24; }
.slot-machine {
 width: 136px;
 height: 136px;
 margin: 0 auto;
 border: 2px solid #ffc107;
 border-radius: 18px;
 background: radial-gradient(circle at 50% 40%, #3b3018, #141414 70%);
 overflow: hidden;
 box-shadow: inset 0 0 22px rgba(255, 193, 7, 0.18);
}
.slot-machine.spinning {
 animation: slot-pulse 0.45s ease-in-out infinite alternate;
}
.slot-machine.empty { filter: grayscale(0.85); border-color: #555c63; }
.slot-window {
 height: 100%;
 display: flex;
 align-items: center;
 justify-content: center;
 overflow: hidden;
}
.slot-strip {
 display: flex;
 flex-direction: column;
 align-items: center;
 gap: 8px;
 padding: 8px 0;
 animation: slot-spin 0.42s linear infinite;
}
.slot-strip .game-icon { flex: none; width: 60px; height: 60px; }
.slot-final { font-size: 3.6rem; line-height: 1; }
.slot-status { margin-top: 10px; color: #ffc107; font-size: 0.85rem; }
.slot-result-title { margin-top: 10px; color: #ffc107; font-weight: 700; font-size: 0.9rem; }
.slot-rewards {
 display: flex;
 flex-direction: column;
 gap: 6px;
 margin-top: 8px;
 max-height: 132px;
 overflow-y: auto;
}
.slot-reward {
 display: flex;
 align-items: center;
 justify-content: center;
 gap: 8px;
 padding: 5px 8px;
 border: 1px solid #4b3f1f;
 border-radius: 8px;
 background: #221f16;
 font-size: 0.88rem;
 color: #ffd76a;
}
.slot-reward-icon { font-size: 1.3rem; }
.collect-panel {
 border: 1px solid #5a4a1f;
 border-radius: 8px;
 padding: 8px;
 background: #1f1c13;
}
.collect-clock, .collect-estimate { font-size: 0.8rem; color: #ced4da; }
.collect-clock strong, .collect-estimate strong { color: #ffc107; }
.collect-progress { height: 6px; background: #343a40; }
.collect-res-row { display: flex; flex-wrap: wrap; gap: 8px; }
.bonus-chip, .gr-chip, .collect-res { display: inline-flex; align-items: center; gap: 3px; }
.collect-res {
 font-size: 0.75rem;
 color: #ffd76a;
 background: #221f16;
 border: 1px solid #4b3f1f;
 border-radius: 5px;
 padding: 2px 6px;
}
.jewel-preview {
 border-top: 1px dashed #4b3f1f;
 padding-top: 6px;
}
.collect-milestones { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; }
.milestone {
 font-size: 0.7rem;
 color: #8b939d;
 border: 1px solid #2a2f36;
 border-radius: 999px;
 padding: 2px 6px;
}
.milestone.done {
 color: #6ee7a0;
 border-color: #2f5f3f;
 background: #14251b;
}
.jewel-chip {
 display: inline-block;
 margin-right: 6px;
 color: #ffd76a;
 cursor: help;
}
@keyframes slot-spin {
 from { transform: translateY(0); }
 to { transform: translateY(-532px); }
}
@keyframes slot-pulse {
 from { box-shadow: inset 0 0 22px rgba(255, 193, 7, 0.18), 0 0 0 rgba(255, 193, 7, 0); }
 to { box-shadow: inset 0 0 30px rgba(255, 193, 7, 0.35), 0 0 18px rgba(255, 193, 7, 0.35); }
}
</style>
