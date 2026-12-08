<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { techApi, type TechInfo, type TechView } from '@/api/game'
import { useCityStore } from '@/stores/city'
import AccelDialog from '@/components/AccelDialog.vue'
import RaceBonusHint from '@/components/RaceBonusHint.vue'

// 科技研究（10-科技系统）：科研中心固定 2 槽（账号级），完成才生效，取消返还 80%
const store = useCityStore()
const data = ref<TechView | null>(null)
const err = ref('')
const actionErr = ref('')
const okMsg = ref('')
const busyId = ref(0)
const filter = ref('全部')
const accel = ref<{ targetType: string; targetId: number; label: string; finishAt: number } | null>(null)

const CATS = ['全部', '生产', '军事', '城市']
const CAT_BADGE: Record<string, string> = { 生产: 'text-bg-success', 军事: 'text-bg-danger', 城市: 'text-bg-primary' }

const shown = computed(() =>
 data.value?.techs.filter(t => filter.value === '全部' || t.category === filter.value) ?? [])

function fmtTime(sec: number) {
 const h = Math.floor(sec / 3600)
 if (h >= 1) return `${h} 小时 ${Math.floor((sec % 3600) / 60)} 分`
 return `${Math.floor(sec / 60)} 分钟`
}

function remaining(finishAt: number) {
 const s = Math.max(0, Math.floor((finishAt - Date.now()) / 1000))
 const h = Math.floor(s / 3600)
 return h >= 1 ? `${h}时${Math.floor((s % 3600) / 60)}分` : `${Math.floor(s / 60)}分${s % 60}秒`
}

function costText(t: TechInfo) {
 const c = t.nextCost
 if (!c) return ''
 const parts: string[] = []
 if (c.food) parts.push(`粮${c.food.toLocaleString()}`)
 if (c.stone) parts.push(`矿${c.stone.toLocaleString()}`)
 if (c.oil) parts.push(`油${c.oil.toLocaleString()}`)
 if (c.rare) parts.push(`稀${c.rare.toLocaleString()}`)
 parts.push(`金${c.gold.toLocaleString()}`)
 return parts.join(' / ')
}

async function load() {
 err.value = ''
 try {
 data.value = await techApi.view(store.currentCityId)
 } catch (e: any) {
 err.value = e?.message ?? '加载失败'
 }
}

async function start(t: TechInfo) {
 busyId.value = t.id
 actionErr.value = ''
 okMsg.value = ''
 try {
 await techApi.start(store.currentCityId, t.id)
 okMsg.value = `「${t.name}」${t.level + 1} 级研究已开始（完成才生效，10.4）`
 await load()
 } catch (e: any) {
 actionErr.value = e?.message ?? '开始研究失败'
 } finally {
 busyId.value = 0
 }
}

function openAccel(p: { id: number; name: string; targetLevel: number; finishAt: number }) {
 accel.value = {
 targetType: 'tech',
 targetId: p.id,
 label: `科技 · ${p.name} 升 ${p.targetLevel} 级`,
 finishAt: p.finishAt,
 }
}

async function onAccelApplied(message: string, finished = false) {
 if (finished) accel.value = null
 okMsg.value = message
 await load()
}

async function cancelProject(id: number) {
 actionErr.value = ''
 try {
 await techApi.cancel(id)
 okMsg.value = '研究已取消，返还 80% 黄金与资源'
 await load()
 } catch (e: any) {
 actionErr.value = e?.message ?? '取消失败'
 }
}

onMounted(load)
</script>

