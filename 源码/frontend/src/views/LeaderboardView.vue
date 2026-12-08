<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  leaderboardApi,
  type LeaderboardPage,
  type OfficialRankRow,
  type PowerRankRow
} from '@/api/game'
import GameIcon from '@/components/GameIcon.vue'

// 全区排行榜（新增）：战力榜（15 分钟快照）+ 官职榜（同品级按战力决序），Top30 默认 + 全服分页
const tab = ref<'power' | 'official'>('power')
const powerData = ref<LeaderboardPage | null>(null)
const officialData = ref<LeaderboardPage | null>(null)
const err = ref('')
const loading = ref(false)

const PAGE_SIZE = 30

const data = computed(() => (tab.value === 'power' ? powerData.value : officialData.value))
const rows = computed<Partial<PowerRankRow & OfficialRankRow>[]>(() => data.value?.list ?? [])
const totalPages = computed(() =>
  Math.max(1, Math.ceil((data.value?.total ?? 0) / (data.value?.size ?? PAGE_SIZE))))
const isPower = computed(() => tab.value === 'power')
const live = computed(() => (isPower.value ? powerData.value?.me.live : null) ?? null)

const RANK_BADGE = ['text-bg-warning', 'text-bg-secondary', 'text-bg-danger']

function rankBadge(rank: number) {
  return RANK_BADGE[rank - 1] ?? 'text-body-secondary'
}

function num(n?: number | null) {
  return (n ?? 0).toLocaleString()
}

async function load() {
  loading.value = true
  err.value = ''
  try {
    if (isPower.value) {
      powerData.value = await leaderboardApi.power(powerData.value?.page ?? 1, PAGE_SIZE)
    } else {
      officialData.value = await leaderboardApi.official(officialData.value?.page ?? 1, PAGE_SIZE)
    }
  } catch (e: any) {
    err.value = e?.message ?? '加载失败'
  } finally {
    loading.value = false
  }
}

function switchTab(t: 'power' | 'official') {
  if (tab.value === t) return
  tab.value = t
  if (!data.value) load()
}

function go(p: number) {
  const target = Math.min(Math.max(1, p), totalPages.value)
  if (data.value && data.value.page === target) return
  if (isPower.value && powerData.value) powerData.value.page = target
  if (!isPower.value && officialData.value) officialData.value.page = target
  load()
}

onMounted(load)
</script>

