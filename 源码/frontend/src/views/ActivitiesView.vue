<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import {
  signInApi, phantomApi, productionApi, officerApi, formationApi, announcementApi, raceApi,
  type SignInStatus, type SignInReward, type PhantomStatus, type PhantomConfig,
  type PhantomRankPage, type OfficerInfo, type FormationInfo,
  type AnnouncementItem, type RaceInfo
} from '@/api/game'
import { useCityStore } from '@/stores/city'
import GameIcon from '@/components/GameIcon.vue'

const cityStore = useCityStore()
// 活动中心：活动以条目形式罗列，点击展开详情，其余条目自动收起（单开互斥）。
const openActivity = ref<string | null>(null)

function toggle(id: string) {
  openActivity.value = openActivity.value === id ? null : id
}

// ---- 每日签到 ----
const status = ref<SignInStatus | null>(null)
const loading = ref(true)
const busy = ref(false)
const error = ref('')
const message = ref('')
const result = ref<SignInReward[]>([])
const previousClaimed = ref<Set<number>>(new Set())

const progress = computed(() => {
  const s = status.value
  if (!s || !s.cycleDaysMax) return 0
  return Math.min(100, Math.round(s.cycleDays / s.cycleDaysMax * 100))
})

const newMilestones = computed(() =>
  status.value?.milestones
    .filter(m => m.claimed && !previousClaimed.value.has(m.day))
    .map(m => m.day) ?? [])

async function load() {
  loading.value = true
  error.value = ''
  try {
    const data = await signInApi.status()
    status.value = data
    if (!result.value.length) {
      previousClaimed.value = new Set(data.milestones.filter(m => m.claimed).map(m => m.day))
    }
  } catch (e: any) {
    error.value = e?.message ?? '签到状态加载失败'
  } finally {
    loading.value = false
  }
}

async function sign() {
  if (busy.value || status.value?.signedToday) return
  busy.value = true
  error.value = ''
  message.value = ''
  try {
    previousClaimed.value = new Set(status.value?.milestones.filter(m => m.claimed).map(m => m.day) ?? [])
    const data = await signInApi.sign()
    status.value = data
    result.value = data.rewards ?? []
    message.value = `签到成功 · 累计 ${data.totalDays} 天 · 本轮第 ${data.cycleDays} 天`
  } catch (e: any) {
    error.value = e?.message ?? '签到失败'
    await load()
  } finally {
    busy.value = false
  }
}

function milestoneState(m: { day: number; claimed: boolean; unlocked: boolean }) {
  if (m.claimed) return { cls: 'done', text: '已领取' }
  if (m.unlocked) return { cls: 'ready', text: '待领取' }
  return { cls: 'locked', text: `还差 ${m.day - (status.value?.cycleDays ?? 0)} 天` }
}

// ---- 公告（已并入活动中心：同页展示与领奖） ----
const notices = ref<AnnouncementItem[]>([])
const noticeUnread = ref(0)
const noticeLoading = ref(false)
const noticeClaiming = ref(0)
const noticeError = ref('')
const noticeMessage = ref('')

const sortedNotices = computed(() =>
  [...notices.value].sort((a, b) => Number(a.read) - Number(b.read) || b.publishAt - a.publishAt))

function fmtTime(ts: number) {
  if (!ts) return '—'
  const d = new Date(ts)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

function formatAmount(n: number) {
  return n >= 100000000 ? `${(n / 100000000).toFixed(2)} 亿` : n.toLocaleString('zh-CN')
}

async function loadNotices() {
  noticeLoading.value = true
  noticeError.value = ''
  try {
    const data = await announcementApi.list()
    notices.value = data.items
    noticeUnread.value = data.unread
    window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: data.unread } }))
  } catch (e: any) {
    noticeError.value = e?.message ?? '公告加载失败'
  } finally {
    noticeLoading.value = false
  }
}

async function openNotice(item: AnnouncementItem) {
  if (item.read) return
  try {
    await announcementApi.read(item.id)
    item.read = true
    noticeUnread.value = Math.max(0, noticeUnread.value - 1)
    window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: noticeUnread.value } }))
  } catch (e: any) {
    noticeError.value = e?.message ?? '标记已读失败'
  }
}

async function claimNotice(item: AnnouncementItem) {
  if (item.claimed || item.expired || noticeClaiming.value) return
  noticeClaiming.value = item.id
  noticeError.value = ''
  noticeMessage.value = ''
  try {
    const wasUnread = !item.read
    const result = await announcementApi.claim(item.id)
    item.claimed = true
    item.claimable = false
    item.read = true
    if (wasUnread) {
      noticeUnread.value = Math.max(0, noticeUnread.value - 1)
      window.dispatchEvent(new CustomEvent('ag:announcements-changed', { detail: { unread: noticeUnread.value } }))
    }
    const names = result.rewards.map((r) => `${r.name} × ${formatAmount(r.count)}`).join('、')
    noticeMessage.value = `领取成功：${names}。资源已进入当前主城。`
  } catch (e: any) {
    noticeError.value = e?.message ?? '领取失败'
  } finally {
    noticeClaiming.value = 0
  }
}

// ---- 域外黑洞 ----
const phantomStatus = ref<PhantomStatus | null>(null)
const phantomCfg = ref<PhantomConfig | null>(null)
const phantomMsg = ref('')
const phantomErr = ref('')

