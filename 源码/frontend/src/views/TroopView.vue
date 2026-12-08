<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { expeditionApi, formationApi, officerApi, productionApi, type FormationInfo, type FormationView, type HqExpedition, type OfficerInfo, type ProductionView } from '@/api/game'
import { useCityStore } from '@/stores/city'
import AccelDialog from '@/components/AccelDialog.vue'
import GameIcon from '@/components/GameIcon.vue'
import GameNumber from '@/components/GameNumber.vue'
import RaceBonusHint from '@/components/RaceBonusHint.vue'

// 指挥部：全部城市的卡槽、在途/驻扎部队，按城市分组聚合，可筛选。
const store = useCityStore()
interface HqCityGroup {
 id: number
 name: string
 hqLevel: number
 slots: number
 occupied: number
 expeditions: HqExpedition[]
 busyOfficers: OfficerInfo[]
}
const groups = ref<HqCityGroup[]>([])
const army = ref<ProductionView | null>(null)
const cityFilter = ref(0)
const err = ref('')
const actErr = ref('')
const now = ref(Date.now())
const accel = ref<{ cityId: number; targetType: string; targetId: number; label: string; finishAt: number } | null>(null)
const formation = ref<FormationView | null>(null)
const formationMsg = ref('')
const formationErr = ref('')
const formationBusy = ref(false)
const learnTarget = ref<FormationInfo | null>(null)
const learnReplaceId = ref(0)
const learnSpecificBusy = ref(false)

function openAccel(cityId: number, e: HqExpedition) {
 if (!e.endAt) return
 accel.value = {
 cityId, targetType: 'expedition', targetId: e.id,
 label: `出征 · ${TYPE_META[e.type]?.name ?? '行动'}`, finishAt: e.endAt,
 }
}

async function onAccelApplied(message: string, finished = false) {
 if (finished) accel.value = null
 actErr.value = ''
 await load()
}
let timer: number | undefined

const TYPE_META: Record<number, { name: string }> = {
 1: { name: '侦查' },
 2: { name: '掠夺' },
 3: { name: '征服' },
 4: { name: '派遣' },
 5: { name: '运输' },
 6: { name: '采集' },
 7: { name: '调动' },
 8: { name: '资源运输' },
 9: { name: '域外黑洞' }
}
const STATUS_META: Record<string, { name: string; cls: string }> = {
 MOVING: { name: '去程行军中', cls: 'text-bg-primary' },
 FIGHTING: { name: '交战中', cls: 'text-bg-danger' },
 ARRIVED: { name: '驻扎中（不占卡槽）', cls: 'text-bg-secondary' },
 RETURNING: { name: '返程中', cls: 'text-bg-warning' },
 RETREATING: { name: '撤回中', cls: 'text-bg-warning' }
}

const totalSlots = computed(() => groups.value.reduce((n, g) => n + g.slots, 0))
const totalOccupied = computed(() => groups.value.reduce((n, g) => n + g.occupied, 0))
const totalExpeditions = computed(() => groups.value.reduce((n, g) => n + g.expeditions.length, 0))
const visibleGroups = computed(() =>
 cityFilter.value ? groups.value.filter(g => g.id === cityFilter.value) : groups.value)

function troopName(id: number) {
 return army.value?.troops.find(t => t.id === id)?.name ?? `兵种${id}`
}

function fmtSec(s: number) {
 if (s >= 3600) return `${Math.floor(s / 3600)}小时${Math.floor((s % 3600) / 60)}分`
 if (s >= 60) return `${Math.floor(s / 60)}分${s % 60}秒`
 return `${s}秒`
}

function remaining(e: HqExpedition) {
 return Math.max(0, Math.floor((e.endAt - now.value) / 1000))
}

function troopTotal(g: HqCityGroup) {
 return g.expeditions.reduce((n, e) => n + Object.values(e.units).reduce((a, b) => a + Number(b || 0), 0), 0)
}

