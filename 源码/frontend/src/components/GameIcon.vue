<script setup lang="ts">
import { computed } from 'vue'
import { gameIconSrc, type GameIconKind } from '@/data/gameIcons'

const props = withDefaults(defineProps<{
  kind: GameIconKind
  id?: number | null
  size?: number | string
  alt?: string
}>(), { size: 24, id: null, alt: '' })

const src = computed(() => gameIconSrc(props.kind, props.id))
const px = computed(() => typeof props.size === 'number' ? `${props.size}px` : props.size)
</script>

<template>
  <img v-if="src" :src="src" :alt="alt" :style="{ width: px, height: px }"
       class="game-icon" loading="lazy" draggable="false" />
</template>

<style scoped>
.game-icon {
  display: inline-block;
  flex: none;
  object-fit: contain;
  vertical-align: middle;
  user-select: none;
  filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.45));
}
</style>
