<script setup lang="ts">
import { computed } from 'vue'
import { compactNumber, fullNumber } from '@/utils/number'

const props = defineProps<{ value: number | string | null | undefined }>()
const text = computed(() => compactNumber(props.value))
const title = computed(() => fullNumber(props.value))
</script>

<template>
  <span class="game-number" :title="title">{{ text }}</span>
</template>