const phantomOpen = ref(false)
const phantomConfirmOpen = ref(false)
const phantomConfirmWarnings = ref<string[]>([])
const phantomBusy = ref(false)
const phantomCityId = ref<number | null>(null)
const phantomUnits = ref<Record<number, number>>({})
const phantomOfficerId = ref<number | null>(null)
const phantomFormationId = ref<number | null>(null)
const phantomStock = ref<{ type: number; name: string; count: number }[]>([])
const phantomUnitCap = ref(0)
const phantomHqLevel = ref(0)
const phantomOfficers = ref<OfficerInfo[]>([])
const phantomFormations = ref<FormationInfo[]>([])

const phantomRank = ref<PhantomRankPage | null>(null)
const phantomRankDay = ref<'today' | 'yesterday'>('today')
const phantomRankBusy = ref(false)
let rankTimer: number | undefined
let noticeTimer: number | undefined

const phantomTotalSelected = computed(() =>
  Object.values(phantomUnits.value).reduce((s, n) => s + (Number(n) || 0), 0))
const phantomLimbTotal = computed(() =>
  Math.max(1, Math.floor(phantomTotalSelected.value * (phantomCfg.value?.limbRatioPercent ?? 60) / 100)))
const phantomStockTotal = computed(() =>
  phantomStock.value.reduce((s, x) => s + (Number(x.count) || 0), 0))

// 今日幻影种族：用于规则说明与出击推荐
const races = ref<RaceInfo[]>([])
const todayRace = computed(() => races.value.find(r => r.key === phantomStatus.value?.raceKey) ?? null)
const phantomCounterRace = computed(() => {
  const id = phantomStatus.value?.raceId ?? 0
  return races.value.find(r => r.counters === id) ?? null
})

async function loadPhantom() {
  try {
    const [st, cfg, race] = await Promise.all([phantomApi.status(), phantomApi.config(), raceApi.view()])
    phantomStatus.value = st
    phantomCfg.value = cfg
    races.value = race.races ?? []
  } catch (e: any) {
    phantomErr.value = e?.message ?? '活动状态加载失败'
  }
}

async function openPhantom() {
  phantomOpen.value = true
  phantomConfirmOpen.value = false
  phantomConfirmWarnings.value = []
  phantomMsg.value = ''
  phantomErr.value = ''
  phantomUnits.value = {}
  phantomOfficerId.value = null
  phantomFormationId.value = null
  phantomUnitCap.value = 0
  phantomHqLevel.value = 0
  const cityId = cityStore.currentCityId
  phantomCityId.value = cityId ?? null
  if (!cityId) { phantomErr.value = '请先在顶栏选择当前城市'; return }
  try {
    const [prod, staff, formation] = await Promise.all([
      productionApi.view(cityId),
      officerApi.staff(cityId),
      formationApi.view()
    ])
    const nameOf = (id: number) => prod.troops.find(t => t.id === id)?.name ?? `兵种${id}`
    phantomUnitCap.value = prod.unitCap ?? 0
    phantomHqLevel.value = prod.hqLevel ?? 0
    phantomStock.value = (prod.units ?? [])
      .filter(u => u.unitcount > 0)
      .map(u => ({ type: u.unittype, name: nameOf(u.unittype), count: u.unitcount }))
    phantomOfficers.value = (staff.officers ?? []).filter(o => !o.mayor && !o.busy)
    phantomFormations.value = (formation.learned ?? []).filter(f => f.learned)
  } catch (e: any) {
    phantomErr.value = e?.message ?? '出征面板加载失败'
  }
}

const phantomFormation = computed(() =>
  phantomFormations.value.find(f => f.id === phantomFormationId.value) ?? null)
const phantomOverCap = computed(() =>
  phantomUnitCap.value > 0 && phantomTotalSelected.value > phantomUnitCap.value)

function fillMax(type: number) {
  const s = phantomStock.value.find(x => x.type === type)
  if (s) phantomUnits.value = { ...phantomUnits.value, [type]: s.count }
}

function requestPhantom() {
  if (phantomBusy.value) return
  const cityId = phantomCityId.value
  if (!cityId) { phantomErr.value = '请先选择城市'; return }
  if (phantomTotalSelected.value <= 0) { phantomErr.value = '请至少选择 1 个兵'; return }
  if (phantomOverCap.value) { phantomErr.value = `超过单支出兵上限 ${phantomUnitCap.value.toLocaleString()}`; return }
  const warnings: string[] = []
  if (phantomTotalSelected.value < phantomStockTotal.value) {
    warnings.push(`本次只派出 ${phantomTotalSelected.value.toLocaleString()} / 城内可用 ${phantomStockTotal.value.toLocaleString()}，未派完全部部队`)
  }
  if (phantomUnitCap.value > 0 && phantomTotalSelected.value < phantomUnitCap.value) {
    warnings.push(`出征兵力 ${phantomTotalSelected.value.toLocaleString()} 低于单支上限 ${phantomUnitCap.value.toLocaleString()}`)
  }
  if (!phantomOfficerId.value) warnings.push('未选择带队军官，本次不享受军官属性与技能加成')
  if (!phantomFormationId.value) warnings.push('未选择阵法，按普通阵出征，不享受阵法加成与克制')
  phantomConfirmWarnings.value = warnings
  if (!warnings.length) { void doStartPhantom(); return }
  phantomConfirmOpen.value = true
}

