<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useRaceStore } from '@/stores/race'

const props = withDefaults(defineProps<{
  only?: 'production' | 'build' | 'tech' | 'march' | 'combat'
  compact?: boolean
}>(), { compact: false })

const store = useRaceStore()
const race = computed(() => store.selected)

const KEYWORDS: Record<string, string[]> = {
  production: ['资源产出'],
  build: ['建筑成本'],
  tech: ['科技'],
  march: ['单支兵数', '石油'],
  combat: ['对战', '全属性', '暴击', '闪避', '射程'],
}

const texts = computed(() => {
  if (!race.value) return []
  const keys = props.only ? KEYWORDS[props.only] ?? [] : []
  return race.value.bonusTexts.filter(t => keys.length === 0 || keys.some(k => t.includes(k)))
})

onMounted(() => { if (!store.view) void store.load() })
</script>

<template>
  <div v-if="race && texts.length" class="race-bonus-hint" :class="{ compact }"
       :style="{ '--race-color': race.color }">
    <span class="rbh-name"><span class="rbh-paw">🐾</span>{{ race.name }}</span>
    <span v-for="(t, i) in texts" :key="i" class="rbh-item">{{ t }}</span>
  </div>
</template>

<style scoped>
.race-bonus-hint {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 8px;
  align-items: center;
  border: 1px solid color-mix(in srgb, var(--race-color, #5aa9c9) 35%, #2a3540);
  border-radius: 7px;
  background: rgba(15, 23, 32, 0.72);
  padding: 5px 8px;
  margin: 6px 0;
  font-size: 0.72rem;
  line-height: 1.35;
}
.race-bonus-hint.compact { padding: 3px 6px; margin: 4px 0; }
.rbh-name { font-weight: 800; color: #8fd3f0; white-space: nowrap; }
.rbh-paw { margin-right: 2px; }
.rbh-item {
  border: 1px solid #2f3b46;
  border-radius: 999px;
  background: #101820;
  color: #cfe4f5;
  padding: 0 6px;
  white-space: nowrap;
}
</style>
