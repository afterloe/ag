<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { authApi, type CaptchaChallenge } from '@/api/game'

const emit = defineEmits<{ change: [value: { id: string; offset: number } | null] }>()
const challenge = ref<CaptchaChallenge | null>(null)
const offset = ref(0)
const loading = ref(false)
const dragging = ref(false)
const error = ref('')
const trackRef = ref<HTMLElement | null>(null)
let startX = 0
let startOffset = 0

const pieceStyle = computed(() => ({ left: `${offset.value * 0.8}%` }))
const ready = computed(() => !!challenge.value && offset.value > 0.1)
const stageStyle = computed(() => challenge.value ? { backgroundImage: `url("${challenge.value.bg}")` } : {})

async function load() {
  loading.value = true
  error.value = ''
  offset.value = 0
  emit('change', null)
  try {
    challenge.value = await authApi.captcha()
  } catch (e: any) {
    challenge.value = null
    error.value = e?.message ?? '验证码加载失败'
  } finally {
    loading.value = false
  }
}

function reset() {
  void load()
}

function clamp(v: number) {
  return Math.max(0, Math.min(100, v))
}

function onDown(e: PointerEvent) {
  if (!challenge.value || loading.value) return
  dragging.value = true
  startX = e.clientX
  startOffset = offset.value
  ;(e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId)
}

function onMove(e: PointerEvent) {
  if (!dragging.value || !challenge.value) return
  const usable = (trackRef.value?.clientWidth ?? 300) * 0.8
  if (usable <= 0) return
  offset.value = clamp(startOffset + ((e.clientX - startX) / usable) * 100)
  if (ready.value) emit('change', { id: challenge.value.id, offset: offset.value })
}

function onUp() {
  if (!dragging.value) return
  dragging.value = false
  if (challenge.value && ready.value) {
    emit('change', { id: challenge.value.id, offset: offset.value })
  } else {
    emit('change', null)
  }
}

function nudge(delta: number) {
  if (!challenge.value) return
  offset.value = clamp(offset.value + delta)
  if (ready.value) emit('change', { id: challenge.value.id, offset: offset.value })
}

onMounted(() => { void load() })
defineExpose({ reset, ready })
</script>

<template>
  <div class="captcha" :class="{ 'is-ready': ready, 'is-dragging': dragging }">
    <div v-if="error" class="captcha-error">{{ error }} <button type="button" @click="load">重试</button></div>
    <template v-else>
      <div class="captcha-stage" :style="stageStyle">
        <div v-if="loading" class="captcha-loading">验证码加载中…</div>
        <img v-if="challenge && !loading" class="captcha-piece" :src="challenge.piece" :style="pieceStyle"
             alt="" draggable="false" />
        <div class="captcha-corners" aria-hidden="true"><i /><i /><i /><i /></div>
      </div>
      <div ref="trackRef" class="captcha-track" :class="{ active: dragging }"
           @pointerdown="onDown" @pointermove="onMove" @pointerup="onUp" @pointercancel="onUp"
           @pointerleave="onUp">
        <div class="captcha-fill" :style="{ width: `${offset * 0.8 + 10}%` }"></div>
        <div class="captcha-hint" :class="{ hidden: offset > 1 }">按住滑块，拖动碎片对准缺口</div>
        <button class="captcha-handle" type="button"
                :style="{ left: `calc(${offset * 0.8}% + 1px)` }"
                aria-label="拖动验证滑块"
                @pointerdown.stop="onDown" @pointermove="onMove" @pointerup="onUp"
                @keydown.left.prevent="nudge(-2)" @keydown.right.prevent="nudge(2)">
          <span class="handle-chevrons">‹ ›</span>
        </button>
      </div>
      <div class="captcha-foot">
        <span>{{ ready ? '已对准，点击下方按钮完成验证' : '拖动滑块，使碎片对准缺口' }}</span>
        <button type="button" class="captcha-refresh" @click="load">换一张</button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.captcha { user-select: none; touch-action: none; }
.captcha-stage {
  position: relative; width: 100%; aspect-ratio: 320 / 180; overflow: hidden;
  border-radius: 10px; border: 1px solid #2b4352;
  background-color: #0b1219; background-size: 100% 100%; background-position: center;
  box-shadow: inset 0 0 0 1px rgba(103,232,249,.05);
}
.captcha-piece {
  position: absolute; top: 32.22%; width: 20%; height: 35.56%; object-fit: fill;
  filter: drop-shadow(0 4px 7px rgba(0,0,0,.55)); pointer-events: none;
}
.captcha-corners i { position: absolute; width: 10px; height: 10px; border-color: rgba(103,232,249,.65); border-style: solid; }
.captcha-corners i:nth-child(1) { left: 8px; top: 8px; border-width: 1px 0 0 1px; }
.captcha-corners i:nth-child(2) { right: 8px; top: 8px; border-width: 1px 1px 0 0; }
.captcha-corners i:nth-child(3) { left: 8px; bottom: 8px; border-width: 0 0 1px 1px; }
.captcha-corners i:nth-child(4) { right: 8px; bottom: 8px; border-width: 0 1px 1px 0; }
.captcha-loading { position: absolute; inset: 0; display: grid; place-items: center; color: #9ab0c2; font-size: 12px; background: rgba(5,10,16,.65); }
.captcha-error { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 42px; padding: 8px 10px; border: 1px solid #7f3030; border-radius: 8px; color: #ffc8c8; font-size: 12px; background: #2a1518; }
.captcha-error button, .captcha-refresh { border: 0; background: transparent; color: #67e8f9; cursor: pointer; font-size: 12px; }
.captcha-track {
  position: relative; height: 42px; margin-top: 10px; border-radius: 8px;
  border: 1px solid #27404f; background: #10171e; overflow: hidden; cursor: pointer;
}
.captcha-fill { position: absolute; inset: 0 auto 0 0; width: 0; max-width: 100%; background: linear-gradient(90deg, rgba(8,145,178,.22), rgba(34,211,238,.12)); }
.captcha-hint { position: absolute; inset: 0; display: grid; place-items: center; color: #8196a8; font-size: 12px; letter-spacing: .02em; pointer-events: none; transition: opacity .15s; }
.captcha-hint.hidden { opacity: 0; }
.captcha-handle {
  position: absolute; top: 3px; width: 36px; height: 34px; padding: 0; border-radius: 7px;
  border: 1px solid #7dd3fc; background: linear-gradient(180deg,#e0f7ff,#79cce7);
  color: #0f2b3a; font-weight: 800; font-size: 13px; line-height: 1; cursor: grab;
  box-shadow: 0 2px 10px rgba(34,211,238,.32);
}
.captcha.is-dragging .captcha-handle { cursor: grabbing; }
.captcha-handle:focus-visible { outline: 2px solid #67e8f9; outline-offset: 2px; }
.handle-chevrons { letter-spacing: -1px; }
.captcha-foot { display: flex; justify-content: space-between; align-items: center; margin-top: 6px; color: #7f95a7; font-size: 11px; }
.captcha.is-ready .captcha-foot span { color: #67e8f9; }
</style>