function unitSummary(g: HqCityGroup) {
 const m = new Map<number, number>()
 for (const e of g.expeditions) {
 for (const [k, v] of Object.entries(e.units)) {
 const id = Number(k)
 m.set(id, (m.get(id) ?? 0) + Number(v || 0))
 }
 }
 return [...m.entries()]
 .map(([id, count]) => ({ id, count, name: troopName(id) }))
 .sort((a, b) => b.count - a.count)
}

async function loadFormations() {
  try {
    formation.value = await formationApi.view()
  } catch (e: any) {
    formationErr.value = e?.message ?? '阵法加载失败'
  }
}

async function learnFormation() {
  if (!formation.value || formationBusy.value) return
  if (!window.confirm(`使用 1 个阵法残卷研习阵法。\n若 4 个阵法槽已满，新阵法会随机替换一个已掌握阵法。继续？`)) return
  formationBusy.value = true
  formationErr.value = ''
  formationMsg.value = ''
  try {
    const r = await formationApi.learn()
    formationMsg.value = r.message
    await loadFormations()
    await load()
  } catch (e: any) {
    formationErr.value = e?.message ?? '研习失败'
  } finally {
    formationBusy.value = false
  }
}

function openLearnSpecific(f: FormationInfo) {
  if (!formation.value || f.learned) return
  learnTarget.value = f
  learnReplaceId.value = formation.value.learned[0]?.id ?? 0
  formationErr.value = ''
  formationMsg.value = ''
}

async function submitLearnSpecific() {
  if (!formation.value || !learnTarget.value || learnSpecificBusy.value) return
  if (formation.value.used >= formation.value.slots && !learnReplaceId.value) {
    formationErr.value = '阵法已满 4 个，请选择要遗忘的阵法'
    return
  }
  learnSpecificBusy.value = true
  formationErr.value = ''
  formationMsg.value = ''
  try {
    const r = await formationApi.learnSpecific(
      learnTarget.value.id,
      formation.value.used >= formation.value.slots ? learnReplaceId.value : 0
    )
    formationMsg.value = r.message
    learnTarget.value = null
    await loadFormations()
    await load()
  } catch (e: any) {
    formationErr.value = e?.message ?? '指定学习失败'
  } finally {
    learnSpecificBusy.value = false
  }
}

async function upgradeFormation(f: FormationInfo) {
  if (!formation.value || formationBusy.value || !f.learned || f.level >= 5) return
  if (!window.confirm(`消耗 1 个阵法残卷 + 1 个阵法秘典，将「${f.name}」提升到 ${f.level + 1} 级。继续？`)) return
  formationBusy.value = true
  formationErr.value = ''
  formationMsg.value = ''
  try {
    const r = await formationApi.upgrade(f.id)
    formationMsg.value = r.message
    await loadFormations()
    await load()
  } catch (e: any) {
    formationErr.value = e?.message ?? '升级失败'
  } finally {
    formationBusy.value = false
  }
}

async function load() {
 err.value = ''
 try {
 if (!store.cities.length) await store.refresh()
 if (!store.cities.length) {
 err.value = '暂无城市'
 return
 }
 const rows = await Promise.all(store.cities.map(async c => {
 const [d, staff] = await Promise.all([
   expeditionApi.active(c.id),
   officerApi.staff(c.id).catch(() => null),
 ])
 return {
 id: c.id,
 name: c.name,
 hqLevel: d.hqLevel,
 slots: d.slots,
 occupied: d.occupied,
 expeditions: d.expeditions,
 busyOfficers: (staff?.officers ?? []).filter(o => o.busy),
 } as HqCityGroup
 }))
 rows.sort((a, b) => {
   const cur = store.currentCityId
   return (a.id === cur ? -1 : 0) - (b.id === cur ? -1 : 0) || a.id - b.id
 })
 groups.value = rows
 if (cityFilter.value && !rows.some(g => g.id === cityFilter.value)) cityFilter.value = 0
 if (!army.value) {
 try {
 army.value = await productionApi.view(store.currentCity?.id ?? rows[0].id)
 } catch { /* 兵种名兜底显示 */ }
 }
 } catch (e: any) {
 err.value = e?.message ?? '加载失败'
 }
}

