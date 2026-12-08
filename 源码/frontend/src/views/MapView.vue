<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { expeditionApi, formationApi, mapApi, officerApi, productionApi, type FormationView, type MapCity, type OfficerInfo, type ProductionView, type TileInfo, type TroopInfo } from '@/api/game'
import { useCityStore } from '@/stores/city'
import { useRoute } from 'vue-router'
import GameIcon from '@/components/GameIcon.vue'
import RaceBonusHint from '@/components/RaceBonusHint.vue'

// 26-前端设计：世界地图（01-世界系统）。视口 15×15 彩色网格，
// 每格标注坐标/等级/状态符号，底部图例；支持平移、跳转坐标、回到我的城市。
const SIZE = 15
const store = useCityStore()
const route = useRoute()
const loading = ref(true)
const error = ref('')
const tiles = ref<Map<string, TileInfo>>(new Map())
const cx = ref(0)
const cy = ref(0)
const jumpX = ref(0)
const jumpY = ref(0)
const selected = ref<TileInfo | null>(null)
const mapCities = ref<MapCity[]>([])
const hoverTile = ref<TileInfo | null>(null)
const hoverStyle = ref<Record<string, string>>({})
let hoverTimer: number | undefined

// 8 种地形（01-世界系统 §3「中部海洋、外部陆地」）：陆地 1 平原 / 4 草原 / 5 森林 / 2 山脉 / 6 沼泽，
// 海洋类 3 海洋 / 7 海底森林 / 8 海底油田（集中地图中部，开放为普通可操作野地）
const TERRAIN_META: Record<number, { name: string; color: string; fg: string }> = {
  1: { name: '平原', color: '#8fce6e', fg: '#2c4a1e' },
  2: { name: '山脉', color: '#b09383', fg: '#4a332a' },
  3: { name: '海洋', color: '#5b8def', fg: '#122a55' },
  4: { name: '草原', color: '#c3e88d', fg: '#33521c' },
  5: { name: '森林', color: '#4f9e58', fg: '#143a19' },
  6: { name: '沼泽', color: '#7d8a6d', fg: '#2b3524' },
  7: { name: '海底森林', color: '#2e8b8b', fg: '#0c3333' },
  8: { name: '海底油田', color: '#35597e', fg: '#0c1e33' }
}

const REWARD_RES = [
  { key: 'food', name: '粮食' },
  { key: 'stone', name: '矿石' },
  { key: 'oil', name: '石油' },
  { key: 'rare', name: '稀土' }
]

const STATUS_META: Record<number, { name: string; symbol: string }> = {
  1: { name: '无主野地', symbol: '' },
  2: { name: '玩家城市', symbol: '城' },
  3: { name: '已占领野地', symbol: '野' },
  4: { name: '寇据点', symbol: '▲' }
}

const rows = computed(() => {
  const out: TileInfo[][] = []
  for (let y = cy.value; y < cy.value + SIZE; y++) {
    const row: TileInfo[] = []
    for (let x = cx.value; x < cx.value + SIZE; x++) {
      row.push(tiles.value.get(`${x},${y}`) ?? fakeTile(x, y))
    }
    out.push(row)
  }
  return out
})

function fakeTile(x: number, y: number): TileInfo {
  return { id: -1, x, y, terrain: 3, level: 1, status: 1, ownerCityId: null } // 越界当海洋
}

function tileBonusRows(t: TileInfo) {
  return REWARD_RES
    .map(r => ({ ...r, pct: Number(t.bonus?.[r.key as 'food' | 'stone' | 'oil' | 'rare'] ?? 0) }))
    .filter(r => r.pct > 0)
}

function tileJewels(t: TileInfo) {
  return t.jewelCandidates ?? []
}

function fmtNum(n?: number) {
  return n == null ? '?' : n.toLocaleString()
}
function fmtPower(n?: number) {
  if (n == null) return '—'
  if (n >= 1e8) return `${(n / 1e8).toFixed(2)}亿`
  if (n >= 1e4) return `${(n / 1e4).toFixed(1)}万`
  return n.toLocaleString()
}

function cityAsTile(c: MapCity): TileInfo {
  return {
    id: c.tileId, x: c.x, y: c.y, terrain: 1, level: 1, status: 2,
    ownerCityId: c.cityId, cityName: c.cityName, playerId: c.playerId,
    playerName: c.playerName, townhallLevel: c.townhallLevel, power: c.power
  }
}

function placeHover(e: MouseEvent) {
  const left = Math.min(e.clientX + 14, window.innerWidth - 250)
  const top = Math.min(e.clientY + 14, window.innerHeight - 190)
  hoverStyle.value = { left: `${Math.max(8, left)}px`, top: `${Math.max(8, top)}px` }
}

function showHover(t: TileInfo, e: MouseEvent) {
  if (t.status !== 2 || !t.cityName) return
  if (hoverTimer) window.clearTimeout(hoverTimer)
  hoverTile.value = t
  placeHover(e)
}

function moveHover(e: MouseEvent) {
  if (hoverTile.value) placeHover(e)
}

function hideHoverLater() {
  if (hoverTimer) window.clearTimeout(hoverTimer)
  hoverTimer = window.setTimeout(() => { hoverTile.value = null }, 180)
}

function keepHover() {
  if (hoverTimer) window.clearTimeout(hoverTimer)
}

async function openCityAction(t: TileInfo, type: number) {
  if (t.status !== 2) return
  hoverTile.value = null
  selected.value = t
  actType.value = type
  launchMsg.value = ''
  launchErr.value = ''
  if (!army.value) await loadArmy()
  await pickAct(type)
}

function focusCity(c: MapCity) {
  jumpX.value = c.x
  jumpY.value = c.y
  jump()
  selected.value = cityAsTile(c)
}
function isMyCity(c: MapCity) {
  return store.cities.some(x => x.id === c.cityId)
}

function openCityRowAction(c: MapCity, type: number) {
  void openCityAction(cityAsTile(c), type)
}

async function loadCities() {
  try { mapCities.value = await mapApi.cities() } catch { /* 概览失败不影响地图主视图 */ }
}


function tileRewardNote(t: TileInfo) {
  if (t.status === 2) return '城市地块不参与野地采集'
  if (t.status === 3) return isOwnWildland(t) ? '已占领，地形加成正在生效' : '已被其他玩家占领，攻占后加成归你'
  if (t.status === 4) return '清剿寇后占领，加成生效'
  return '占领后地形加成生效'
}

function cellStyle(t: TileInfo) {
  const meta = TERRAIN_META[t.terrain] ?? TERRAIN_META[3]
  return { background: meta.color, color: meta.fg }
}