async function doStartPhantom() {
  if (phantomBusy.value) return
  const cityId = phantomCityId.value
  if (!cityId) { phantomErr.value = '请先选择城市'; return }
  if (phantomTotalSelected.value <= 0) { phantomErr.value = '请至少选择 1 个兵'; return }
  if (phantomOverCap.value) { phantomErr.value = `超过单支出兵上限 ${phantomUnitCap.value.toLocaleString()}`; return }
  phantomConfirmOpen.value = false
  phantomBusy.value = true
  phantomErr.value = ''
  phantomMsg.value = ''
  try {
    const units: Record<string, number> = {}
    for (const [k, v] of Object.entries(phantomUnits.value)) {
      if (Number(v) > 0) units[k] = Number(v)
    }
    const r = await phantomApi.start({
      cityId, units,
      officerId: phantomOfficerId.value,
      formationId: phantomFormationId.value
    })
    phantomOpen.value = false
    phantomMsg.value = `已出征：${r.totalUnits} 兵，${r.marchSec} 秒后开战（今日第 ${r.seq} 次）。战报中心可实时观战与指挥。`
    await Promise.all([loadPhantom(), cityStore.refresh()])
  } catch (e: any) {
    phantomErr.value = e?.message ?? '出征失败'
  } finally {
    phantomBusy.value = false
  }
}

async function loadPhantomRank() {
  if (phantomRankBusy.value) return
  phantomRankBusy.value = true
  try {
    const day = phantomRankDay.value === 'today'
      ? (phantomStatus.value?.gameDay ?? '')
      : (() => {
          const d = new Date(); d.setDate(d.getDate() - 1)
          return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        })()
    phantomRank.value = await phantomApi.rank(day)
  } catch (e: any) {
    phantomErr.value = e?.message ?? '榜单加载失败'
  } finally {
    phantomRankBusy.value = false
  }
}

function switchPhantomRank(day: 'today' | 'yesterday') {
  phantomRankDay.value = day
  void loadPhantomRank()
}

// 活动条目：后续新活动往这里追加即可，详情面板在模板里按 id 渲染
const ACTIVITIES = computed(() => [
  {
    id: 'signin',
    name: '每日签到',
    icon: 8,
    brief: status.value
      ? `本轮 ${status.value.cycleDays}/${status.value.cycleDaysMax} 天 · ${status.value.signedToday ? '今日已签到' : '今日未签到'}`
      : '累计签到领奖励，28 天一轮'
  },
  {
    id: 'phantom',
    name: '域外黑洞',
    icon: 10,
    brief: phantomStatus.value
      ? `今日剩余 ${phantomStatus.value.remaining}/${phantomStatus.value.dailyAttempts} 座城可出征 · 积分 ${phantomStatus.value.liveAttacks} · 伤害 ${phantomStatus.value.liveDamage.toLocaleString()}`
      : '出征域外幻影，打身体刷积分，每座城市每日 1 次'
  },
  {
    id: 'notice',
    name: '系统公告',
    icon: 2,
    brief: noticeUnread.value > 0
      ? `${noticeUnread.value} 条未读 · 共 ${notices.value.length} 条（奖励可直接领取）`
      : `共 ${notices.value.length} 条公告 · 全部已读`
  }
])

function onToggle(id: string) {
  toggle(id)
  if (id === 'notice' && openActivity.value === 'notice') void loadNotices()
  if (id === 'phantom' && openActivity.value === 'phantom') {
    void loadPhantom()
    void loadPhantomRank()
  }
}

onMounted(() => {
  void load()
  void loadPhantom()
  void loadNotices()
  // 今日榜实时：页面停留时每 30 秒刷新；昨日榜由服务端固定数据，不轮询。
  rankTimer = window.setInterval(() => {
    if (phantomRankDay.value === 'today') void loadPhantomRank()
  }, 30_000)
  noticeTimer = window.setInterval(() => void loadNotices(), 60_000)
})

onUnmounted(() => {
  if (rankTimer) window.clearInterval(rankTimer)
  if (noticeTimer) window.clearInterval(noticeTimer)
})
</script>