async function retreat(e: HqExpedition) {
 actErr.value = ''
 try {
 await expeditionApi.retreat(e.id)
 await load()
 } catch (err: any) {
 actErr.value = err?.message ?? '撤回失败'
 }
}

onMounted(async () => {
 await load()
 await loadFormations()
 timer = window.setInterval(() => {
 now.value = Date.now()
 load()
 }, 5000)
})
onUnmounted(() => clearInterval(timer))
</script>

<template>
 <div class="container py-3" style="max-width: 1200px">
 <div class="page-hero">
 <div class="page-hero-icon"><GameIcon kind="nav" :id="6" :size="26" /></div>
 <div>
 <div class="page-title">指挥部</div>
 <div class="page-sub">全部城市 · 卡槽与驻军；移动期间占 1 个卡槽，抵达驻扎或战斗结束释放</div>
 </div>
 <div class="page-hero-actions">
 <select v-model.number="cityFilter" class="form-select form-select-sm" style="width:auto">
 <option :value="0">全部城市（{{ groups.length }}）</option>
 <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}（{{ g.expeditions.length }}）</option>
 </select>
 <button class="btn btn-sm btn-outline-secondary" @click="load">刷新</button>
 </div>
 </div>

 <RaceBonusHint only="combat" compact />

 <div class="d-flex flex-wrap gap-2 mb-2 small">
 <span class="badge stat-pill">城市 {{ groups.length }}</span>
 <span class="badge" :class="totalOccupied >= totalSlots ? 'text-bg-danger' : 'text-bg-success'">
 卡槽 {{ totalOccupied }}/{{ totalSlots }}
 </span>
 <span class="badge text-bg-secondary">在途/驻扎 {{ totalExpeditions }} 支</span>
 <span class="text-muted align-self-center">按城市分组；移动期间占 1 个卡槽，抵达驻扎/战斗结束释放</span>
 </div>

 <div v-if="formation" class="formation-panel mb-3">
 <div class="formation-head">
 <div>
 <strong>阵法</strong>
 <span class="small text-muted ms-2">已掌握 {{ formation.used }}/{{ formation.slots }} · 阵法等级账号共享</span>
 </div>
 <div class="d-flex align-items-center flex-wrap gap-2">
 <span class="badge stat-pill">阵法残卷 {{ formation.scroll }}</span>
 <span class="badge stat-pill">阵法秘典 {{ formation.book }}</span>
 <button class="btn btn-sm btn-outline-info action-btn" :disabled="formationBusy || formation.scroll < 1" @click="learnFormation">
 研习残卷
 </button>
 </div>
 </div>
 <div v-if="formationErr" class="alert alert-danger py-1 small mb-2">{{ formationErr }}</div>
 <div v-if="formationMsg" class="alert alert-success py-1 small mb-2">{{ formationMsg }}</div>
 <div class="formation-grid">
 <div v-for="f in formation.all" :key="f.id" class="formation-card" :class="{ locked: !f.learned }">
 <div class="d-flex align-items-center justify-content-between gap-2">
 <strong>{{ f.name }}</strong>
 <span v-if="f.learned" class="badge text-bg-success">Lv{{ f.level }}</span>
 <span v-else class="badge text-bg-secondary">未掌握</span>
 </div>
 <div class="small text-muted mt-1">{{ f.effect }}</div>
 <div v-if="f.learned && f.nextEffect" class="small text-info mt-1">下一级：{{ f.nextEffect }}</div>
 <div v-if="f.learned" class="small text-muted mt-1">
 大克：{{ f.bigNames.length ? f.bigNames.join('、') : '无' }} · 小克：{{ f.smallNames.length ? f.smallNames.join('、') : '无' }}
 </div>
 <div class="d-flex gap-1 mt-2">
 <button v-if="f.learned" class="btn btn-sm btn-outline-info action-btn"
 :disabled="formationBusy || f.level >= f.maxLevel || formation.scroll < 1 || formation.book < 1"
 @click="upgradeFormation(f)">
 {{ f.level >= f.maxLevel ? '已满级' : '秘典升级' }}
 </button>
 <button v-else class="btn btn-sm btn-outline-info action-btn"
 :disabled="formationBusy || learnSpecificBusy || formation.scroll < 1 || formation.book < 1"
 @click="openLearnSpecific(f)">
 指定学习
 </button>
 </div>
 </div>
 </div>
 <div class="small text-muted mt-2">
 每个自然阵法占 1 个槽，最多 {{ formation.slots }} 个；研习残卷随机获得未掌握阵法，随机到已掌握阵法时不升级、不消耗；未掌握阵法可用「残卷 + 秘典」指定学习，已掌握阵法可用「残卷 + 秘典」指定升级。阵法等级全账号共享，出征时由带队部队使用。
 </div>

 <div v-if="learnTarget" class="formation-modal-backdrop" @click.self="learnTarget = null">
 <div class="formation-modal">
 <div class="d-flex align-items-center">
 <strong>指定学习「{{ learnTarget.name }}」</strong>
 <button class="btn-close btn-close-white ms-auto" @click="learnTarget = null"></button>
 </div>
 <div class="small text-muted mt-2">消耗 1 个阵法残卷 + 1 个阵法秘典；学会后为 1 级，阵法等级账号共享。</div>
 <div v-if="formation.used >= formation.slots" class="mt-2">
 <div class="small mb-1">阵法已满 {{ formation.slots }} 个，必须遗忘一个已掌握阵法：</div>
 <select v-model.number="learnReplaceId" class="form-select form-select-sm">
 <option v-for="f in formation.learned" :key="f.id" :value="f.id">{{ f.name }} · Lv{{ f.level }}</option>
 </select>
 </div>
 <div v-if="formationErr" class="alert alert-danger py-1 small mt-2 mb-0">{{ formationErr }}</div>
 <div class="d-flex justify-content-end gap-2 mt-3">
 <button class="btn btn-sm btn-outline-light" @click="learnTarget = null">取消</button>
 <button class="btn btn-sm btn-primary" :disabled="learnSpecificBusy" @click="submitLearnSpecific">
 {{ learnSpecificBusy ? '学习中…' : '确认学习' }}
 </button>
 </div>
 </div>
 </div>
 </div>

 <div v-if="err" class="alert alert-warning py-2">{{ err }}</div>
 <div v-if="actErr" class="alert alert-danger py-1 small">{{ actErr }}</div>

 <div v-if="!groups.length && !err" class="alert alert-secondary py-2 small">
 暂无城市或暂无在途/驻扎部队。
 </div>

 <div v-for="g in visibleGroups" :key="g.id" class="city-group mb-3">
 <div class="d-flex align-items-center flex-wrap gap-2 city-head">
 <strong>{{ g.name }}</strong>
 <span class="badge stat-pill">指挥部 {{ g.hqLevel || '—' }} 级</span>
 <span class="badge" :class="g.occupied >= g.slots ? 'text-bg-danger' : 'text-bg-success'">
 {{ g.occupied }}/{{ g.slots }}
 </span>
 <span class="small text-muted">在途/驻扎 {{ g.expeditions.length }} 支 · 兵力 <GameNumber :value="troopTotal(g)" /></span>
 </div>

 <div v-if="unitSummary(g).length" class="small text-muted mt-1 mb-1">
 <span v-for="u in unitSummary(g)" :key="u.id" class="troop-chip">
 <GameIcon kind="troops" :id="u.id" :size="22" /> {{ u.name }} ×<GameNumber :value="u.count" />
 </span>
 </div>

 <div v-if="g.busyOfficers.length" class="small text-warning mt-1 mb-1">
 <span class="fw-bold">外派军官：</span>
 <span v-for="o in g.busyOfficers" :key="`busy-${o.id}`" class="me-3">
 {{ o.nickname ? `${o.name}（${o.nickname}）` : o.name }} — {{ o.busyInfo?.label || '任务中' }}
 </span>
 </div>

 <div v-if="!g.expeditions.length" class="alert alert-secondary py-2 small mb-0">
 本城暂无在途/驻扎部队。到「世界地图」选地块发起侦查/掠夺/征服。
 </div>

 <div v-for="e in g.expeditions" :key="e.id" class="exp-card mb-2 mt-2">
 <div class="d-flex align-items-center flex-wrap gap-2">
 <strong>{{ TYPE_META[e.type]?.name ?? '军事行动' }}</strong>
 <span class="badge" :class="STATUS_META[e.status]?.cls">{{ STATUS_META[e.status]?.name ?? e.status }}</span>
 <span class="small text-muted">
   <template v-if="e.phantom">域外黑洞（{{ e.fromCityName || '城市' }}出发）· 返程倒计时</template>
   <template v-else>{{ e.fromCityName || '出发地' }}（{{ e.fromX }},{{ e.fromY }}） → {{ e.toLabel || '未知地块' }}（{{ e.toX }},{{ e.toY }}）</template>
 </span>
 <span v-if="e.endAt && e.status !== 'ARRIVED'" class="small ms-auto">
 时间剩余 <strong :class="{ 'text-warning': remaining(e) < 60 }">{{ fmtSec(remaining(e)) }}</strong>
 </span>
 <button v-if="!e.phantom && e.endAt && e.status !== 'ARRIVED' && remaining(e) > 0"
 class="btn btn-sm btn-outline-info action-btn ms-auto" @click="openAccel(g.id, e)">加速</button>
 <button v-if="e.canRetreat" class="btn btn-sm btn-outline-danger py-0" :class="{ 'ms-auto': !e.endAt }" @click="retreat(e)">
 中途撤回（返油，不结算奖励）
 </button>
 </div>
 <div class="small text-muted mt-1">
 编成：
 <span v-if="e.type === 8" class="me-2">系统运输队（不占玩家部队）</span>
 <span v-for="(c, t) in e.units" :key="t" class="me-2">
 <GameIcon kind="troops" :id="Number(t)" :size="20" /> {{ troopName(Number(t)) }} ×{{ c }}
 </span>
 </div>
 </div>
 </div>

 <div v-if="groups.length && !visibleGroups.length" class="alert alert-secondary py-2 small">
 当前筛选城市暂无在途/驻扎部队。
 </div>

 <AccelDialog v-if="accel" :city-id="accel.cityId" :target-type="accel.targetType"
 :target-id="accel.targetId" :label="accel.label" :finish-at="accel.finishAt"
 @close="accel = null" @applied="onAccelApplied" />
 </div>