function pan(dx: number, dy: number) {
  cx.value = clamp(cx.value + dx * SIZE)
  cy.value = clamp(cy.value + dy * SIZE)
  load()
}

function jump() {
  cx.value = clamp(jumpX.value - Math.floor(SIZE / 2))
  cy.value = clamp(jumpY.value - Math.floor(SIZE / 2))
  load()
}

function goMyCity() {
  const c = store.currentCity
  if (!c) return
  jumpX.value = c.tileX
  jumpY.value = c.tileY
  jump()
}

function clamp(v: number) {
  return Math.min(100 - SIZE, Math.max(0, v))
}

// ---- 地块弹窗与出征（01 章：侦查仅情报 / 掠夺抢资源 / 征服占领） ----
const ACTS = [
  { type: 1, name: '侦查', desc: '只拿情报，不结算任何奖励（第一章 §8）' },
  { type: 2, name: '掠夺', desc: '抢夺目标资源，胜利后按概率掉落道具/宝箱（5.2/5.4）' },
  { type: 3, name: '征服', desc: '击败守军并占领地块：野地归为己方，寇据点被清剿' }
]
const KOU_ACTS = ACTS // 寇据点可征服，但征服后地块仍归寇，不能占领
const WILD_ACTS = [
  { type: 4, name: '派遣', desc: '派部队进驻己方野地；抵达后留驻，不返程、不占卡槽' },
  { type: 5, name: '运输', desc: '从本城运资源到己方野地驻军携带池；部队卸货后返程' },
  { type: 6, name: '采集', desc: '部队去己方野地，把驻军携带的资源全部运回城市' }
]
const actType = ref(0)
const cargo = ref<Record<string, number>>({ food: 0, stone: 0, oil: 0, rare: 0, gold: 0 })
const launching = ref(false)
const launchMsg = ref('')
const launchErr = ref('')

// 编成：只用城里实际拥有的兵（08 章），军官带队可选（07 §10），行军参数实时测算（11.1/11.4）
const army = ref<ProductionView | null>(null)
const officers = ref<OfficerInfo[]>([])
const formations = ref<FormationView | null>(null)
const formationId = ref(0)
const sel = ref<Record<number, number>>({})   // 兵种 id → 出征数量
const officerId = ref<number | null>(null)
const march = ref<Awaited<ReturnType<typeof expeditionApi.preview>> | null>(null)
const marchErr = ref('')

const ownedTroops = computed<(TroopInfo & { owned: number })[]>(() =>
  (army.value?.units ?? [])
    .map(u => {
      const def = army.value!.troops.find(t => t.id === u.unittype)
      return def ? { ...def, owned: u.unitcount } : null
    })
    .filter(Boolean) as (TroopInfo & { owned: number })[])

/** 只有参谋部空闲军官能带队：市长、带队中、采集中都不算空闲（07 §10） */
const freeOfficers = computed(() =>
  officers.value
    .filter(o => !o.mayor && !o.busy)
    .slice()
    .sort((a, b) => b.star - a.star || b.mil - a.mil || a.id - b.id))

// 已选军官如果因刷新变成带队/市长，自动清空，避免提交时才报错
watch(freeOfficers, list => {
  if (officerId.value != null && !list.some(o => o.id === officerId.value)) officerId.value = null
})

const totalSel = computed(() =>
  Object.values(sel.value).reduce((a, b) => a + (b || 0), 0))

/** 单支出征兵数上限：指挥部等级 + 战役编组科技，由后端 production.view 返回。 */
const unitCap = computed(() => Number(army.value?.unitCap ?? 0))
const unitCapText = computed(() => unitCap.value > 0 ? unitCap.value.toLocaleString() : '—')
const overUnitCap = computed(() => unitCap.value > 0 && totalSel.value > unitCap.value)

const cargoTotal = computed(() =>
  Object.values(cargo.value).reduce((a, b) => a + (Number(b) || 0), 0))

const allActs = computed(() => [...ACTS, ...WILD_ACTS])

const RES_LABEL: Record<string, string> = { food: '粮食', stone: '矿石', oil: '石油', rare: '稀土', gold: '黄金' }
const RES_ID: Record<string, number> = { food: 1, stone: 2, oil: 3, rare: 4, gold: 5 }

const oilShort = computed(() => !!march.value && march.value.oilCost > march.value.cityOil)
const loadShort = computed(() => !!march.value && march.value.carry < 0)
const cargoOver = computed(() =>
  actType.value === 4 && !!march.value && cargoTotal.value > march.value.carry)

function fmtSec(s: number) {
  if (s >= 3600) return `${Math.floor(s / 3600)}小时${Math.floor((s % 3600) / 60)}分`
  if (s >= 60) return `${Math.floor(s / 60)}分${s % 60}秒`
  return `${s}秒`
}

async function loadArmy() {
  const cityId = actionCityId.value
  if (!cityId) return
  try {
    army.value = await productionApi.view(cityId)
    armyCityId.value = cityId
    sel.value = {}
  } catch { /* 未建兵工厂等场景：编成区显示空态 */ }
  try {
    const staff = await officerApi.staff(cityId)
    officers.value = staff.officers
  } catch { /* 无参谋部：军官下拉为空 */ }
  try {
    formations.value = await formationApi.view()
    if (formationId.value !== 0 && !formations.value.learned.some(f => f.id === formationId.value)) formationId.value = 0
  } catch { /* 未开放阵法：只可普通 */ }
}

const formationOptions = computed(() => {
  const out = [{ id: 0, name: '普通', level: 0, effect: '无额外阵法加成' }]
  for (const f of formations.value?.learned ?? []) {
    out.push({ id: f.id, name: f.name, level: f.level, effect: f.effect })
  }
  return out
})

const selectedFormation = computed(() =>
  formations.value?.learned.find(f => f.id === formationId.value) ?? null)

async function refreshMarch() {
  marchErr.value = ''
  march.value = null
  if (!selected.value || !actionCityId.value || totalSel.value === 0) return
  const units: Record<string, number> = {}
  for (const [k, v] of Object.entries(sel.value)) if (v > 0) units[k] = v
  try {
    march.value = await expeditionApi.preview({
      cityId: actionCityId.value, toTileId: selected.value.id, units
    })
  } catch (e: any) {
    marchErr.value = e?.message ?? '行军测算失败'
  }
}

watch(sel, refreshMarch, { deep: true })
watch(() => selected.value?.id, () => {
  if (selected.value?.status === 4 && ![1, 2, 3].includes(actType.value)) actType.value = 0
  refreshMarch()
})

