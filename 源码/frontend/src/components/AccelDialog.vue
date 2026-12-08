<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { itemApi, type ItemInfo } from '@/api/game'
import GameIcon from '@/components/GameIcon.vue'

const props = defineProps<{
 cityId: number
 targetType: string
 targetId: number
 label: string
 finishAt: number
}>()
const emit = defineEmits<{
 (e: 'close'): void
 (e: 'applied', message: string, finished: boolean): void
}>()

const items = ref<ItemInfo[]>([])
const loading = ref(true)
const err = ref('')
const success = ref('')
const actingType = ref(0)
const now = ref(Date.now())
const finishAtMs = ref(props.finishAt)
let timer = 0

watch(() => props.finishAt, v => { finishAtMs.value = v })
const remainSec = computed(() => Math.max(0, Math.floor((finishAtMs.value - now.value) / 1000)))
const accelItems = computed(() => items.value.filter(i => [27, 28, 29, 30, 31, 32].includes(i.type)))

function fmt(sec: number) {
 const s = Math.max(0, Math.floor(sec))
 const d = Math.floor(s / 86400)
 const h = Math.floor((s % 86400) / 3600)
 const m = Math.floor((s % 3600) / 60)
 const r = s % 60
 if (d > 0) return `${d}天${h}小时`
 if (h > 0) return `${h}小时${m}分`
 if (m > 0) return `${m}分${r}秒`
 return `${r}秒`
}

function reduction(item: ItemInfo) {
 if (remainSec.value <= 0) return 0
 if (item.type === 27) return Math.round(remainSec.value * 0.3)
 if (item.type === 28) return Math.min(600, remainSec.value)
 if (item.type === 30) return Math.min(3600, remainSec.value)
 if (item.type === 31) return Math.min(10800, remainSec.value)
 if (item.type === 32) return Math.min(18000, remainSec.value)
 return remainSec.value
}

function afterText(item: ItemInfo) {
 const left = Math.max(0, remainSec.value - reduction(item))
 return left === 0 ? '立即完成' : `完成后还剩 ${fmt(left)}`
}

async function load() {
 loading.value = true
 err.value = ''
 try {
 items.value = await itemApi.my()
 } catch (e: any) {
 err.value = e?.message ?? '读取包裹失败'
 } finally {
 loading.value = false
 }
}

async function use(item: ItemInfo) {
 if (item.count <= 0 || remainSec.value <= 0) return
 actingType.value = item.type
 err.value = ''
 success.value = ''
 try {
 const r = await itemApi.use(props.cityId, item.type, {
 targetType: props.targetType,
 targetId: props.targetId,
 })
 const next = r.finishAt || (finishAtMs.value - (r.reducedSec || 0) * 1000)
 finishAtMs.value = next
 now.value = Date.now()
 item.count = Math.max(0, r.remaining ?? item.count - 1)
 const finished = next <= Date.now() + 1000
 success.value = finished
 ? '已直接完成，队列已结算'
 : `已加速，当前剩余 ${fmt(Math.max(0, Math.floor((next - Date.now()) / 1000)))}`
 emit('applied', r.message || '加速成功', finished)
 } catch (e: any) {
 err.value = e?.message ?? '使用失败'
 } finally {
 actingType.value = 0
 }
}

onMounted(() => {
 load()
 timer = window.setInterval(() => { now.value = Date.now() }, 1000)
})
onUnmounted(() => window.clearInterval(timer))
</script>

<template>
 <Teleport to="body">
 <div class="overlay" @click.self="emit('close')">
 <div class="dialog accel-dialog">
 <div class="d-flex align-items-center mb-2">
 <strong>加速队列</strong>
 <button class="btn btn-sm btn-outline-light ms-auto" @click="emit('close')">关闭</button>
 </div>
 <div class="small text-muted mb-1">{{ label }}</div>
 <div class="small mb-2">剩余 <strong>{{ fmt(remainSec) }}</strong></div>
 <div v-if="success" class="alert alert-success py-1 small">{{ success }}</div>

 <div v-if="loading" class="small text-muted">读取包裹中…</div>
 <div v-else-if="err" class="alert alert-danger py-1 small">{{ err }}</div>
 <div v-else class="accel-list">
 <div v-for="it in accelItems" :key="it.type" class="accel-item">
 <div class="accel-icon"><GameIcon kind="items" :id="it.type" :size="38" /></div>
 <div class="flex-grow-1">
 <div class="d-flex align-items-center">
 <strong class="small">{{ it.name }}</strong>
 <span class="badge text-bg-secondary ms-2">×{{ it.count }}</span>
 </div>
 <div class="small text-muted">{{ it.desc }}</div>
 <div class="small text-info">
 可减少 {{ fmt(reduction(it)) }}<span v-if="it.type === 27">（剩余时间的 30%）</span>
 <span v-if="it.type === 28">（固定 10 分钟）</span>
 <span v-if="it.type === 29">（直接完成）</span>
 <span v-if="it.type === 30">（固定 1 小时）</span>
 <span v-if="it.type === 31">（固定 3 小时）</span>
 <span v-if="it.type === 32">（固定 5 小时）</span>
 <span class="text-muted"> · {{ afterText(it) }}</span>
 </div>
 </div>
 <button class="btn btn-sm btn-primary accel-use"
 :disabled="it.count <= 0 || remainSec <= 0 || actingType === it.type"
 @click="use(it)">
 {{ actingType === it.type ? '处理中…' : '使用' }}
 </button>
 </div>
 <div v-if="!accelItems.length" class="small text-muted">包裹里没有加速道具</div>
 </div>
 <div class="small text-muted mt-2">加速只作用于当前这一条队列，消耗 1 个道具。</div>
 </div>
 </div>
 </Teleport>
</template>

<style scoped>
.overlay {
 position: fixed; inset: 0; z-index: 3000;
 display: flex; align-items: center; justify-content: center;
 padding: 16px; background: rgba(0, 0, 0, 0.62);
}
.dialog {
 background: #1b1f24; color: #e9ecef;
 border: 1px solid #343a40; border-radius: 10px;
 padding: 14px; box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
}
.accel-dialog { max-width: 560px; width: 92%; }
.accel-list { display: flex; flex-direction: column; gap: 8px; }
.accel-item {
 display: flex; align-items: center; gap: 10px;
 border: 1px solid #2a2f36; border-radius: 8px; background: #1b1f24;
 padding: 10px;
}
.accel-icon { font-size: 1.5rem; width: 34px; text-align: center; }
.accel-use { min-width: 64px; }
</style>