<template>
 <div class="container py-3" style="max-width: 1100px">
 <div class="d-flex align-items-center mb-3">
 <h5 class="mb-0">科技研究 <span class="text-muted small">科研中心 {{ data?.labLevel ?? '—' }} 级 · 每城 2 个研究槽（10.4.1）</span></h5>
 <button class="btn btn-sm btn-outline-light ms-auto" @click="load">刷新</button>
 </div>
 <RaceBonusHint only="tech" />

 <div v-if="err" class="alert alert-warning py-2">
 {{ err }}
 <div class="small text-muted mt-1">科研中心建造前置：住宅 2 级 + 市政中心 2 级 + 城墙 1 级。</div>
 </div>

 <template v-else-if="data">
 <!-- 研究槽（固定 2 个） -->
 <div class="mb-3">
 <div class="fw-bold small mb-1">本城研究中（{{ data.projects.length }}/2 · 槽满只能等完成或取消，10.1）</div>
 <div class="d-flex gap-2 flex-wrap">
 <div v-for="p in data.projects" :key="p.id" class="project-card">
 <div class="small"><strong>{{ p.name }}</strong> → {{ p.targetLevel }} 级</div>
 <div class="small text-muted">剩 {{ remaining(p.finishAt) }}（完成才生效）</div>
 <div class="d-flex gap-2 align-items-center">
 <button class="btn btn-sm btn-outline-info action-btn" @click="openAccel(p)">加速</button>
 <button class="btn btn-sm btn-outline-danger action-btn" @click="cancelProject(p.id)">取消（返还 80%）</button>
 </div>
 </div>
 <div v-if="!data.projects.length" class="text-muted small align-self-center">暂无进行中的研究</div>
 </div>
 </div>

 <div class="d-flex gap-2 mb-2">
 <button v-for="c in CATS" :key="c" class="btn btn-sm"
 :class="filter === c ? 'btn-primary' : 'btn-outline-secondary'"
 @click="filter = c">{{ c }}</button>
 <span class="ms-auto small text-muted align-self-center">黄金 {{ data.gold.toLocaleString() }} · 科技等级全账号共享，本城按科研中心/建筑等级生效</span>
 </div>

 <div v-if="okMsg" class="alert alert-success py-1 small">{{ okMsg }}</div>
 <div v-if="actionErr" class="alert alert-danger py-1 small">{{ actionErr }}</div>

 <div class="row g-2">
 <div v-for="t in shown" :key="t.id" class="col-6 col-md-4">
 <div class="tech-card" :class="{ done: t.level >= t.capLevel }">
 <div class="d-flex align-items-center">
 <strong>{{ t.name }}</strong>
 <span class="badge ms-1" :class="CAT_BADGE[t.category]">{{ t.category }}</span>
 <span class="ms-auto">已研 Lv{{ t.level }}<span class="text-muted small"> / 10</span>
 <span v-if="t.capLevel < 10" class="text-warning small ms-1" title="当前可研究上限受本城建筑等级限制">可研至{{ t.capLevel }}</span></span>
 </div>
 <div class="small mt-1" :class="t.effectiveLevel < t.level ? 'text-warning' : 'text-muted'"
 :title="t.effectiveReason ?? '本城实际生效等级'">
 本城生效 Lv{{ t.effectiveLevel }}
 <span v-if="t.effectiveLevel < t.level">{{ t.effectiveReason }}</span>
 </div>
 <div class="small text-muted mt-1">{{ t.effect }}</div>
 <div v-if="t.queued" class="small text-warning mt-1">研究中（同一科技不能重复排队）</div>
 <template v-else-if="t.nextCost">
 <div class="small mt-1">下一级成本：<span class="cost-line">{{ costText(t) }}</span></div>
 <div class="small text-muted">耗时 {{ fmtTime(t.nextCost.timeSec) }}</div>
 <button class="btn btn-sm btn-primary mt-1 py-0"
 :disabled="!t.canResearch || busyId === t.id || data.projects.length >= 2"
 @click="start(t)">▶ 研究 {{ t.level + 1 }} 级</button>
 <div v-if="!t.canResearch" class="small text-danger mt-1">{{ t.reason }}</div>
 </template>
 <div v-else class="small text-danger mt-1">{{ t.reason }}</div>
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
.project-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 padding: 8px 10px;
 min-width: 220px;
}
.tech-card {
 border: 1px solid #2a2f36;
 border-radius: 8px;
 background: #1b1f24;
 padding: 10px 12px;
 height: 100%;
}
.tech-card.done { opacity: 0.75; }
.cost-line { color: #6ee7a0; }
</style>