function maxOut(id: number, owned: number) {
  const others = totalSel.value - (sel.value[id] || 0)
  const room = unitCap.value > 0 ? Math.max(0, unitCap.value - others) : owned
  sel.value[id] = Math.min(owned, room)
}

function isOwnTile(t: TileInfo | null) {
  if (!t || t.status !== 2) return false
  return store.cities.some(c => c.id === t.ownerCityId)
}

function isOwnWildland(t: TileInfo | null) {
  if (!t || t.status !== 3) return false
  return store.cities.some(c => c.id === t.ownerCityId)
}

/** 己方野地的出发城市必须用地块归属城，不能用当前浏览城市，否则跨城会带错兵/军官。 */
const actionCityId = computed(() => {
  if (selected.value && isOwnWildland(selected.value)) return selected.value.ownerCityId
  return store.currentCity?.id ?? 0
})
const actionCityName = computed(() =>
  store.cities.find(c => c.id === actionCityId.value)?.name ?? store.currentCity?.name ?? '当前城市')
const armyCityId = ref(0)

function maxCargo(key: string): number {
  return Math.max(0, Number(army.value?.resources?.[key as 'food' | 'stone' | 'oil' | 'rare' | 'gold'] ?? 0))
}

async function pickAct(type: number) {
  actType.value = type
  launchMsg.value = ''
  launchErr.value = ''
  cargo.value = { food: 0, stone: 0, oil: 0, rare: 0 }
  if (!army.value || armyCityId.value !== actionCityId.value) await loadArmy()
}