<template>
  <div class="board">
    <div class="d-flex align-items-center justify-content-between mb-3">
      <h5 class="mb-0 d-flex align-items-center"><GameIcon kind="nav" :id="9" :size="22" class="me-2" />全区排行榜</h5>
      <div class="btn-group">
        <button class="btn btn-sm" :class="isPower ? 'btn-warning' : 'btn-outline-warning'"
                @click="switchTab('power')">战斗力榜</button>
        <button class="btn btn-sm" :class="!isPower ? 'btn-warning' : 'btn-outline-warning'"
                @click="switchTab('official')">官职榜</button>
      </div>
    </div>

    <div v-if="err" class="alert alert-danger py-2">{{ err }}</div>

    <!-- 我的战绩：战力榜展示实时明细（实时值与榜上允许短暂偏差），官职榜展示官职名次 -->
    <div class="card me-card mb-3">
      <div class="card-body py-2 px-3">
        <div class="d-flex flex-wrap align-items-center gap-3">
          <span class="me-title">{{ isPower ? '我的战力' : '我的官职' }}</span>
          <template v-if="isPower">
            <span class="me-main">实时 <b>{{ num(live?.power) }}</b></span>
            <span class="me-sub">兵力 {{ num(live?.army) }}</span>
            <span class="me-sub">科技 {{ num(live?.tech) }}</span>
            <span class="me-sub">城防 {{ num(live?.defense) }}</span>
            <span class="me-sub">军官 {{ num(live?.officer) }}</span>
            <span class="me-sub">阵法 {{ num(live?.formation) }}</span>
          </template>
          <template v-else>
            <span class="me-main">{{ rows.find(r => r.me)?.rankName ?? '—' }}</span>
            <span class="me-sub">榜上战力 {{ num(data?.me.power) }}</span>
          </template>
          <span class="ms-auto me-rank">
            {{ isPower ? '榜上名次' : '官职名次' }}
            <b>{{ data?.me.rank ?? '待快照' }}</b>
          </span>
        </div>
        <div v-if="isPower" class="me-tip">系统榜每 15 分钟刷新一次；实时战力为当前精确值</div>
      </div>
    </div>

    <div class="table-responsive">
      <table class="table table-dark table-hover align-middle mb-2 board-table">
        <thead>
          <tr>
            <th style="width: 72px">#</th>
            <th>玩家</th>
            <th style="width: 128px">种族</th>
            <th style="width: 96px">城市</th>
            <th v-if="!isPower" style="width: 110px">官职</th>
            <th style="width: 120px" class="text-end">{{ isPower ? '总战力' : '战力' }}</th>
            <template v-if="isPower">
              <th class="text-end">兵力</th>
              <th class="text-end">科技</th>
              <th class="text-end">城防</th>
              <th class="text-end">军官</th>
              <th class="text-end">阵法</th>
            </template>
          </tr>
        </thead>
        <tbody>
          <tr v-if="loading && !rows.length">
            <td :colspan="isPower ? 10 : 6" class="text-center py-4 text-muted">加载中…</td>
          </tr>
          <tr v-else-if="!rows.length">
            <td :colspan="isPower ? 10 : 6" class="text-center py-4 text-muted">暂无榜单数据，等待下一次快照</td>
          </tr>
          <tr v-for="r in rows" :key="r.playerId" :class="{ 'table-row-me': r.me }">
            <td>
              <span class="badge" :class="rankBadge(r.rank ?? 0)">{{ r.rank }}</span>
            </td>
            <td>
              {{ r.username }}
              <span v-if="r.me" class="badge text-bg-info ms-1">我</span>
            </td>
            <td>
              <span class="race-cell">
                <GameIcon v-if="r.raceId" kind="race" :id="r.raceId" :size="18" />
                <span>{{ r.raceName ?? '未选择' }}</span>
              </span>
            </td>
            <td><span class="city-count">{{ r.cityCount ?? 0 }} 座</span></td>
            <td v-if="!isPower">{{ r.rankName }}</td>
            <td class="text-end power-num">{{ num(r.power) }}</td>
            <template v-if="isPower">
              <td class="text-end">{{ num(r.army) }}</td>
              <td class="text-end">{{ num(r.tech) }}</td>
              <td class="text-end">{{ num(r.defense) }}</td>
              <td class="text-end">{{ num(r.officer) }}</td>
              <td class="text-end">{{ num(r.formation) }}</td>
            </template>
          </tr>
        </tbody>
      </table>
    </div>

    <div class="d-flex align-items-center justify-content-between board-pager">
      <span class="text-muted small">
        共 {{ data?.total ?? 0 }} 名玩家 · 第 {{ data?.page ?? 1 }}/{{ totalPages }} 页
      </span>
      <div class="btn-group btn-group-sm">
        <button class="btn btn-outline-secondary" :disabled="(data?.page ?? 1) <= 1 || loading"
                @click="go((data?.page ?? 1) - 1)">上一页</button>
        <button class="btn btn-outline-secondary" :disabled="(data?.page ?? 1) >= totalPages || loading"
                @click="go((data?.page ?? 1) + 1)">下一页</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.board { max-width: 980px; }
.me-card { background: #171c22; border-color: #2a3038; }
.me-title { color: #9aa6b2; font-size: 0.86rem; }
.me-main { color: #f0d89a; font-size: 1.02rem; }
.me-main b { font-size: 1.15rem; }
.me-sub { color: #aab8c6; font-size: 0.82rem; }
.me-rank { color: #cfe8f5; font-size: 0.86rem; }
.me-rank b { color: #6ec1ff; font-size: 1.05rem; }
.me-tip { color: #6b7684; font-size: 0.72rem; margin-top: 4px; }
.board-table { --bs-table-bg: transparent; font-size: 0.9rem; }
.board-table thead th { color: #9aa6b2; font-weight: 600; }
.table-row-me { background: rgba(110, 193, 255, 0.08); }
.race-cell { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
.city-count { color: #9fd0ea; white-space: nowrap; }
.power-num { color: #ffc107; font-weight: 600; }
.board-pager { max-width: 980px; }
</style>
