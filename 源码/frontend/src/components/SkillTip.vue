<script setup lang="ts">
import { computed, ref } from 'vue'
import { skillDef, skillEffect, skillNextEffect } from '@/data/officerSkills'

const props = defineProps<{ name: string; level: number }>()
const open = ref(false)
const position = ref({ left: 0, top: 0, above: false })
const info = computed(() => skillDef(props.name))
const current = computed(() => skillEffect(props.name, props.level))
const next = computed(() => skillNextEffect(props.name, props.level))

/** 用 fixed 定位，避免被军官弹窗的滚动容器裁切。 */
function show(e: MouseEvent | FocusEvent) {
  const el = e.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  const width = 320
  const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 12))
  const above = rect.top > 260
  position.value = { left, top: above ? rect.top - 8 : rect.bottom + 8, above }
  open.value = true
}

function hide() {
  open.value = false
}
</script>

<template>
  <span class="skill-tip" tabindex="0" @mouseenter="show" @mouseleave="hide"
        @focus="show" @blur="hide" @keydown.esc="hide">
    <slot>{{ name }} {{ level }}级</slot>
    <Teleport to="body">
      <div v-if="open" class="skill-pop" :class="{ above: position.above }"
           :style="{ left: position.left + 'px', top: position.top + 'px' }" role="tooltip">
        <div class="d-flex align-items-center gap-2">
          <strong>{{ name }}</strong>
          <span class="badge text-bg-secondary">{{ level }} 级</span>
          <span class="badge text-bg-dark border">{{ info.tag }}</span>
        </div>
        <div class="skill-desc">{{ info.desc }}</div>
        <div class="skill-effect">
          <span class="skill-label">当前 Lv{{ level }}</span>{{ current }}
        </div>
        <div class="skill-effect next">
          <span class="skill-label">{{ level >= 3 ? '满级' : `下一级 Lv${level + 1}` }}</span>{{ next }}
        </div>
      </div>
    </Teleport>
  </span>
</template>

<style scoped>
.skill-tip {
  border-bottom: 1px dotted #6ea8fe;
  cursor: help;
  outline: none;
}
.skill-pop {
  position: fixed;
  z-index: 3000;
  width: 320px;
  max-width: calc(100vw - 24px);
  background: #11161c;
  border: 1px solid #3d4650;
  border-radius: 8px;
  padding: 10px 12px;
  box-shadow: 0 8px 28px rgba(0, 0, 0, .55);
  color: #dbe3ec;
  font-size: .78rem;
  line-height: 1.55;
  pointer-events: none;
}
.skill-pop.above { transform: translateY(-100%); }
.skill-desc {
  margin-top: 6px;
  padding-bottom: 6px;
  border-bottom: 1px dashed #2f3740;
  color: #aeb8c4;
}
.skill-effect { margin-top: 5px; color: #e7edf5; }
.skill-effect.next { color: #9fd5b0; }
.skill-label {
  display: inline-block;
  min-width: 76px;
  margin-right: 6px;
  color: #7f8b98;
}
</style>