async function send() {
  if (!selected.value || !actionCityId.value) return
  if (overUnitCap.value) {
    launchErr.value = `超过单支兵数上限 ${unitCapText.value}，请减少部队`
    return
  }
  launching.value = true
  launchErr.value = ''
  try {
    const units: Record<string, number> = {}
    for (const [k, v] of Object.entries(sel.value)) if (v > 0) units[k] = v
    if (actType.value === 5 && cargoTotal.value <= 0) {
      launchErr.value = '运输任务至少要选择一种资源'
      return
    }
    const body: any = {
      type: actType.value,
      cityId: actionCityId.value,
      toTileId: selected.value.id,
      units,
      officerId: officerId.value,
      formationId: (actType.value >= 1 && actType.value <= 3) ? formationId.value : 0,
      idempotentKey: `${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
    }
    if (actType.value === 4 || actType.value === 5) {
      const payload = Object.fromEntries(
        Object.entries(cargo.value).filter(([, v]) => Number(v) > 0).map(([k, v]) => [k, Number(v)]))
      if (Object.keys(payload).length) body.cargo = payload
    }
    const data = await expeditionApi.create(body)
    launchMsg.value = data.duplicate
      ? '重复提交已被幂等拦截'
      : `部队已出发（${allActs.value.find(a => a.type === actType.value)?.name}），耗油 ${data.oilCost}，预计 ${new Date(data.arriveAt!).toLocaleTimeString()} 抵达`
    // 出征成功 → 自动关闭地块弹框（部队动态到「🏛️ 指挥部」查看）
    setTimeout(() => {
      selected.value = null
      actType.value = 0
      launchMsg.value = ''
    }, 800)
    await loadArmy()
    await refreshMarch()
  } catch (e: any) {
    launchErr.value = e?.message ?? '出征失败'
  } finally {
    launching.value = false
  }
}

async function load() {
  loading.value = true
  try {
    const list = await mapApi.tiles(cx.value, cy.value, cx.value + SIZE - 1, cy.value + SIZE - 1)
    const m = new Map<string, TileInfo>()
    for (const t of list) m.set(`${t.x},${t.y}`, t)
    tiles.value = m
    error.value = ''
  } catch (e: any) {
    error.value = e?.message ?? '地图加载失败'
  } finally {
    loading.value = false
  }
}

/** 从「我的野地」跳转：?x=&y= 居中并打开该地块 */
async function focusFromQuery(): Promise<boolean> {
  const qx = Number(route.query.x)
  const qy = Number(route.query.y)
  if (!Number.isFinite(qx) || !Number.isFinite(qy)) return false
  jumpX.value = qx
  jumpY.value = qy
  cx.value = clamp(qx - Math.floor(SIZE / 2))
  cy.value = clamp(qy - Math.floor(SIZE / 2))
  await load()
  selected.value = tiles.value.get(`${qx},${qy}`) ?? null
  const op = Number(route.query.op)
  if (selected.value && [4, 5, 6].includes(op)) {
    await loadArmy()
    await pickAct(op)
  }
  return true
}

watch(() => [route.query.x, route.query.y, route.query.op], () => { void focusFromQuery() })

onMounted(async () => {
  await store.refresh()
  await loadCities()
  if (await focusFromQuery()) return
  const c = store.currentCity
  cx.value = c ? clamp(c.tileX - Math.floor(SIZE / 2)) : 0
  cy.value = c ? clamp(c.tileY - Math.floor(SIZE / 2)) : 0
  jumpX.value = c?.tileX ?? 0
  jumpY.value = c?.tileY ?? 0
  await load()
})
</script>

<template>
  <div class="page-hero">
    <div class="page-hero-icon"><GameIcon kind="nav" :id="4" :size="26" /></div>
    <div>
      <div class="page-title">世界地图</div>
      <div class="page-sub">100×100 · 视口 ({{ cx }}~{{ cx + SIZE - 1 }}, {{ cy }}~{{ cy + SIZE - 1 }})；点击地块查看收益与出征</div>
    </div>
    <div class="page-hero-actions">
      <button class="btn btn-sm btn-primary" @click="goMyCity">我的城市</button>
    </div>
  </div>

  <div class="card">
    <div class="card-header py-2 d-flex flex-wrap gap-2 align-items-center">
      <span class="text-muted small">地图导航</span>
      <div class="ms-auto d-flex gap-1">
        <button class="btn btn-sm btn-outline-secondary" @click="pan(-1, 0)">◀</button>
        <button class="btn btn-sm btn-outline-secondary" @click="pan(0, -1)">▲</button>
        <button class="btn btn-sm btn-outline-secondary" @click="pan(0, 1)">▼</button>
        <button class="btn btn-sm btn-outline-secondary" @click="pan(1, 0)">▶</button>
        <input v-model.number="jumpX" type="number" class="form-control form-control-sm" style="width: 70px" />
        <input v-model.number="jumpY" type="number" class="form-control form-control-sm" style="width: 70px" />
        <button class="btn btn-sm btn-outline-secondary" @click="jump">跳转</button>
      </div>
    </div>
    <div class="card-body">
      <div v-if="error" class="alert alert-danger py-2">{{ error }}</div>

      <div class="d-flex">
        <div class="me-1" style="padding-top: 22px">
          <div v-for="y in SIZE" :key="y"
               class="axis-y d-flex align-items-center justify-content-end text-muted small">{{ cy + y - 1 }}</div>
        </div>
        <div>
          <div class="d-flex mb-1">
            <div v-for="x in SIZE" :key="x"
                 class="axis-cell d-flex align-items-end justify-content-center text-muted small">{{ cx + x - 1 }}</div>
          </div>
          <div v-if="loading" class="text-center py-5">加载中…</div>
          <div v-else>
            <div v-for="(row, ri) in rows" :key="ri" class="d-flex">
              <div v-for="t in row" :key="`${ri}-${t.x}-${t.y}`"
                   class="map-cell d-flex flex-column justify-content-between p-1"
                   :class="{ 'cell-selected': selected && selected.id === t.id, 'cell-kou': t.status === 4,
                             'cell-city-own': t.status === 2 && isOwnTile(t), 'cell-city-enemy': t.status === 2 && !isOwnTile(t) }"
                   :style="cellStyle(t)"
                   @click="selected = t"
                   @mouseenter="showHover(t, $event)"
                   @mousemove="moveHover($event)"
                   @mouseleave="hideHoverLater">
                <span class="coords">{{ t.x }},{{ t.y }}</span>
                <GameIcon v-if="t.status === 2" kind="buildings" :id="1" :size="23" class="map-status-icon" />
                <GameIcon v-else-if="t.status === 3" kind="nav" :id="5" :size="21" class="map-status-icon" />
                <span v-else class="text-center symbol">{{ STATUS_META[t.status]?.symbol }}</span>
                <span v-if="t.status === 2" class="city-name" :class="isOwnTile(t) ? 'own' : 'enemy'"
                      :title="`${t.cityName} · ${t.playerName ?? ''}`">{{ t.cityName }}</span>
                <span class="lvl text-center" v-else-if="t.status === 4 || (t.status === 1 && t.terrain <= 6)">Lv{{ t.level }}</span>
                <span v-else>&nbsp;</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 图例 -->
      <div class="d-flex flex-wrap gap-3 mt-3 small align-items-center">
        <span><span class="legend-swatch" style="background:#8fce6e"></span> 平原</span>
        <span><span class="legend-swatch" style="background:#c3e88d"></span> 草原</span>
        <span><span class="legend-swatch" style="background:#4f9e58"></span> 森林</span>
        <span><span class="legend-swatch" style="background:#b09383"></span> 山脉</span>
        <span><span class="legend-swatch" style="background:#7d8a6d"></span> 沼泽</span>
        <span><span class="legend-swatch" style="background:#5b8def"></span> 海洋</span>
        <span><span class="legend-swatch" style="background:#2e8b8b"></span> 海底森林</span>
        <span><span class="legend-swatch" style="background:#35597e"></span> 海底油田</span>
        <span><GameIcon kind="buildings" :id="1" :size="16" /> 玩家城市</span>
        <span><span class="legend-swatch legend-kou"></span> 寇据点（可征服不占领，2h 重刷）</span>
        <span><GameIcon kind="nav" :id="5" :size="16" /> 已占领野地</span>
        <span class="text-muted">地形分布：中部海洋 15%（01-世界系统 §3），外部陆地环绕；格内数字 = 地块等级，海洋野地同样可侦查/掠夺/征服/采集</span>
      </div>

      <!-- 全服城市：地图视口只有 15×15，远处玩家城市在这里直接列出；悬停看战力，点击跳转 -->
      <div class="card all-cities-card mt-2">
        <div class="card-header py-2 d-flex align-items-center gap-2">
          <span class="fw-bold small">🌍 全服城市</span>
          <span class="small text-muted">悬停查战力，直接侦查/掠夺/征服；点击行跳转到坐标</span>
          <button class="btn btn-sm btn-outline-secondary ms-auto py-0" @click="loadCities">刷新</button>
        </div>
        <div class="all-cities-list">
          <div v-for="c in mapCities" :key="c.cityId" class="all-city-row"
               :class="{ 'is-me': isMyCity(c) }"
               @mouseenter="showHover(cityAsTile(c), $event)"
               @mousemove="moveHover($event)"
               @mouseleave="hideHoverLater"
               @click="focusCity(c)">
            <span class="city-row-name">{{ c.cityName }}</span>
            <span class="city-row-player">{{ c.playerName }}<span v-if="isMyCity(c)" class="me-tag">我</span></span>
            <span class="city-row-coord">({{ c.x }},{{ c.y }})</span>
            <span class="city-row-level">市政 Lv{{ c.townhallLevel }}</span>
            <span class="city-row-power">⚔ {{ fmtPower(c.power) }}</span>
            <span class="city-row-acts">
              <button v-for="a in ACTS" :key="a.type" class="btn btn-sm btn-outline-info py-0 px-1"
                      :disabled="isMyCity(c)"
                      @click.stop="openCityRowAction(c, a.type)">{{ a.name }}</button>
            </span>
          </div>
        </div>
      </div>

      <!-- 城市悬停卡：战力 + 直接行动 -->
      <div v-if="hoverTile" class="city-hover" :style="hoverStyle" @mouseenter="keepHover" @mouseleave="hideHoverLater">
        <div class="d-flex align-items-center gap-1">
          <strong>{{ hoverTile.cityName }}</strong>
          <span v-if="isOwnTile(hoverTile)" class="me-tag">我</span>
          <span v-else class="enemy-tag">敌</span>
          <span class="ms-auto small text-muted">({{ hoverTile.x }},{{ hoverTile.y }})</span>
        </div>
        <div class="small mt-1">{{ hoverTile.playerName ?? '未知玩家' }} · 市政 Lv{{ hoverTile.townhallLevel ?? '?' }}</div>
        <div class="hover-power">⚔ 战斗力 <strong>{{ fmtPower(hoverTile.power) }}</strong></div>
        <div v-if="!isOwnTile(hoverTile)" class="d-flex gap-1 mt-2">
          <button v-for="a in ACTS" :key="a.type" class="btn btn-sm btn-outline-info py-0 px-2"
                  @click.stop="openCityAction(hoverTile, a.type)">{{ a.name }}</button>
        </div>
        <div v-else class="small text-muted mt-2">我的城市 · 点击查看详情</div>
      </div>

      <!-- 选中地块弹窗 -->
      <div v-if="selected" class="overlay" @click.self="selected = null">
        <div class="dialog march-dialog">
          <div class="d-flex mb-2">
            <strong>地块 ({{ selected.x }}, {{ selected.y }})</strong>
            <button class="btn-close ms-auto" @click="selected = null"></button>
          </div>
          <div class="march-layout">
            <div class="march-left">
          <div class="tile-info mb-2">
            <div v-if="selected.status !== 4">地形：<strong :style="{ color: TERRAIN_META[selected.terrain]?.color }">{{ TERRAIN_META[selected.terrain]?.name }}</strong></div>
            <div>等级：<strong>Lv{{ selected.level }}</strong></div>
            <div>状态：<strong>{{ STATUS_META[selected.status]?.name }}</strong>
              <span v-if="selected.ownerCityId" class="text-muted">（{{ selected.cityName ?? `城市 #${selected.ownerCityId}` }}）</span></div>
            <div v-if="selected.cityName" class="tile-city-card">
              <div><strong>{{ selected.cityName }}</strong>
                <span v-if="isOwnTile(selected)" class="me-tag ms-1">我的城市</span>
                <span v-else class="enemy-tag ms-1">其他玩家</span>
              </div>
              <div class="small mt-1">玩家：<strong>{{ selected.playerName ?? '未知' }}</strong> · 市政中心 Lv{{ selected.townhallLevel ?? '?' }}</div>
              <div class="small">⚔ 战斗力：<strong class="text-warning">{{ fmtPower(selected.power) }}</strong></div>
              <div v-if="selected.status !== 2" class="small text-muted mt-1">该野地归属于此城市，不是城市本体；攻击此地块只影响野地驻军与归属。</div>
            </div>

          <!-- 寇据点：不是普通野地，不显示地形加成/采集，也不能征服 -->
          <div v-if="selected.status === 4" class="kou-card mb-2">
            <div class="d-flex align-items-center gap-2">
              <strong>寇据点</strong>
              <span class="badge text-bg-warning">不可占领</span>
            </div>
            <div class="small mt-1">
              系统或玩家制造的高价值 NPC 据点，守军、城防和科技会随等级强化，每 2 小时整体重刷。
              <strong>可以侦查、掠夺或征服，但征服后地块仍归寇、不会被占领</strong>；每次胜利都可获得奖励，因此可以反复刷。
            </div>
            <div class="small text-muted mt-1">等级 Lv{{ selected.level }} · 2 小时重刷 · 守军 / 城防 / 科技按寇等级结算</div>
          </div>

          <!-- 地块加成 / 采集奖励预览：让玩家在出征前看到收益 -->
          <div v-if="selected.status !== 2 && selected.status !== 4" class="tile-reward-card mb-2">
            <div class="d-flex align-items-center gap-2">
              <strong class="small">地块加成 / 采集奖励</strong>
              <span class="small text-muted ms-auto">{{ tileRewardNote(selected) }}</span>
            </div>
            <div class="d-flex flex-wrap gap-1 mt-1">
              <span v-for="r in tileBonusRows(selected)" :key="r.key" class="reward-chip">
                <GameIcon kind="resources" :id="RES_ID[r.key]" :size="16" /> {{ r.name }} +{{ r.pct }}%
              </span>
              <span v-if="!tileBonusRows(selected).length" class="small text-muted">该地形没有资源加成</span>
            </div>
            <div class="small mt-2">
              <span class="text-muted">采集可得：</span>
              <strong v-if="tileBonusRows(selected).length">
                {{ tileBonusRows(selected).map(r => r.name).join('、') }}
              </strong>
              <span v-else class="text-muted">—</span>
            </div>
            <div v-if="tileJewels(selected).length" class="mt-2">
              <div class="small">
                <span class="text-muted">可能珠宝：</span>
                <span v-for="j in tileJewels(selected)" :key="j.type" class="reward-chip jewel-chip ms-1" :title="j.desc">
                  <GameIcon kind="jewels" :id="j.type" :size="20" /> {{ j.name }}
                </span>
              </div>
              <div class="small text-muted mt-1">每满 8 小时一次 20% 判定；满 24 小时额外保底 1 颗，最多 4 颗。</div>
            </div>
            <div v-else class="small text-muted mt-2">该地形没有珠宝产出。</div>
            <div v-if="selected.status === 1 && selected.defenderTech != null" class="tile-defender-info mt-2">
              <div class="small">
                <strong>野地守军</strong>　科技 Lv{{ selected.defenderTech }} · 最多 {{ selected.defenderMaxTypes }} 个兵种
              </div>
              <div class="small text-muted mt-1">
                预计兵力 {{ fmtNum(selected.defenderMinCount) }} ~ {{ fmtNum(selected.defenderMaxCount) }}；
                Lv1–5 无科技，Lv6–10 科技 Lv1–Lv5；Lv6+ 最多 4 兵种，Lv1–5 最多 2 兵种；L9 起最低突击火箭炮，L10 只保留重装/高阶兵；兵力已整体减半。
              </div>
            </div>
            <div class="small text-muted mt-1">采集量由驻军负重和等级加成决定，8 小时封顶。</div>
          </div>

          <template v-if="isOwnTile(selected)">
            <div class="alert alert-secondary py-2 small mb-0">这是你的城市，前往「城市内政」管理，前往「部队出征」查看军队。</div>
          </template>
          <template v-else-if="isOwnWildland(selected)">
            <div class="alert alert-info py-2 small mb-2">
              这是你的已占领野地。可派兵驻守、把城市资源运到驻军携带池，或把驻军资源采集回城。
              <div class="mt-1">本次操作从「<strong>{{ actionCityName }}</strong>」出发；出征/召回部队与军官都会回到该城。</div>
            </div>
            <div class="mb-1 fw-bold small">野地操作</div>
            <div v-for="a in WILD_ACTS" :key="a.type" class="act-row" :class="{ active: actType === a.type }"
                 @click="pickAct(a.type)">
              <div>
                <strong>{{ a.name }}</strong>
                <div class="small text-muted">{{ a.desc }}</div>
              </div>
              <span v-if="actType === a.type" class="text-primary">✓ 已选</span>
            </div>
          </template>
          <template v-else>
            <div class="mb-1 fw-bold small">{{ selected.status === 4 ? '寇据点行动（可征服，不占领）' : '出征行动（第一章：失败/平局/撤退不结算奖励）' }}</div>
            <div v-for="a in (selected.status === 4 ? KOU_ACTS : ACTS)" :key="a.type" class="act-row" :class="{ active: actType === a.type }"
                 @click="pickAct(a.type)">
              <div>
                <strong>{{ a.name }}</strong>
                <div class="small text-muted">{{ a.desc }}</div>
              </div>
              <span v-if="actType === a.type" class="text-primary">✓ 已选</span>
            </div>
          </template>

            </div>
            </div>
            <div class="march-right">
          <!-- 右侧只放指挥配置；行动列表在左侧 -->
          <template v-if="isOwnWildland(selected)">
            <div v-if="actType >= 4" class="mt-2 border-top pt-2">
              <div class="fw-bold small mb-1">编成</div>
              <div class="d-flex justify-content-between align-items-center small mb-2" :class="overUnitCap ? 'text-danger fw-bold' : 'text-muted'">
                <span>已选 {{ totalSel.toLocaleString() }}</span>
                <span>单支上限 {{ unitCapText }}</span>
              </div>
              <div v-if="!ownedTroops.length" class="small text-muted mb-2">
                当前城市没有存量部队 — 先到「我的部队」训练
              </div>
              <div v-for="t in ownedTroops" :key="t.id" class="d-flex align-items-center gap-2 mb-1 small">
                <span style="min-width: 110px" class="d-inline-flex align-items-center gap-1">
                  <GameIcon kind="troops" :id="t.id" :size="18" /> {{ t.name }}
                  <span class="text-muted">×{{ t.owned }}</span>
                </span>
                <input v-model.number="sel[t.id]" type="number" min="0" :max="t.owned"
                       class="form-control form-control-sm" style="width: 90px" />
                <button class="btn btn-sm btn-outline-secondary py-0" @click="maxOut(t.id, t.owned)">全派</button>
              </div>

              <div v-if="actType === 4 || actType === 5" class="mt-2">
                <div class="fw-bold small mb-1">
                  {{ actType === 4 ? '携带资源（可选；计入可用载重，抵达后进入驻军携带池）' : '运输资源（卸到目的地驻军；不占负重上限）' }}
                </div>
                <div v-for="k in ['food', 'stone', 'oil', 'rare', 'gold']" :key="k"
                     class="d-flex align-items-center gap-2 mb-1 small">
                  <span style="min-width: 110px" class="d-inline-flex align-items-center gap-1"><GameIcon kind="resources" :id="RES_ID[k]" :size="16" /> {{ RES_LABEL[k] }}</span>
                  <input v-model.number="cargo[k]" type="number" min="0" :max="maxCargo(k)"
                         class="form-control form-control-sm" style="width: 130px" />
                  <span class="text-muted">库存 {{ maxCargo(k).toLocaleString() }}</span>
                  <button class="btn btn-sm btn-outline-secondary py-0" @click="cargo[k] = maxCargo(k)">全部</button>
                </div>
                <div class="small text-muted">
                  合计 {{ cargoTotal.toLocaleString() }}；{{ actType === 5 ? '运输队兵力仍需选择。' : '不选资源则只派兵驻守。' }}
                </div>
                <div v-if="actType === 4 && march" class="small mt-1" :class="cargoOver ? 'text-danger fw-bold' : 'text-muted'">
                  可用载重 {{ march.carry.toLocaleString() }}；已携带 {{ cargoTotal.toLocaleString() }}
                  <template v-if="cargoOver"> — 超出可用载重，请减少资源或增加部队</template>
                </div>
              </div>

              <div v-if="marchErr" class="alert alert-warning py-1 small mb-2">{{ marchErr }}</div>
              <div v-if="march" class="march-box small mb-2">
                <div>距离 <strong>{{ march.distance }}</strong> 格 · 部队速度 <strong>{{ march.speed }}</strong></div>
                <div>行军时间 <strong>{{ fmtSec(march.marchSec) }}</strong>（T = D/V×偏移量，11.1）</div>
                <RaceBonusHint only="march" compact />
                <div v-if="march.residentHalf" class="text-success">起点、终点均为己方：时间与石油消耗均 ×0.5</div>
                <div :class="{ 'text-danger fw-bold': oilShort }">
                  石油消耗 <strong>{{ march.oilCost }}</strong>（往返，11.4）
                  <template v-if="oilShort">— 你只有 {{ march.cityOil }}，石油不足！</template>
                </div>
              </div>
              <div v-else class="small text-muted mb-2">选择兵种数量后自动测算行军时间与油耗</div>

              <button class="btn btn-sm btn-primary"
                      :disabled="launching || totalSel === 0 || oilShort || (actType === 5 && cargoTotal === 0) || cargoOver || overUnitCap"
                      @click="send">
                {{ launching ? '处理中…' : '发起' + allActs.find(a => a.type === actType)?.name }}
              </button>
              <div v-if="totalSel === 0" class="small text-muted mt-1">编队为空，不能出发</div>
              <div v-if="overUnitCap" class="small text-danger mt-1">超过单支上限 {{ unitCapText }}，请减少部队</div>
              <div v-if="actType === 5 && cargoTotal === 0" class="small text-muted mt-1">运输资源为 0</div>
              <div v-if="actType === 4 && cargoOver" class="small text-danger mt-1">派遣资源超过可用载重，不能出发</div>
              <div v-if="launchMsg" class="alert alert-success py-1 small mt-2 mb-0">{{ launchMsg }}</div>
              <div v-if="launchErr" class="alert alert-danger py-1 small mt-2 mb-0">{{ launchErr }}</div>
            </div>
            <div v-else class="small text-muted">请在左侧选择野地操作。</div>
          </template>

          <!-- 野地 / 寇 / 他人城市：右侧编成；行动列表在左侧 -->
          <template v-else-if="!isOwnTile(selected)">
            <div v-if="actType" class="mt-2 border-top pt-2">
              <div class="fw-bold small mb-1">编成</div>
              <div class="d-flex justify-content-between align-items-center small mb-2" :class="overUnitCap ? 'text-danger fw-bold' : 'text-muted'">
                <span>已选 {{ totalSel.toLocaleString() }}</span>
                <span>单支上限 {{ unitCapText }}</span>
              </div>
              <div v-if="!ownedTroops.length" class="small text-muted mb-2">
                当前城市没有存量部队 — 先到「我的部队」训练
              </div>
              <div v-for="t in ownedTroops" :key="t.id" class="d-flex align-items-center gap-2 mb-1 small">
                <span style="min-width: 110px" class="d-inline-flex align-items-center gap-1">
                  <GameIcon kind="troops" :id="t.id" :size="18" /> {{ t.name }}
                  <span class="text-muted">×{{ t.owned }}</span>
                </span>
                <input v-model.number="sel[t.id]" type="number" min="0" :max="t.owned"
                       class="form-control form-control-sm" style="width: 90px" />
                <button class="btn btn-sm btn-outline-secondary py-0" @click="maxOut(t.id, t.owned)">全派</button>
              </div>
              <div class="mb-2 mt-1">
                <label class="form-label small mb-0">带队军官</label>
                <div class="officer-picker">
                  <button type="button" class="officer-choice" :class="{ active: officerId == null }"
                          @click="officerId = null">
                    <span class="oc-name">不派军官</span>
                    <span class="oc-meta">无军官加成</span>
                  </button>
                  <button v-for="o in freeOfficers" :key="o.id" type="button"
                          class="officer-choice" :class="{ active: officerId === o.id }"
                          @click="officerId = o.id">
                    <span class="oc-stars">{{ '★'.repeat(o.star) }}</span>
                    <span class="oc-name">{{ o.nickname ?? o.name }}<span v-if="officerId === o.id" class="oc-check">✓</span></span>
                    <span class="oc-meta">{{ o.typeName }} · 军{{ o.mil }} · 学{{ o.scholar }} · 后{{ o.logi }}</span>
                  </button>
                </div>
                <div v-if="!freeOfficers.length" class="small text-muted mt-1">
                  参谋部没有空闲军官（市长、带队中、采集中的军官不显示）
                </div>
                <div v-else class="small text-muted mt-1">
                  只显示参谋部当前空闲的军官；点击卡片选择，避免误选。
                </div>
              </div>

              <div v-if="actType >= 1 && actType <= 3" class="mb-2">
                <label class="form-label small mb-1">阵法</label>
                <select v-model.number="formationId" class="form-select form-select-sm" style="max-width: 240px">
                  <option v-for="f in formationOptions" :key="f.id" :value="f.id">
                    {{ f.name }}<template v-if="f.level"> · Lv{{ f.level }}</template>
                  </option>
                </select>
                <div class="formation-info mt-1">
                  <div class="small"><span class="text-muted">效果：</span><strong>{{ selectedFormation?.effect ?? '无额外阵法加成' }}</strong></div>
                  <div v-if="selectedFormation?.nextEffect" class="small text-muted">下一级：{{ selectedFormation.nextEffect }}</div>
                  <div v-if="selectedFormation?.bigNames?.length" class="formation-counters small">
                    <span class="counter-label counter-big">大克</span>
                    <span v-for="n in selectedFormation.bigNames" :key="n" class="counter-tag">{{ n }}</span>
                    <span v-if="selectedFormation?.smallNames?.length" class="counter-label counter-small ms-2">小克</span>
                    <span v-for="n in selectedFormation?.smallNames ?? []" :key="n" class="counter-tag">{{ n }}</span>
                  </div>
                  <div class="small text-muted mt-1">
                    已掌握、每场只能带 1 个；阵法等级在「指挥部 → 阵法」研习。
                  </div>
                </div>
              </div>

              <!-- 实时行军测算（11.1/11.4）：距离 / 速度 / 时间 / 负重 / 油耗 -->
              <div v-if="marchErr" class="alert alert-warning py-1 small mb-2">{{ marchErr }}</div>
              <div v-if="march" class="march-box small mb-2">
                <div>距离 <strong>{{ march.distance }}</strong> 格 · 部队速度 <strong>{{ march.speed }}</strong></div>
                <div>行军时间 <strong>{{ fmtSec(march.marchSec) }}</strong>（T = D/V×偏移量，11.1）</div>
                <div v-if="march.residentHalf" class="text-success">起点、终点均为己方：时间与石油消耗均 ×0.5</div>
                <div :class="{ 'text-danger fw-bold': oilShort }">
                  石油消耗 <strong>{{ march.oilCost }}</strong>（往返，11.4）
                  <template v-if="oilShort">— 你只有 {{ march.cityOil }}，石油不足！</template>
                  <template v-else>（现有 {{ march.cityOil }}）</template>
                </div>
                <div :class="{ 'text-danger fw-bold': march.carry < 0 }">
                  总负重 {{ march.load }} → 可用装载量 <strong>{{ march.carry }}</strong>（负重−油耗）
                  <template v-if="march.carry < 0">— 负重不足，无法出征！</template>
                </div>
              </div>
              <div v-else class="small text-muted mb-2">选择兵种数量后自动测算行军时间与油耗</div>

              <button class="btn btn-sm btn-primary" :disabled="launching || totalSel === 0 || oilShort || loadShort || overUnitCap" @click="send">
                {{ launching ? '出征中…' : '发起' + ACTS.find(a => a.type === actType)?.name }}
              </button>
              <div v-if="totalSel === 0" class="small text-muted mt-1">编队为空，不能出征</div>
              <div v-if="overUnitCap" class="small text-danger mt-1">超过单支上限 {{ unitCapText }}，请减少部队</div>
              <div v-if="launchMsg" class="alert alert-success py-1 small mt-2 mb-0">{{ launchMsg }}</div>
              <div v-if="launchErr" class="alert alert-danger py-1 small mt-2 mb-0">{{ launchErr }}</div>
            </div>
            <div v-else class="small text-muted">请在左侧选择行动。</div>
          </template>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.map-cell {
  width: 46px;
  height: 46px;
  cursor: var(--game-cursor-pointer, pointer);
  user-select: none;
}
.map-cell:hover {
  outline: 2px solid #ffc107;
}
.cell-selected {
  outline: 3px solid #0d6efd;
}
.coords {
  font-size: 0.62rem;
  line-height: 1;
  opacity: 0.75;
}
.symbol {
  line-height: 1;
}
.map-status-icon {
  display: block;
  margin: 0 auto;
  filter: drop-shadow(0 1px 2px rgba(0, 0, 0, .45));
}
.lvl {
  font-size: 0.66rem;
  line-height: 1;
  font-weight: 600;
}
.axis-cell {
  width: 46px;
  height: 18px;
}
/* Y 轴标签与行等高（46px），一标签对一行 */
.axis-y {
  width: 34px;
  height: 46px;
}
.cell-kou {
  background: repeating-linear-gradient(135deg, #3a1b20, #3a1b20 6px, #4c252b 6px, #4c252b 12px) !important;
  color: #ffd3d3 !important;
}
.cell-kou .symbol {
  color: #ff6b6b;
  text-shadow: 0 0 6px rgba(255, 0, 0, .65);
}
.legend-kou {
  background: repeating-linear-gradient(135deg, #3a1b20, #3a1b20 3px, #4c252b 3px, #4c252b 6px);
  border-color: #8c3d46;
}
.kou-card {
  background: #2a171b;
  border: 1px solid #6b3039;
  border-radius: 8px;
  padding: 9px 10px;
  color: #f3d7da;
}
.legend-swatch {
  display: inline-block;
  width: 14px;
  height: 14px;
  border: 1px solid #ccc;
  border-radius: 3px;
  vertical-align: middle;
  margin-right: 4px;
}
.overlay {
  position: fixed; inset: 0;
  background: rgba(0, 0, 0, 0.55);
  display: flex; align-items: center; justify-content: center;
  z-index: 1050;
  cursor: var(--game-cursor-pointer, pointer);
}
.dialog {
  background: #212529;
  border: 1px solid #2a2f36;
  border-radius: 10px;
  padding: 16px;
  width: 90%;
  max-width: 420px;
  max-height: 88vh;
  overflow-y: auto;
  cursor: var(--game-cursor-default, default);
}
.tile-reward-card {
  background: #10141a;
  border: 1px solid #2f3b49;
  border-radius: 8px;
  padding: 9px 10px;
  line-height: 1.5;
}
.reward-chip {
  display: inline-block;
  background: #183424;
  border: 1px solid #2f6b46;
  border-radius: 999px;
  padding: 1px 8px;
  font-size: 0.78rem;
  color: #a7e0ba;
}
.jewel-chip {
  background: #2a2342;
  border-color: #5d4b8a;
  color: #d8c7ff;
  cursor: help;
}
.tile-defender-info {
  background: #1a1710;
  border: 1px solid #5c4a25;
  border-radius: 6px;
  padding: 6px 8px;
  color: #f0d79a;
}
.tile-info { font-size: 0.9rem; line-height: 1.7; }
.march-box {
  background: #10141a;
  border: 1px solid #2a2f36;
  border-radius: 8px;
  padding: 8px 10px;
  line-height: 1.6;
}
.act-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  border: 1px solid #2a2f36;
  border-radius: 8px;
  padding: 8px 10px;
  margin-bottom: 6px;
  cursor: var(--game-cursor-pointer, pointer);
  user-select: none;
}
.act-row:hover { border-color: #0d6efd; }
.act-row.active { border-color: #0d6efd; background: #14243a; }

.officer-picker {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  max-width: 620px;
}
.officer-choice {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 1px;
  text-align: left;
  background: #141a22;
  border: 1px solid #2c3542;
  border-radius: 8px;
  padding: 6px 9px;
  color: #d6deea;
  line-height: 1.35;
}
.officer-choice:hover { border-color: #3d6fa8; background: #172231; }
.officer-choice.active { border-color: #0d6efd; background: #142844; box-shadow: inset 0 0 0 1px #0d6efd; }
.officer-choice .oc-stars { color: #ffc107; font-size: 0.78rem; letter-spacing: 1px; }
.officer-choice .oc-name { font-size: 0.88rem; font-weight: 600; }
.officer-choice .oc-check { color: #6ee7a8; margin-left: 6px; }
.officer-choice .oc-meta { color: #91a0b5; font-size: 0.74rem; }
.march-dialog {
  width: min(1100px, 94vw);
  max-width: 1100px;
}
.march-layout {
  display: grid;
  grid-template-columns: minmax(0, 0.92fr) minmax(0, 1.08fr);
  gap: 18px;
  align-items: start;
}
.march-left,
.march-right { min-width: 0; }
.march-right {
  border-left: 1px solid #2a3038;
  padding-left: 18px;
}
.formation-info {
  background: #10141a;
  border: 1px solid #2a3038;
  border-radius: 7px;
  padding: 8px 10px;
  max-width: 620px;
}
.formation-counters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  margin-top: 4px;
}
.counter-label { font-weight: 600; }
.counter-big { color: #7cc4ff; }
.counter-small { color: #f0b772; }
.counter-tag {
  display: inline-block;
  padding: 0 6px;
  border-radius: 999px;
  background: #1a2430;
  border: 1px solid #34465b;
  color: #d6e4f5;
  font-size: 0.72rem;
}
@media (max-width: 700px) {
  .march-dialog { width: 94vw; }
  .march-layout { grid-template-columns: 1fr; gap: 10px; }
  .march-right { border-left: 0; padding-left: 0; border-top: 1px solid #2a3038; padding-top: 12px; }
}

@media (max-width: 640px) {
  .officer-picker { grid-template-columns: 1fr; }
}

/* 城市标记、全服城市列表与悬停卡 */
.cell-city-own { box-shadow: inset 0 0 0 1px rgba(77, 171, 247, .6); }
.cell-city-enemy { box-shadow: inset 0 0 0 1px rgba(255, 146, 43, .7); }
.city-name {
  display: block;
  max-width: 44px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: center;
  font-size: .48rem;
  line-height: 1.05;
  font-weight: 700;
  text-shadow: 0 1px 2px rgba(0, 0, 0, .8);
}
.city-name.own { color: #d8efff; }
.city-name.enemy { color: #ffe1b8; }
.all-cities-card { border-color: #2a3b4c; }
.all-cities-list { display: flex; flex-direction: column; }
.all-city-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  border-top: 1px solid #202b36;
  font-size: .78rem;
  cursor: pointer;
}
.all-city-row:hover { background: #15212c; }
.all-city-row.is-me { background: rgba(77, 171, 247, .06); }
.city-row-name { min-width: 70px; font-weight: 700; color: #e6eef6; }
.city-row-player { min-width: 76px; color: #9fb1c2; }
.city-row-coord { min-width: 66px; color: #8da3b5; font-variant-numeric: tabular-nums; }
.city-row-level { min-width: 72px; color: #8da3b5; }
.city-row-power { margin-left: auto; color: #ffd166; font-weight: 700; white-space: nowrap; }
.city-row-acts { display: flex; gap: 3px; }
.me-tag, .enemy-tag {
  display: inline-block; border-radius: 3px; padding: 0 4px; margin-left: 4px;
  font-size: .62rem; line-height: 15px; vertical-align: 1px;
}
.me-tag { color: #a5d8ff; background: rgba(77, 171, 247, .18); border: 1px solid #2f6fa8; }
.enemy-tag { color: #ffc078; background: rgba(255, 146, 43, .16); border: 1px solid #8a5a25; }
.city-hover {
  position: fixed; z-index: 3000; width: 235px;
  background: #0f1820; border: 1px solid #48657e; border-radius: 8px;
  padding: 9px 10px; box-shadow: 0 10px 28px rgba(0, 0, 0, .65);
  pointer-events: auto;
}
.hover-power { margin-top: 4px; font-size: .8rem; color: #ffd166; }
.hover-power strong { font-size: .95rem; }
@media (max-width: 760px) {
  .all-city-row { flex-wrap: wrap; }
  .city-row-power { margin-left: 0; }
  .city-row-acts { width: 100%; }
}


.tile-city-card { background: #101b26; border: 1px solid #2c4357; border-radius: 7px; padding: 7px 8px; margin-bottom: 8px; }

</style>
