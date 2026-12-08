<script setup lang="ts">
import { computed, ref } from 'vue'
import GameIcon from '@/components/GameIcon.vue'
import type { RaceView } from '@/api/game'

const props = withDefaults(defineProps<{
  view: RaceView
  mode?: 'choose' | 'change' | 'view'
  busy?: boolean
}>(), { mode: 'choose', busy: false })

const emit = defineEmits<{
  (e: 'select', raceId: number): void
  (e: 'close'): void
}>()

const picked = ref<number | null>(props.view.selectedId)
const title = computed(() => props.mode === 'change' ? '使用换族令 · 重新选择种族'
  : props.mode === 'view' ? '种族资料' : '选择种族')
const tip = computed(() => props.mode === 'change'
  ? '改族即时生效；已开始的建筑/科技/出征队列与已冻结的战斗不受影响。'
  : props.mode === 'choose'
    ? '种族为账号级，选择后影响全部城市；选错只能使用换族令更改。'
    : '三族相克：朝蟒 → 夜兔 → 夕鸮 → 朝蟒。')
</script>

<template>
  <div class="overlay race-overlay" @click.self="emit('close')">
    <div class="dialog race-picker">
      <div class="d-flex align-items-center mb-2">
        <strong>🐾 {{ title }}</strong>
        <button class="btn-close ms-auto" aria-label="关闭" @click="emit('close')"></button>
      </div>
      <p class="small text-muted mb-2">{{ tip }}</p>

      <div class="race-grid">
        <button v-for="r in view.races" :key="r.id" class="race-card"
                :class="{ selected: picked === r.id, current: r.selected }"
                :style="{ '--race-color': r.color }"
                @click="mode !== 'view' && (picked = r.id)">
          <span v-if="r.selected" class="race-current">当前</span>
          <span class="race-icon"><GameIcon kind="race" :id="r.id" :size="48" /></span>
          <span class="race-name">{{ r.name }}</span>
          <span class="race-counter">克制 {{ r.counterName }} · {{ r.branchName }}专精</span>
          <span class="race-desc">{{ r.desc }}</span>
          <span class="race-bonuses">
            <span v-for="(b, i) in r.bonusTexts" :key="i" class="race-bonus">{{ b }}</span>
          </span>
        </button>
      </div>

      <div v-if="mode !== 'view'" class="d-flex justify-content-end gap-2 mt-3">
        <button class="btn btn-sm btn-outline-secondary" @click="emit('close')">取消</button>
        <button class="btn btn-sm btn-primary" :disabled="busy || picked === null || (mode === 'choose' && picked === view.selectedId)"
                @click="picked !== null && emit('select', picked)">
          {{ busy ? '处理中…' : mode === 'change' ? '消耗换族令并更换' : '确定选择' }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.race-overlay { z-index: 1200; }
.race-picker { max-width: 860px; width: 94%; max-height: 88vh; overflow-y: auto; }
.race-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}
.race-card {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  min-height: 280px;
  padding: 12px 10px;
  border: 1px solid #34414e;
  border-radius: 11px;
  background: #151c24;
  color: #dbe8f5;
  text-align: center;
}
.race-card:hover { border-color: var(--race-color); background: #1a242d; }
.race-card.selected {
  border-color: var(--race-color);
  background: #1d2933;
  box-shadow: 0 0 0 2px color-mix(in srgb, var(--race-color) 30%, transparent);
}
.race-icon { display: block; width: 52px; height: 52px; }
.race-name { font-size: 1.05rem; font-weight: 800; color: var(--race-color); }
.race-counter { font-size: 0.72rem; color: #9fb2c4; }
.race-desc { font-size: 0.72rem; color: #aab8c6; line-height: 1.35; min-height: 34px; }
.race-bonuses { display: flex; flex-direction: column; gap: 4px; width: 100%; margin-top: auto; }
.race-bonus {
  display: block;
  border: 1px solid #2f3b46;
  border-radius: 6px;
  background: #101820;
  color: #cfe4f5;
  font-size: 0.7rem;
  line-height: 1.3;
  padding: 3px 6px;
}
.race-current {
  position: absolute;
  top: 6px;
  right: 6px;
  border-radius: 999px;
  padding: 1px 7px;
  background: #2b2317;
  color: #f0d89a;
  border: 1px solid #7a6137;
  font-size: 0.65rem;
}
@media (max-width: 720px) {
  .race-grid { grid-template-columns: 1fr; }
  .race-card { min-height: 0; }
}
</style>