</template>

<style scoped>
.stat-pill { background: #18212b; border: 1px solid #34414e; color: #c6d5e4; }
.city-group { border: 1px solid #2a2f36; border-radius: 8px; padding: 10px 12px; background: #141a20; }
.city-head { border-bottom: 1px solid #2a2f36; padding-bottom: 6px; }
.troop-chip { display: inline-block; margin-right: 10px; }
.formation-panel {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #141a20;
 padding: 10px 12px;
}
.formation-head {
 display: flex;
 align-items: center;
 justify-content: space-between;
 flex-wrap: wrap;
 gap: 8px;
 border-bottom: 1px solid #2a2f36;
 padding-bottom: 8px;
}
.formation-grid {
 display: grid;
 grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
 gap: 8px;
 margin-top: 8px;
}
.formation-card {
 border: 1px solid #2a3038;
 border-radius: 7px;
 background: #1b1f24;
 padding: 8px 10px;
}
.formation-card.locked {
 opacity: .65;
}
.formation-modal-backdrop {
 position: fixed; inset: 0; z-index: 2500;
 display: flex; align-items: center; justify-content: center;
 background: rgba(0,0,0,.62);
}
.formation-modal {
 width: min(420px, calc(100vw - 32px));
 border: 1px solid #3a4b5d; border-radius: 10px;
 background: #171d24; padding: 16px; box-shadow: 0 18px 48px rgba(0,0,0,.55);
}
.exp-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 padding: 10px 12px;
}
</style>
