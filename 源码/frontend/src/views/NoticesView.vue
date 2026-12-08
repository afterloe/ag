<template>
  <div class="container py-3 notices-page">
    <div class="d-flex align-items-center justify-content-between mb-3 flex-wrap gap-2">
      <div>
        <h4 class="mb-1">公告</h4>
        <div class="text-secondary small">系统公告与奖励领取；奖励过期后不可领取。</div>
      </div>
      <div class="d-flex align-items-center gap-2">
        <span v-if="unread" class="badge text-bg-warning">{{ unread }} 条未读</span>
        <button class="btn btn-sm btn-outline-secondary" :disabled="loading" @click="load">刷新</button>
      </div>
    </div>

    <div v-if="error" class="alert alert-danger py-2">{{ error }}</div>
    <div v-if="notice" class="alert alert-success py-2">{{ notice }}</div>

    <div v-if="loading && !items.length" class="text-secondary py-5 text-center">加载中…</div>
    <div v-else-if="!items.length" class="empty-box text-secondary">暂无公告</div>

    <div v-else class="d-flex flex-column gap-3">
      <article v-for="item in sorted" :key="item.id" class="notice-card"
               :class="{ unread: !item.read, expired: item.expired }" @click="open(item)">
        <div class="d-flex justify-content-between align-items-start gap-2">
          <div class="min-w-0">
            <div class="d-flex align-items-center gap-2 flex-wrap">
              <h5 class="mb-0">{{ item.title }}</h5>
              <span v-if="!item.read" class="badge text-bg-danger">未读</span>
              <span v-if="item.claimed" class="badge text-bg-secondary">已领取</span>
              <span v-else-if="item.expired" class="badge text-bg-dark">已过期</span>
              <span v-else-if="item.attachments.length" class="badge text-bg-success">待领取</span>
            </div>
            <div class="text-secondary small mt-1">
              发布于 {{ fmt(item.publishAt) }} · 领取截止 {{ fmt(item.expireAt) }}
            </div>
          </div>
          <button v-if="item.attachments.length && !item.claimed" class="btn btn-sm flex-shrink-0"
                  :class="item.expired ? 'btn-outline-secondary' : 'btn-warning'"
                  :disabled="item.expired || claiming === item.id" @click.stop="claim(item)">
            {{ item.expired ? '已过期' : claiming === item.id ? '领取中…' : '领取奖励' }}
          </button>
        </div>

        <div class="notice-body mt-2">{{ item.body }}</div>

        <div v-if="item.attachments.length" class="reward-row mt-2">
          <span v-for="(a, i) in item.attachments" :key="i" class="reward-chip">
            <GameIcon :kind="a.iconKind" :id="a.iconId" :size="18" />
            <span>{{ a.name }} × {{ formatAmount(a.count) }}</span>
          </span>
        </div>
      </article>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import GameIcon from '@/components/GameIcon.vue'
import { announcementApi, type AnnouncementItem } from '@/api/game'

const items = ref<AnnouncementItem[]>([])
const unread = ref(0)
const loading = ref(false)
const claiming = ref(0)
const error = ref('')
const notice = ref('')
let timer: number | undefined

const sorted = computed(() => [...items.value].sort((a, b) => Number(a.read) - Number(b.read) || b.publishAt - a.publishAt))

function fmt(ts: number) {
  if (!ts) return '—'
  const d = new Date(ts)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

function formatAmount(n: number) {
  return n >= 100000000 ? `${(n / 100000000).toFixed(2)} 亿` : n.toLocaleString('zh-CN')
}

async function load() {
  loading.value = true
  error.value = ''
  try {
    const data = await announcementApi.list()
    items.value = data.items
    unread.value = data.unread
    window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: data.unread } }))
  } catch (e: any) {
    error.value = e?.message ?? '公告加载失败'
  } finally {
    loading.value = false
  }
}

async function open(item: AnnouncementItem) {
  if (item.read) return
  try {
    await announcementApi.read(item.id)
    item.read = true
    unread.value = Math.max(0, unread.value - 1)
    window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: unread.value } }))
  } catch (e: any) {
    error.value = e?.message ?? '标记已读失败'
  }
}

async function claim(item: AnnouncementItem) {
  if (item.claimed || item.expired || claiming.value) return
  claiming.value = item.id
  error.value = ''
  notice.value = ''
  try {
    const wasUnread = !item.read
    const result = await announcementApi.claim(item.id)
    item.claimed = true
    item.claimable = false
    item.read = true
    if (wasUnread) {
      unread.value = Math.max(0, unread.value - 1)
      window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: unread.value } }))
    }
    const names = result.rewards.map((r) => `${r.name} × ${formatAmount(r.count)}`).join('、')
    notice.value = `领取成功：${names}。资源已进入当前主城。`
  } catch (e: any) {
    error.value = e?.message ?? '领取失败'
  } finally {
    claiming.value = 0
  }
}

onMounted(() => {
  void load()
  timer = window.setInterval(load, 60000)
})
onUnmounted(() => { if (timer) window.clearInterval(timer) })
</script>

<style scoped>
.notices-page { max-width: 980px; }
.notice-card {
  background: #1b222b;
  border: 1px solid #2a3440;
  border-radius: 10px;
  padding: 14px 16px;
  cursor: pointer;
  transition: border-color .15s, background .15s;
}
.notice-card:hover { border-color: #3d4b5c; }
.notice-card.unread { border-left: 3px solid #f0b429; background: #1e2630; }
.notice-card.expired { opacity: .78; }
.notice-body { white-space: pre-line; line-height: 1.7; color: #cdd8e4; }
.notice-card h5 { font-size: 1.02rem; }
.min-w-0 { min-width: 0; }
.reward-row { display: flex; flex-wrap: wrap; gap: 8px; }
.reward-chip {
  display: inline-flex; align-items: center; gap: 6px;
  background: #121820; border: 1px solid #2d3a48; border-radius: 999px;
  padding: 3px 10px; color: #e6edf5; font-size: .85rem;
}
.empty-box { text-align: center; padding: 64px 0; border: 1px dashed #2a3440; border-radius: 10px; }
</style>