<template>
  <div class="page-hero">
    <div class="page-hero-icon"><GameIcon kind="nav" :id="10" :size="26" /></div>
    <div>
      <h1 class="page-title">活动与公告</h1>
      <div class="page-sub">签到、活动、系统公告统一在此；点击条目展开详情（单开互斥），公告奖励可直接领取。</div>
    </div>
  </div>

  <div class="activity-list">
    <div v-for="act in ACTIVITIES" :key="act.id" class="activity-item" :class="{ open: openActivity === act.id }">
      <button class="activity-head" @click="onToggle(act.id)">
        <span class="activity-ico"><GameIcon kind="items" :id="act.icon" :size="30" /></span>
        <span class="activity-title">
          <b>{{ act.name }}</b>
          <span class="activity-brief">{{ act.brief }}</span>
        </span>
        <span class="activity-arrow">{{ openActivity === act.id ? '▾' : '▸' }}</span>
      </button>

      <!-- 每日签到详情 -->
      <div v-if="act.id === 'signin' && openActivity === 'signin'" class="activity-body">
        <div v-if="error" class="alert alert-danger py-2 small">{{ error }}</div>

        <div v-if="loading" class="p-4 text-center text-muted">加载中…</div>

        <template v-else-if="status">
          <div class="card mb-3">
            <div class="card-body signin-hero">
              <div class="signin-count">
                <div class="signin-kicker">本轮已签到</div>
                <div class="signin-big">{{ status.cycleDays }}<span> / {{ status.cycleDaysMax }}</span></div>
                <div class="signin-sub">第 {{ status.cycle }} 轮 · 累计 {{ status.totalDays }} 天</div>
              </div>
              <div class="signin-progress-wrap">
                <div class="signin-progress-label">距下一轮还差 {{ Math.max(0, status.cycleDaysMax - status.cycleDays) }} 天</div>
                <div class="signin-progress"><div class="signin-progress-bar" :style="{ width: progress + '%' }"></div></div>
                <div class="signin-today">今日 {{ status.today }} · {{ status.signedToday ? '已签到' : '尚未签到' }}</div>
              </div>
              <button class="btn signin-btn" :class="status.signedToday ? 'btn-outline-secondary' : 'btn-primary'"
                      :disabled="busy || status.signedToday" @click="sign">
                {{ busy ? '签到中…' : (status.signedToday ? '今日已签到' : '立即签到') }}
              </button>
            </div>
          </div>

          <div v-if="message" class="alert alert-success py-2 small">
            {{ message }}
            <span v-if="newMilestones.length" class="ms-1">· 新解锁里程碑：累计 {{ newMilestones.join('、') }} 天</span>
          </div>

          <div v-if="result.length" class="card mb-3">
            <div class="card-header py-2">本次获得</div>
            <div class="card-body">
              <div class="reward-grid">
                <div v-for="(r, i) in result" :key="i" class="reward-cell" :title="r.label">
                  <GameIcon v-if="r.itemType > 0" kind="items" :id="r.itemType" :size="42" />
                  <div class="reward-name">{{ r.name }}</div>
                  <div class="reward-count">×{{ r.count }}</div>
                </div>
              </div>
            </div>
          </div>

          <div class="card mb-3">
            <div class="card-header py-2">签到奖励</div>
            <div class="card-body">
              <div class="rule-line"><span class="rule-day">每日</span>
                <span v-for="(r, i) in status.daily" :key="i" class="rule-reward">{{ r.label }}</span>
              </div>
              <div class="milestone-grid">
                <div v-for="m in status.milestones" :key="m.day" class="milestone" :class="milestoneState(m).cls">
                  <div class="milestone-head">
                    <b>累计 {{ m.day }} 天</b>
                    <span class="milestone-state">{{ milestoneState(m).text }}</span>
                  </div>
                  <div v-for="(r, i) in m.rewards" :key="i" class="milestone-reward">
                    <GameIcon v-if="r.itemType > 0" kind="items" :id="r.itemType" :size="20" />
                    <span>{{ r.label }}</span>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <div class="card">
            <div class="card-header py-2">注册礼包 · 一次性</div>
            <div class="card-body">
              <div class="reward-grid">
                <div v-for="(r, i) in status.registration" :key="i" class="reward-cell rule-cell" :title="r.label">
                  <GameIcon v-if="r.itemType > 0" kind="items" :id="r.itemType" :size="42" />
                  <div class="reward-name">{{ r.label }}</div>
                </div>
              </div>
              <div class="small text-muted mt-2">注册时已自动发放；军官道具 ×5 为 7 种军官道具等概率随机，加速券“全套”为 6 种各 1 张。</div>
            </div>
          </div>
        </template>
      </div>

      <!-- 域外黑洞详情 -->
      <div v-if="act.id === 'phantom' && openActivity === 'phantom'" class="activity-body">
        <div v-if="phantomErr" class="alert alert-danger py-2 small">{{ phantomErr }}</div>
        <div v-if="phantomMsg" class="alert alert-success py-2 small">{{ phantomMsg }}</div>

        <div v-if="phantomStatus" class="card mb-3">
          <div class="card-body phantom-hero">
            <div class="phantom-count">
              <div class="signin-kicker">今日可出征城市</div>
              <div class="signin-big">{{ phantomStatus.remaining }}<span> / {{ phantomStatus.dailyAttempts }} 座</span></div>
              <div class="signin-sub">游戏日 {{ phantomStatus.gameDay }} · {{ phantomStatus.resetHour }}:00 重置（每座城市每日 1 次）</div>
              <div class="signin-sub">今日幻影种族：<b>{{ phantomStatus.raceName }}</b></div>
            </div>
            <div class="phantom-score">
              <div class="signin-kicker">今日积分 / 伤害</div>
              <div class="phantom-score-num">{{ phantomStatus.liveAttacks }} <span>分</span></div>
              <div class="signin-sub">伤害 {{ phantomStatus.liveDamage.toLocaleString() }}
                <template v-if="phantomStatus.rank"> · 昨日名次 {{ phantomStatus.rank }}</template>
              </div>
            </div>
            <button class="btn btn-primary" :disabled="phantomStatus.remaining <= 0" @click="openPhantom">
              {{ phantomStatus.remaining > 0 ? '出征域外' : '所有城市今日已出征' }}
            </button>
          </div>
        </div>

        <div class="card mb-3">
          <div class="card-header py-2">活动规则</div>
          <div class="card-body small">
            <div class="rule-item">· 每座城市每天 1 次（城市越多可出征次数越多），出征固定 {{ phantomCfg?.marchSec ?? 30 }} 秒后开战，免石油。</div>
            <div class="rule-item" v-if="todayRace">
              · <b>今日幻影种族：{{ todayRace.name }}</b>（{{ todayRace.branchName }} · {{ todayRace.desc }}）——
              幻影守军按该族显形；{{ phantomCounterRace?.name ?? '—' }} 克 {{ todayRace.name }}，该族进攻时最终伤害 +8%。
            </div>
            <div class="rule-item" v-else>· 幻影种族按游戏日轮换，每天 {{ phantomStatus?.resetHour ?? 10 }}:00 更新。</div>
            <div class="rule-item">· 防守方「域外幻影」= 无限血 0 护甲的躯体 + 4 支四肢（幻影左臂/右臂/左腿/右腿）；四肢兵力为出征总兵力的 {{ phantomCfg?.limbRatioPercent ?? 60 }}%，四肢属性 = 你出战兵种（去重）的平均值。</div>
            <div class="rule-item">· 先打四肢，四肢清空后才能打身体；只有身体受到真实伤害才计 1 分（伤害按实际数值累加）。</div>
            <div class="rule-item">· 30 回合内不被消灭即成功，否则失败；<b class="text-success">零战损，去多少兵回多少兵</b>。</div>
            <div class="rule-item">· 四肢全灭满 {{ phantomCfg?.reviveAfterRounds ?? 3 }} 回合后，每回合有概率重塑一支肢体，未触发则下回合概率提升；重塑回合必定触发一次军官技能。</div>
            <div class="rule-item">· 第 {{ phantomCfg?.reflectStartRound ?? 20 }} 回合起，幻影躯体受击有 {{ phantomCfg?.reflectChancePercent ?? 30 }}% 概率反震：反弹 {{ phantomCfg?.reflectRatioPercent ?? 30 }}% 伤害给随机进攻方（不暴击，可被阵法闪避）。</div>
            <div class="rule-item">· 返程 {{ Math.round((phantomCfg?.returnMinSec ?? 600) / 60) }}~{{ Math.round((phantomCfg?.returnMaxSec ?? 1800) / 60) }} 分钟随机，期间部队不在城内（城防真空）。</div>
            <div class="rule-item">· 每天 10:00 结算昨日榜单并按名次发奖；观战与指挥在战报中心进行。</div>
          </div>
        </div>

        <div class="card mb-3">
          <div class="card-header py-2">推荐打法</div>
          <div class="card-body small">
            <div class="rule-item">· <b>兵力</b>：把单支上限尽量拉满——积分只按“对躯体累计伤害”计算，兵越多、每回合输出越高，分数越高。</div>
            <div class="rule-item">· <b>兵种</b>：优先高攻单位（轰炸机、空天机甲、突击炮、重型陆基导弹、无人机）；四肢护甲取你出战兵种的平均值，混入高甲低攻兵种（主战坦克等）会把四肢喂硬，反而拖慢破肢。</div>
            <div class="rule-item">· <b>军官</b>：带军事型军官（攻击/暴击），重塑肢体的回合必定触发一次军官技能，等于白赚一轮输出。</div>
            <div class="rule-item">· <b>阵法</b>：带你主力兵种对应的阵法，大克/小克加成在幻影战照常生效；不确定时选攻击向阵法。</div>
            <div class="rule-item" v-if="todayRace && phantomCounterRace">
              · <b>种族</b>：今日幻影是 {{ todayRace.name }}，{{ phantomCounterRace.name }} 克制它——若你是「{{ phantomCounterRace.name }}」，全队最终伤害 +8%，同等兵力更容易打出高分。
            </div>
            <div class="rule-item">· <b>时机</b>：返程 {{ Math.round((phantomCfg?.returnMinSec ?? 600) / 60) }}~{{ Math.round((phantomCfg?.returnMaxSec ?? 1800) / 60) }} 分钟部队不在城内，城防真空，别在可能被偷袭时出征。</div>
          </div>
        </div>

        <div class="card">
          <div class="card-header py-2 d-flex align-items-center">
            <span>积分榜</span>
            <div class="ms-auto d-flex gap-1">
              <button class="btn btn-sm" :class="phantomRankDay === 'yesterday' ? 'btn-primary' : 'btn-outline-secondary'"
                      @click="switchPhantomRank('yesterday')">昨日</button>
              <button class="btn btn-sm" :class="phantomRankDay === 'today' ? 'btn-primary' : 'btn-outline-secondary'"
                      @click="switchPhantomRank('today')">今日</button>
            </div>
          </div>
          <div class="card-body">
            <div v-if="phantomRankBusy" class="text-muted small">榜单加载中…</div>
            <template v-else-if="phantomRank">
              <div class="small text-muted mb-2">
                {{ phantomRank.gameDay }} · 共 {{ phantomRank.total }} 人上榜
                <template v-if="phantomRank.me"> · 我的名次 <b class="text-warning">第 {{ phantomRank.me.rank }} 名</b>
                  （{{ phantomRank.me.attacks }} 分 / {{ phantomRank.me.damage.toLocaleString() }} 伤害）</template>
              </div>
              <div v-if="!phantomRank.list.length" class="text-muted small">
                该日暂无上榜记录（今日榜在 {{ phantomStatus?.resetHour ?? 10 }}:00 结算后生成）。
              </div>
              <div v-else class="rank-table">
                <div class="rank-row rank-head">
                  <span>名次</span><span>玩家</span><span>积分</span><span>伤害</span><span>次数</span>
                </div>
                <div v-for="r in phantomRank.list" :key="r.playerId" class="rank-row"
                     :class="{ me: r.me }">
                  <span class="rank-no" :class="'top' + Math.min(3, r.rank)">{{ r.rank }}</span>
                  <span class="rank-name">{{ r.username }}</span>
                  <span class="rank-score">{{ r.attacks }}</span>
                  <span class="rank-dmg">{{ r.damage.toLocaleString() }}</span>
                  <span class="rank-battles">{{ r.battles }}</span>
                </div>
              </div>
            </template>
          </div>
        </div>
      </div>

      <!-- 系统公告详情（与活动合并展示、同页领奖） -->
      <div v-if="act.id === 'notice' && openActivity === 'notice'" class="activity-body">
        <div v-if="noticeError" class="alert alert-danger py-2 small">{{ noticeError }}</div>
        <div v-if="noticeMessage" class="alert alert-success py-2 small">{{ noticeMessage }}</div>
        <div class="d-flex align-items-center gap-2 mb-2">
          <span class="text-muted small">共 {{ notices.length }} 条 · 未读 {{ noticeUnread }} 条</span>
          <button class="btn btn-sm btn-outline-secondary ms-auto" :disabled="noticeLoading" @click="loadNotices">刷新</button>
        </div>

        <div v-if="noticeLoading && !notices.length" class="text-muted small py-3 text-center">加载中…</div>
        <div v-else-if="!notices.length" class="text-muted small py-3 text-center">暂无公告</div>
        <div v-else class="d-flex flex-column gap-2">
          <article v-for="item in sortedNotices" :key="item.id" class="notice-card"
                   :class="{ unread: !item.read, expired: item.expired }" @click="openNotice(item)">
            <div class="d-flex justify-content-between align-items-start gap-2">
              <div class="min-w-0">
                <div class="d-flex align-items-center gap-2 flex-wrap">
                  <h6 class="mb-0">{{ item.title }}</h6>
                  <span v-if="!item.read" class="badge text-bg-danger">未读</span>
                  <span v-if="item.claimed" class="badge text-bg-secondary">已领取</span>
                  <span v-else-if="item.expired" class="badge text-bg-dark">已过期</span>
                  <span v-else-if="item.attachments.length" class="badge text-bg-success">待领取</span>
                </div>
                <div class="text-secondary small mt-1">
                  发布于 {{ fmtTime(item.publishAt) }} · 领取截止 {{ fmtTime(item.expireAt) }}
                </div>
              </div>
              <button v-if="item.attachments.length && !item.claimed" class="btn btn-sm flex-shrink-0"
                      :class="item.expired ? 'btn-outline-secondary' : 'btn-warning'"
                      :disabled="item.expired || noticeClaiming === item.id" @click.stop="claimNotice(item)">
                {{ item.expired ? '已过期' : noticeClaiming === item.id ? '领取中…' : '领取奖励' }}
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
    </div>

    <div class="text-muted small activity-tip">更多活动筹备中，敬请期待。</div>
  </div>

  <!-- 域外黑洞出征弹窗 -->
  <div v-if="phantomOpen" class="overlay phatom-overlay" @click.self="phantomOpen = false">
    <div class="dialog phantom-dialog">
      <div class="d-flex align-items-center mb-2">
        <strong>出征 · 域外黑洞</strong>
        <button class="btn-close ms-auto" @click="phantomOpen = false"></button>
      </div>
      <div v-if="phantomErr" class="alert alert-danger py-1 small">{{ phantomErr }}</div>

      <div class="phantom-field">
        <div class="phantom-label">选择部队（城内可用）</div>
        <div v-if="!phantomStock.length" class="text-muted small">当前城市没有可出征的部队</div>
        <div v-else class="phantom-troops">
          <div v-for="s in phantomStock" :key="s.type" class="phantom-troop">
            <GameIcon kind="troops" :id="s.type" :size="26" />
            <div class="phantom-troop-name">{{ s.name }}</div>
            <input class="form-control form-control-sm phantom-input" type="number" min="0" :max="s.count"
                   v-model.number="phantomUnits[s.type]" placeholder="0" />
            <button class="btn btn-sm btn-outline-secondary" @click="fillMax(s.type)">全部</button>
            <span class="phantom-stock">/ {{ s.count }}</span>
          </div>
        </div>
      </div>

      <div class="phantom-row">
        <div class="phantom-field flex-fill">
          <div class="phantom-label">带队军官（可选）</div>
          <select v-model="phantomOfficerId" class="form-select form-select-sm">
            <option :value="null">不带队</option>
            <option v-for="o in phantomOfficers" :key="o.id" :value="o.id">
              {{ o.nickname || o.name }}（Lv{{ o.level }} {{ o.typeName }}）
            </option>
          </select>
        </div>
        <div class="phantom-field flex-fill">
          <div class="phantom-label">阵法（可选）</div>
          <select v-model="phantomFormationId" class="form-select form-select-sm">
            <option :value="null">普通阵</option>
            <option v-for="f in phantomFormations" :key="f.id" :value="f.id">
              {{ f.name }}（Lv{{ f.level }}）
            </option>
          </select>
          <div v-if="phantomFormation" class="formation-preview">
            <div><b>{{ phantomFormation.name }} Lv{{ phantomFormation.level }}</b> · {{ phantomFormation.effect }}</div>
            <div v-if="phantomFormation.nextEffect" class="formation-next">下一级：{{ phantomFormation.nextEffect }}</div>
            <div class="formation-counter">
              大克：{{ phantomFormation.bigNames.join('、') || '无' }}
              · 小克：{{ phantomFormation.smallNames.join('、') || '无' }}
            </div>
          </div>
          <div v-else class="formation-preview muted">普通阵：无额外阵法加成</div>
        </div>
      </div>

      <div class="phantom-summary">
        出征兵力 <b>{{ phantomTotalSelected.toLocaleString() }}</b>
        <template v-if="phantomUnitCap > 0"> / 单支上限 <b>{{ phantomUnitCap.toLocaleString() }}</b>（指挥部 Lv{{ phantomHqLevel }}）</template>
        · 幻影四肢约 <b>{{ phantomLimbTotal.toLocaleString() }}</b>
        · 返程 {{ Math.round((phantomCfg?.returnMinSec ?? 600) / 60) }}~{{ Math.round((phantomCfg?.returnMaxSec ?? 1800) / 60) }} 分钟
      </div>
      <div v-if="phantomOverCap" class="alert alert-warning py-1 small">
        已超过单支出兵上限 {{ phantomUnitCap.toLocaleString() }}，请减少兵力后再出征。
      </div>

      <div class="d-flex justify-content-end gap-2 mt-2">
        <button class="btn btn-sm btn-outline-secondary" @click="phantomOpen = false">取消</button>
        <button class="btn btn-sm btn-primary" :disabled="phantomBusy || phantomTotalSelected <= 0 || phantomOverCap" @click="requestPhantom">
          {{ phantomBusy ? '出征中…' : '确认出征' }}
        </button>
      </div>
    </div>
  </div>

  <!-- 出征前二次确认 -->
  <div v-if="phantomConfirmOpen" class="overlay phatom-overlay" @click.self="phantomConfirmOpen = false">
    <div class="dialog phantom-confirm-dialog">
      <div class="d-flex align-items-center mb-2">
        <strong>确认出征 · 域外黑洞</strong>
        <button class="btn-close ms-auto" @click="phantomConfirmOpen = false"></button>
      </div>
      <div class="alert alert-warning py-2 small mb-2">
        当前编队还有未完善项，确认后会立即出征：
      </div>
      <ul class="phantom-confirm-list">
        <li v-for="(w, i) in phantomConfirmWarnings" :key="i">{{ w }}</li>
      </ul>
      <div class="phantom-summary mb-2">
        出征兵力 <b>{{ phantomTotalSelected.toLocaleString() }}</b>
        · {{ phantomOfficerId ? '已带军官' : '无军官' }}
        · {{ phantomFormationId ? '已配阵法' : '普通阵' }}
      </div>
      <div class="d-flex justify-content-end gap-2">
        <button class="btn btn-sm btn-outline-secondary" @click="phantomConfirmOpen = false">返回调整</button>
        <button class="btn btn-sm btn-danger" :disabled="phantomBusy" @click="doStartPhantom">
          {{ phantomBusy ? '出征中…' : '仍然出征' }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.activity-list { display: flex; flex-direction: column; gap: 9px; }
.activity-item {
  border: 1px solid #2a3038;
  border-radius: 10px;
  background: #151c24;
  overflow: hidden;
}
.activity-item.open { border-color: #3f5b74; }
.activity-head {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 10px 13px;
  border: none;
  background: linear-gradient(90deg, #18212b 0%, #141b23 100%);
  color: #dbe8f5;
  text-align: left;
}
.activity-item.open .activity-head { background: linear-gradient(90deg, #1c2937 0%, #141b23 100%); }
.activity-head:hover { background: #1e2a36; }
.activity-ico {
  width: 42px;
  height: 42px;
  flex: none;
  display: grid;
  place-items: center;
  border: 1px solid #34414e;
  border-radius: 9px;
  background: #0d1319;
}
.activity-title { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.activity-title b { font-size: .94rem; color: #f0d89a; }
.activity-brief { font-size: .74rem; color: #98a9ba; }
.activity-arrow { margin-left: auto; color: #7fa6b8; font-size: .9rem; flex: none; }
.activity-body { padding: 12px 13px; border-top: 1px solid #243040; }
.activity-tip { text-align: center; padding: 4px 0 8px; }
.notice-card {
  background: #171f28;
  border: 1px solid #2a3440;
  border-radius: 9px;
  padding: 11px 13px;
  cursor: pointer;
  transition: border-color .15s, background .15s;
}
.notice-card:hover { border-color: #3d4b5c; }
.notice-card.unread { border-left: 3px solid #f0b429; background: #1b242e; }
.notice-card.expired { opacity: .78; }
.notice-card h6 { font-size: .92rem; color: #e6edf5; }
.notice-body { white-space: pre-line; line-height: 1.7; color: #cdd8e4; font-size: .8rem; }
.min-w-0 { min-width: 0; }
.reward-row { display: flex; flex-wrap: wrap; gap: 8px; }
.reward-chip {
  display: inline-flex; align-items: center; gap: 6px;
  background: #121820; border: 1px solid #2d3a48; border-radius: 999px;
  padding: 3px 10px; color: #e6edf5; font-size: .8rem;
}
.signin-hero { display: flex; align-items: center; gap: 20px; flex-wrap: wrap; }
.signin-count { min-width: 190px; }
.signin-kicker { color: #9aabbb; font-size: .74rem; }
.signin-big { color: #f0d89a; font-size: 2.1rem; font-weight: 800; line-height: 1.15; }
.signin-big span { color: #8696a6; font-size: 1rem; font-weight: 400; }
.signin-sub { color: #aab8c6; font-size: .78rem; }
.signin-progress-wrap { flex: 1 1 240px; min-width: 200px; }
.signin-progress-label, .signin-today { font-size: .76rem; color: #9aabbb; }
.signin-progress { height: 10px; border-radius: 999px; background: #232c35; margin: 7px 0; overflow: hidden; }
.signin-progress-bar { height: 100%; border-radius: 999px; background: #d4af37; transition: width .25s; }
.signin-btn { min-width: 128px; }
.reward-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(96px, 1fr)); gap: 8px; }
.reward-cell {
  display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 3px;
  min-height: 84px; padding: 8px 4px; border: 1px solid #2a3038; border-radius: 9px; background: #151c24;
}
.reward-cell.rule-cell { min-height: 76px; }
.reward-name { font-size: .72rem; color: #c8d6e4; text-align: center; line-height: 1.25; }
.reward-count { color: #ffc107; font-size: .8rem; font-weight: 700; }
.rule-line { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 10px; font-size: .82rem; }
.rule-day { color: #f0d89a; font-weight: 700; }
.rule-reward { color: #c8d6e4; }
.milestone-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 9px; }
.milestone { border: 1px solid #2a3038; border-radius: 9px; background: #151c24; padding: 9px 11px; }
.milestone.ready { border-color: #4b8bd6; }
.milestone.done { border-color: #3f7a4c; background: #142019; }
.milestone.locked { opacity: .68; }
.milestone-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px; }
.milestone-head b { color: #f0d89a; font-size: .86rem; }
.milestone-state { font-size: .7rem; color: #9aabbb; }
.milestone.done .milestone-state { color: #8fe0a8; }
.milestone.ready .milestone-state { color: #8ccaff; }
.milestone-reward { display: flex; align-items: center; gap: 6px; font-size: .74rem; color: #c8d6e4; line-height: 1.7; }

/* 域外黑洞 */
.phantom-hero { display: flex; align-items: center; gap: 20px; flex-wrap: wrap; }
.phantom-count { min-width: 180px; }
.phantom-score { flex: 1 1 200px; }
.phantom-score-num { color: #8ccaff; font-size: 1.7rem; font-weight: 800; line-height: 1.2; }
.phantom-score-num span { color: #8696a6; font-size: .85rem; font-weight: 400; }
.rule-item { color: #c8d6e4; line-height: 1.9; }
.rank-table { border: 1px solid #2a3038; border-radius: 8px; overflow: hidden; }
.rank-row {
  display: grid;
  grid-template-columns: 56px 1fr 80px 110px 56px;
  align-items: center;
  gap: 6px;
  padding: 6px 10px;
  font-size: .8rem;
  border-bottom: 1px solid #222a32;
}
.rank-row:last-child { border-bottom: none; }
.rank-row.rank-head { background: #141a20; color: #8b939d; font-size: .72rem; }
.rank-row.me { background: #1b2a1f; }
.rank-no { font-weight: 700; color: #9aa6b2; }
.rank-no.top1 { color: #ffd24a; }
.rank-no.top2 { color: #d6dee8; }
.rank-no.top3 { color: #d79a63; }
.rank-name { color: #dbe8f5; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.rank-score { color: #8ccaff; font-weight: 700; }
.rank-dmg { color: #9de7b4; font-variant-numeric: tabular-nums; }
.rank-battles { color: #8696a6; }
.overlay {
  position: fixed; inset: 0;
  background: rgba(0, 0, 0, .55);
  display: flex; align-items: center; justify-content: center;
  z-index: 1100;
}
.dialog {
  background: #212529;
  border: 1px solid #2a2f36;
  border-radius: 10px;
  padding: 16px;
  width: 90%;
  max-width: 440px;
}
.phantom-dialog { max-width: 560px; max-height: 88vh; overflow-y: auto; }
.phantom-field { margin-bottom: 10px; }
.phantom-label { font-size: .75rem; color: #98a9ba; margin-bottom: 5px; }
.phantom-troops { display: flex; flex-direction: column; gap: 6px; max-height: 190px; overflow-y: auto; }
.phantom-troop {
  display: flex; align-items: center; gap: 8px;
  padding: 5px 8px; border: 1px solid #2a3038; border-radius: 7px; background: #151c24;
}
.phantom-troop-name { flex: 1; font-size: .8rem; color: #dbe8f5; }
.phantom-input { width: 84px; }
.phantom-stock { font-size: .72rem; color: #7f929f; }
.phantom-row { display: flex; gap: 10px; }
.formation-preview { margin-top: 7px; padding: 8px 10px; border: 1px solid #33465a; border-radius: 8px; background: #111b26; font-size: .76rem; color: #cfe1f3; line-height: 1.55; }
.formation-preview.muted { color: #8fa2b4; }
.formation-next { color: #8fd18f; }
.formation-counter { color: #f0cf87; }
.phantom-summary {
  margin-top: 8px; padding: 8px 10px; border-radius: 7px;
  background: #12232e; border: 1px solid #2b566b; color: #a8e2ff; font-size: .78rem;
}
.phantom-summary b { color: #ffd97a; }

.phantom-confirm-dialog { max-width: 520px; }
.phantom-confirm-list { margin: 0 0 12px; padding-left: 18px; color: #f0c36b; font-size: 0.86rem; line-height: 1.7; }
</style>
