<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
const rankSealSrc = `${import.meta.env.BASE_URL}assets/icons/rank/seal.png`
import { RouterLink, RouterView } from 'vue-router'
import { useAuthStore } from '@/stores/auth'
import { useCityStore } from '@/stores/city'
import { useRoute, useRouter } from 'vue-router'
import { announcementApi, itemApi, jewelApi, rankApi, type ItemInfo, type JewelInfo, type ItemQueue, type RankView } from '@/api/game'
import GameIcon from '@/components/GameIcon.vue'
import RacePicker from '@/components/RacePicker.vue'
import { useRaceStore } from '@/stores/race'

// 顶部导航 + 全局「我的包裹」弹框（道具/珠宝两个 tab）
const auth = useAuthStore()
const cityStore = useCityStore()
const raceStore = useRaceStore()
const router = useRouter()
const route = useRoute()
const isLogin = computed(() => route.path === '/login')

// 公告未读角标：登录后加载，公告页标记已读/领取后通过事件即时刷新。
const announcementUnread = ref(0)
async function loadAnnouncementUnread() {
  if (!auth.token) { announcementUnread.value = 0; return }
  try { announcementUnread.value = (await announcementApi.unread()).unread } catch { /* 不阻塞导航 */ }
}
function onAnnouncementsChanged(e: Event) {
  const n = (e as CustomEvent<{ unread?: number }>).detail?.unread
  if (typeof n === 'number') announcementUnread.value = n
  else void loadAnnouncementUnread()
}

// 科技研究导航门禁：科研中心 ≥1 才可点（10 章）；「我的部队」始终可进，征兵按钮再校验兵工厂
const canResearch = computed(() => (cityStore.currentCity?.labLevel ?? 0) >= 1)

// 全局城市切换：所有页面都在顶栏直接换城，不必先回城市内政。
const cityMenuOpen = ref(false)
const currentCity = computed(() => cityStore.currentCity)

async function loadCities() {
  if (!auth.token) return
  try { await cityStore.refresh() } catch { /* 城市列表失败不阻塞导航 */ }
}

function switchCity(id: number) {
  cityStore.switchCity(id)
  cityMenuOpen.value = false
}

function logout() {
  auth.logout()
  router.push('/login')
}

const bagOpen = ref(false)
const bagTab = ref<'items' | 'jewels'>('items')
const items = ref<ItemInfo[]>([])
const jewels = ref<JewelInfo[]>([])
const bagError = ref('')

// ---- 官职（12.3/12.4）：全局导航栏展示，点击查看晋升 ----
const rank = ref<RankView | null>(null)
const rankOpen = ref(false)
const rankErr = ref('')
const rankMsg = ref('')
const rankActing = ref(false)

async function loadRank() {
  try {
    rank.value = await rankApi.view()
    rankErr.value = ''
  } catch (e: any) {
    rank.value = null
    rankErr.value = e?.message ?? '官职加载失败'
    console.error('[rank] 加载失败', e)
  }
}

async function openRank() {
  rankOpen.value = true
  rankErr.value = ''
  rankMsg.value = ''
  await loadRank()
}

async function promoteRank() {
  if (rankActing.value || !rank.value?.canPromote) return
  rankActing.value = true
  rankErr.value = ''
  rankMsg.value = ''
  try {
    rank.value = await rankApi.promote()
    rankMsg.value = `已晋升为 ${rank.value.rankName}，可拥有城市名额 ${rank.value.citySlots} 座。`
  } catch (e: any) {
    rankErr.value = e?.message ?? '晋升失败'
  } finally {
    rankActing.value = false
  }
}

// ---- 种族（账号级）：顶栏展示 + 首次登录补选 + 换族令 ----
const raceOpen = ref(false)

watch(() => auth.token, (t) => {
  if (t) {
    void loadRank()
    void loadCities()
    void maybePromptRace()
    void loadAnnouncementUnread()
  } else {
    rank.value = null
    cityMenuOpen.value = false
    raceStore.view = null
    raceOpen.value = false
    announcementUnread.value = 0
  }
}, { immediate: true })
// 建城等会改变城市数量的操作完成后，顶部官职名额立即刷新（无需手动刷新页面）。
function onRankChanged() {
  if (auth.token) void loadRank()
}

// ---- 种族（账号级）：顶栏展示 + 首次登录补选 + 换族令 ----
const raceMode = ref<'choose' | 'change' | 'view'>('view')
const raceBusy = ref(false)
const raceHover = ref(false)
const changeRaceItem = ref<ItemInfo | null>(null)
const selectedRace = computed(() => raceStore.selected)

function openRace(mode: 'choose' | 'change' | 'view' = 'view') {
  raceMode.value = mode
  raceOpen.value = true
  raceHover.value = false
  void raceStore.load()
}

/** 存量已过 4 级的账号：每次浏览器会话登录后弹一次补选，之后可从顶栏进入。 */
async function maybePromptRace() {
  if (!auth.token || !auth.playerId) return
  const key = `ag_race_prompt_${auth.playerId}`
  // 先加载种族：即使本次会话已经提示过补选，也要恢复顶栏和战斗面板的种族状态。
  await raceStore.load()
  if (raceStore.needChoice && !sessionStorage.getItem(key)) {
    sessionStorage.setItem(key, '1')
    openRace('choose')
  }
}

async function confirmRace(raceId: number) {
  if (raceBusy.value) return
  raceBusy.value = true
  try {
    if (raceMode.value === 'change' && changeRaceItem.value) {
      await executeBagItem(changeRaceItem.value, { raceId })
      changeRaceItem.value = null
    } else {
      await raceStore.choose(raceId)
      window.dispatchEvent(new CustomEvent('ag:race-chosen', { detail: { raceId } }))
    }
    raceOpen.value = false
    await raceStore.load()
  } catch (e: any) {
    raceBusy.value = false
    bagError.value = e?.message ?? '种族选择失败'
    return
  }
  raceBusy.value = false
}

function onGlobalKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape') return
  if (raceOpen.value) { raceOpen.value = false; return }
  if (bagOpen.value) { bagOpen.value = false; return }
  if (accelOpen.value) { accelOpen.value = false; return }
}
onMounted(() => {
  window.addEventListener('ag:rank-changed', onRankChanged)
  window.addEventListener('ag:announcements-changed', onAnnouncementsChanged)
  window.addEventListener('keydown', onGlobalKeydown)
})
onUnmounted(() => {
  window.removeEventListener('ag:rank-changed', onRankChanged)
  window.removeEventListener('ag:announcements-changed', onAnnouncementsChanged)
  window.removeEventListener('keydown', onGlobalKeydown)
})

const JEWEL_CATALOG: JewelInfo[] = [
  { type: 1, name: '嘉禾珠', icon: '', price: 8000, count: 0, desc: '平原 / 草原出产' },
  { type: 2, name: '沉香珀', icon: '', price: 10000, count: 0, desc: '草原 / 森林 / 沼泽出产' },
  { type: 3, name: '昆冈玉', icon: '', price: 12000, count: 0, desc: '森林 / 山脉 / 海底森林出产' },
  { type: 4, name: '玄曜晶', icon: '', price: 15000, count: 0, desc: '沼泽 / 海底森林 / 海底油田出产' },
  { type: 5, name: '沧溟珠', icon: '', price: 18000, count: 0, desc: '海洋 / 海底油田出产，须下海采集' }
]

const jewelList = computed(() =>
  JEWEL_CATALOG.map(j => ({ ...j, count: jewels.value.find(x => x.type === j.type)?.count ?? 0 })))
const jewelTotal = computed(() => jewelList.value.reduce((sum, j) => sum + j.count, 0))

async function openBag() {
  bagOpen.value = true
  bagTab.value = 'items'
  bagError.value = ''
  const [itemResult, jewelResult] = await Promise.allSettled([itemApi.my(), jewelApi.my()])
  if (itemResult.status === 'fulfilled') {
    items.value = itemResult.value
  } else {
    items.value = []
    bagError.value = itemResult.reason?.message ?? '道具加载失败'
  }
  if (jewelResult.status === 'fulfilled') {
    jewels.value = jewelResult.value
  } else {
    jewels.value = []
    bagError.value = jewelResult.reason?.message ?? '珠宝加载失败'
  }
}
async function reloadBag() {
  try { items.value = await itemApi.my() } catch (e: any) {
    bagError.value = e?.message ?? '道具加载失败'
  }
}

// ---- 道具使用：宝箱直接开，迁城/指定箱先补参数，加速券选队列 ----
const bagMsg = ref('')
const bagUseBusy = ref(false)
const accelOpen = ref(false)
const accelItem = ref<ItemInfo | null>(null)
const accelQueues = ref<ItemQueue[]>([])
const accelBusy = ref(false)
const accelErr = ref('')

const choiceOpen = ref(false)
const choiceItem = ref<ItemInfo | null>(null)
const choiceMode = ref<'resource' | 'jewel'>('resource')
const choiceValue = ref<string | number>('food')
const RESOURCE_CHOICES = [
  { key: 'food', name: '粮食', icon: 1 },
  { key: 'stone', name: '矿产', icon: 2 },
  { key: 'oil', name: '石油', icon: 3 },
  { key: 'rare', name: '稀土', icon: 4 }
] as const
const JEWEL_CHOICES = [
  { id: 1, name: '嘉禾珠' }, { id: 2, name: '沉香珀' }, { id: 3, name: '昆冈玉' },
  { id: 4, name: '玄曜晶' }, { id: 5, name: '沧溟珠' }
] as const

async function useBagItem(it: ItemInfo) {
  if (bagUseBusy.value) return
  bagMsg.value = ''
  bagError.value = ''
  const cityId = cityStore.currentCityId
  if (!cityId) { bagError.value = '请先选择当前城市'; return }
  if (it.type === 34) {
    changeRaceItem.value = it
    bagOpen.value = false
    openRace('change')
    return
  }
  if ((it.type <= 7) || it.type === 21 || it.type === 22) {
    bagError.value = `${it.name} 请在对应军官/阵法界面使用`
    return
  }
  if (it.type === 29) {
    bagError.value = '立即完成令请在建筑、科技、征兵、城防或出征队列旁的「加速」中使用'
    return
  }
  const options: Record<string, unknown> = {}
  if (it.type === 14) {
    choiceItem.value = it
    choiceMode.value = 'resource'
    choiceValue.value = RESOURCE_CHOICES[0].key
    choiceOpen.value = true
    return
  }
  if (it.type >= 18 && it.type <= 20) {
    choiceItem.value = it
    choiceMode.value = 'jewel'
    choiceValue.value = 1
    choiceOpen.value = true
    return
  }
  if (it.type === 25) {
    const x = window.prompt('高级迁城：输入目标 X 坐标', String(currentCity.value?.tileX ?? 50))
    if (x === null) return
    const y = window.prompt('高级迁城：输入目标 Y 坐标', String(currentCity.value?.tileY ?? 50))
    if (y === null) return
    if (!Number.isInteger(Number(x)) || !Number.isInteger(Number(y))) { bagError.value = '坐标必须是整数'; return }
    options.x = Number(x); options.y = Number(y)
  }
  if (it.type === 24 && !window.confirm('随机迁城需要先放弃当前城市全部野地，确定使用？')) return
  if (it.type === 33 && !window.confirm('立即完成当前城市所有施工中的建筑和市政中心升级？该操作不返还资源。')) return
  if (it.type === 23 || it.type === 26) {
    if (!window.confirm(`使用「${it.name}」？效果作用于当前城市 ${currentCity.value?.name ?? ''}。`)) return
  }
  if (it.type === 27 || it.type === 28 || it.type === 30 || it.type === 31 || it.type === 32) {
    try {
      accelQueues.value = await itemApi.queues(cityId)
      if (!accelQueues.value.length) { bagError.value = '当前城市没有可加速的进行中队列'; return }
      accelItem.value = it
      accelErr.value = ''
      accelOpen.value = true
    } catch (e: any) { bagError.value = e?.message ?? '队列加载失败' }
    return
  }
  await executeBagItem(it, options)
}

async function confirmChoice() {
  const it = choiceItem.value
  if (!it || bagUseBusy.value) return
  const options: Record<string, unknown> = choiceMode.value === 'resource'
    ? { resourceType: choiceValue.value }
    : { jewelType: choiceValue.value }
  choiceOpen.value = false
  await executeBagItem(it, options)
}

async function executeBagItem(it: ItemInfo, options: Record<string, unknown>) {
  const cityId = cityStore.currentCityId
  if (!cityId) { bagError.value = '请先选择当前城市'; return }
  bagUseBusy.value = true
  try {
    const result = await itemApi.use(cityId, it.type, options)
    bagMsg.value = `已使用「${it.name}」：${result.message}`
    await reloadBag()
    await cityStore.refresh()
    if (it.type === 34) await raceStore.load()
    if (it.type === 24 || it.type === 25 || it.type === 33) window.location.reload()
  } catch (e: any) {
    bagError.value = e?.message ?? '使用失败'
  } finally {
    bagUseBusy.value = false
  }
}

async function applyAccel(q: ItemQueue) {
  if (!accelItem.value || accelBusy.value) return
  const cityId = cityStore.currentCityId
  if (!cityId) return
  accelBusy.value = true
  accelErr.value = ''
  try {
    const result = await itemApi.use(cityId, accelItem.value.type,
      { targetType: q.targetType, targetId: q.targetId })
    bagMsg.value = `已对「${q.label}」使用${accelItem.value.name}：${result.message}`
    accelOpen.value = false
    accelItem.value = null
    await reloadBag()
    await cityStore.refresh()
  } catch (e: any) {
    accelErr.value = e?.message ?? '加速失败'
  } finally {
    accelBusy.value = false
  }
}
</script>

<template>
  <nav v-if="!isLogin" class="navbar navbar-dark bg-dark px-3">
    <RouterLink class="navbar-brand" to="/city">崛起Utrl</RouterLink>
    <button v-if="auth.token" class="rank-chip me-3" title="查看当前官职、晋升奖励与消耗" @click="openRank">
      <img class="rank-medal" :src="rankSealSrc" alt="" aria-hidden="true" />
      <span class="rank-name">{{ rank?.rankName ?? (rankErr ? '读取失败' : '加载中') }}</span>
      <span class="rank-city">{{ rank ? `${rank.cityCount}/${rank.citySlots} 城` : '点击重试' }}</span>
    </button>
    <div v-if="auth.token" class="race-chip-wrap me-3">
      <button class="race-chip" :class="{ empty: !selectedRace }"
              :title="selectedRace ? `${selectedRace.name} · 点击查看种族资料` : '未选择 · 点击选择种族'"
              @click="openRace(raceStore.needChoice ? 'choose' : 'view')"
              @mouseenter="raceHover = true" @mouseleave="raceHover = false">
        <GameIcon kind="race" :id="selectedRace?.id ?? 1" :size="21" />
        <span class="race-kicker">种族</span>
        <b class="race-label">{{ selectedRace?.name ?? '未选择' }}</b>
      </button>
      <div v-if="raceHover" class="race-popover" @mouseenter="raceHover = true" @mouseleave="raceHover = false">
        <template v-if="selectedRace">
          <div class="race-pop-head">
            <GameIcon kind="race" :id="selectedRace.id" :size="30" />
            <div>
              <b :style="{ color: selectedRace.color }">{{ selectedRace.name }}</b>
              <div class="small text-muted">克制 {{ selectedRace.counterName }} · {{ selectedRace.branchName }}专精</div>
            </div>
          </div>
          <div v-for="(b, i) in selectedRace.bonusTexts" :key="i" class="race-pop-bonus">{{ b }}</div>
        </template>
        <template v-else>
          <div class="small text-muted mb-1">尚未选择种族。市政中心升 4 级时必须选择。</div>
          <div class="small">朝蟒 → 夜兔 → 夕鸮 → 朝蟒，点击查看三族详情。</div>
        </template>
      </div>
    </div>
    <div v-if="auth.token" class="city-switch-wrap me-3">
      <button class="city-chip" :class="{ open: cityMenuOpen }" title="切换当前城市（所有页面通用）"
              @click="cityMenuOpen = !cityMenuOpen">
        <span class="city-kicker">当前城市</span>
        <b class="city-name">{{ currentCity?.name ?? '加载中' }}</b>
        <span v-if="currentCity" class="city-coord">（{{ currentCity.tileX }}, {{ currentCity.tileY }}）</span>
        <span class="city-switch-action">切换 ▾</span>
      </button>
      <div v-if="cityMenuOpen" class="city-menu-mask" @click="cityMenuOpen = false"></div>
      <div v-if="cityMenuOpen" class="city-menu">
        <div class="city-menu-title">选择当前城市</div>
        <button v-for="c in cityStore.cities" :key="c.id" class="city-option"
                :class="{ active: c.id === cityStore.currentCityId }" @click="switchCity(c.id)">
          <span class="city-option-name">{{ c.id === cityStore.currentCityId ? '✓ ' : '' }}{{ c.name }}</span>
          <span class="city-option-coord">（{{ c.tileX }}, {{ c.tileY }}）</span>
          <span class="city-option-level">市政 Lv{{ c.townhallLevel }}</span>
        </button>
        <div v-if="!cityStore.cities.length" class="city-menu-empty">暂无城市</div>
        <div class="city-menu-tip">切换后当前页面会自动按新城市刷新</div>
      </div>
    </div>
    <div v-if="auth.token" class="d-flex gap-3 align-items-center">
      <RouterLink class="nav-link" to="/city"><GameIcon kind="nav" :id="1" :size="16" class="nav-ico" />城市内政</RouterLink>
      <a class="nav-link" @click="$router.push('/recruit')"><GameIcon kind="nav" :id="2" :size="16" class="nav-ico" />我的部队</a>
      <a class="nav-link" :class="{ 'nav-disabled': !canResearch }"
         :title="canResearch ? '' : '需先建造科研中心（1 级以上）'"
         @click="canResearch && $router.push('/tech')"><GameIcon kind="nav" :id="3" :size="16" class="nav-ico" />科技研究</a>
      <RouterLink class="nav-link" to="/map"><GameIcon kind="nav" :id="4" :size="16" class="nav-ico" />世界地图</RouterLink>
      <RouterLink class="nav-link" to="/wildlands"><GameIcon kind="nav" :id="5" :size="16" class="nav-ico" />我的野地</RouterLink>
      <RouterLink class="nav-link" to="/troops"><GameIcon kind="nav" :id="6" :size="16" class="nav-ico" />指挥部</RouterLink>
      <RouterLink class="nav-link" to="/reports"><GameIcon kind="nav" :id="7" :size="16" class="nav-ico" />战报中心</RouterLink>
      <RouterLink class="nav-link" to="/leaderboard"><GameIcon kind="nav" :id="9" :size="16" class="nav-ico" />全区排行</RouterLink>
      <RouterLink class="nav-link" to="/activities"><GameIcon kind="nav" :id="10" :size="16" class="nav-ico" />活动</RouterLink>
      <RouterLink class="nav-link notice-link" to="/notices">公告<span v-if="announcementUnread" class="notice-dot">{{ announcementUnread > 99 ? '99+' : announcementUnread }}</span></RouterLink>
      <a class="nav-link" @click="openBag"><GameIcon kind="nav" :id="8" :size="16" class="nav-ico" />我的包裹</a>
      <button class="btn btn-outline-light btn-sm" @click="logout">退出</button>
    </div>
  </nav>
  <main :class="isLogin ? 'login-main' : 'container mt-3'">
    <RouterView :key="cityStore.currentCityId" />
  </main>

  <!-- 我的包裹弹框：道具 / 珠宝 -->
  <div v-if="bagOpen" class="overlay" @click.self="bagOpen = false">
    <div class="dialog bag-dialog">
      <div class="bag-head d-flex align-items-center mb-2">
        <strong>我的包裹</strong>
        <button class="btn btn-sm btn-outline-light ms-auto" @click="bagOpen = false">✕ 关闭</button>
      </div>
      <p class="small text-muted mb-2">道具与珠宝分开存放；鼠标悬停可查看描述。按 Esc 或点击遮罩也可关闭。</p>

      <div class="bag-tabs">
        <button class="bag-tab" :class="{ active: bagTab === 'items' }" @click="bagTab = 'items'">
          道具 <span class="tab-count">{{ items.length }}</span>
        </button>
        <button class="bag-tab" :class="{ active: bagTab === 'jewels' }" @click="bagTab = 'jewels'">
          珠宝 <span class="tab-count">{{ jewelTotal }}</span>
        </button>
      </div>

      <div class="bag-body">
      <div v-if="bagError" class="alert alert-danger py-1 small mt-2">{{ bagError }}</div>
      <div v-if="bagMsg" class="alert alert-success py-1 small mt-2">{{ bagMsg }}</div>

      <template v-if="bagTab === 'items'">
        <div v-if="!items.length" class="text-muted mt-2">暂无道具</div>
        <template v-else>
          <div v-for="cat in ['军官道具', '宝箱', '阵法道具', '功能道具', '加速道具']" :key="cat">
            <template v-if="items.some(i => i.category === cat)">
              <div class="cat-title">{{ cat }}</div>
              <div class="bag-grid mb-2">
                <div v-for="it in items.filter(i => i.category === cat)" :key="it.type"
                     class="bag-cell" :title="it.desc">
                  <div class="icon"><GameIcon kind="items" :id="it.type" :size="44" /></div>
                  <div class="nm">{{ it.name }}</div>
                  <span class="count">{{ it.count }}</span>
                  <button v-if="it.type >= 8 && it.type !== 29" class="bag-use" :disabled="bagUseBusy"
                          @click.stop="useBagItem(it)">使用</button>
                  <span v-else-if="it.type === 29" class="bag-use bag-use-hint"
                        title="请在对应队列旁点击「加速」使用">队列中使用</span>
                </div>
              </div>
            </template>
          </div>
        </template>
      </template>

      <template v-else>
        <div class="jewel-summary">共 {{ jewelTotal }} 颗 · 不占负重与仓库</div>
        <div class="bag-grid mb-2">
          <div v-for="j in jewelList" :key="j.type" class="bag-cell jewel-cell"
               :class="{ empty: j.count === 0 }"
               :title="`${j.desc}\n系统价 ${j.price.toLocaleString()} 黄金`">
            <div class="icon"><GameIcon kind="jewels" :id="j.type" :size="46" /></div>
            <div class="nm">{{ j.name }}</div>
            <span class="count">{{ j.count }}</span>
          </div>
        </div>
        <div v-if="!jewelTotal" class="small text-muted">
          暂无珠宝。采集取消或召回时会按 12.2 判定发放。
        </div>
        <div v-else class="small text-muted">珠宝独立存放，不占城市仓库。</div>
      </template>
      </div>
    </div>
  </div>

  <!-- 指定资源/珠宝箱：点选目标，不再用 prompt 输入 -->
  <div v-if="choiceOpen && choiceItem" class="overlay choice-overlay" @click.self="choiceOpen = false">
    <div class="dialog choice-dialog">
      <div class="d-flex align-items-center mb-2">
        <span class="me-2"><GameIcon kind="items" :id="choiceItem.type" :size="34" /></span>
        <div>
          <strong>{{ choiceItem.name }}</strong>
          <div class="small text-muted">{{ choiceMode === 'resource' ? '选择要领取的资源' : '选择要领取的珠宝' }}</div>
        </div>
        <button class="btn-close ms-auto" @click="choiceOpen = false"></button>
      </div>
      <div v-if="choiceMode === 'resource'" class="choice-grid">
        <button v-for="r in RESOURCE_CHOICES" :key="r.key" class="choice-card"
                :class="{ selected: choiceValue === r.key }" @click="choiceValue = r.key">
          <GameIcon kind="resources" :id="r.icon" :size="42" />
          <span>{{ r.name }}</span>
        </button>
      </div>
      <div v-else class="choice-grid">
        <button v-for="j in JEWEL_CHOICES" :key="j.id" class="choice-card"
                :class="{ selected: choiceValue === j.id }" @click="choiceValue = j.id">
          <GameIcon kind="jewels" :id="j.id" :size="42" />
          <span>{{ j.name }}</span>
        </button>
      </div>
      <div class="d-flex justify-content-end gap-2 mt-3">
        <button class="btn btn-sm btn-outline-secondary" @click="choiceOpen = false">取消</button>
        <button class="btn btn-sm btn-primary" :disabled="bagUseBusy" @click="confirmChoice">确定</button>
      </div>
    </div>
  </div>

  <!-- 加速券：选择当前城的队列 -->
  <div v-if="accelOpen" class="overlay" @click.self="accelOpen = false">
    <div class="dialog" style="max-width: 620px">
      <div class="d-flex mb-2">
        <strong class="d-inline-flex align-items-center gap-2"><GameIcon kind="items" :id="accelItem?.type" :size="26" /> 使用{{ accelItem?.name }}</strong>
        <button class="btn-close ms-auto" @click="accelOpen = false"></button>
      </div>
      <p class="small text-muted mb-2">只对选中的队列当次生效；已完成或不可加速的队列不会出现。</p>
      <div v-if="accelErr" class="alert alert-danger py-1 small">{{ accelErr }}</div>
      <div v-if="!accelQueues.length" class="text-muted">当前没有可加速队列</div>
      <button v-for="q in accelQueues" :key="q.targetType + '-' + q.targetId" class="accel-queue"
              :disabled="accelBusy" @click="applyAccel(q)">
        <span class="accel-label">{{ q.label }}</span>
        <span class="accel-time">剩余 {{ Math.ceil(q.remainingSec / 60) }} 分钟</span>
        <span class="accel-go">加速 →</span>
      </button>
    </div>
  </div>

    <!-- 官职弹窗：当前品级 / 下一级奖励 / 升品消耗 -->
    <div v-if="rankOpen" class="overlay" @click.self="rankOpen = false">
      <div class="dialog rank-dialog">
        <div class="d-flex align-items-center mb-2">
          <strong>官职与晋升</strong>
          <button class="btn-close ms-auto" @click="rankOpen = false"></button>
        </div>

        <div v-if="rankErr" class="alert alert-danger py-1 small">{{ rankErr }}</div>
        <div v-if="rankMsg" class="alert alert-success py-1 small">{{ rankMsg }}</div>

        <template v-if="rank">
          <div class="rank-hero">
            <img class="rank-seal" :src="rankSealSrc" alt="" aria-hidden="true" />
            <div class="flex-grow-1">
              <div class="rank-kicker">当前官职</div>
              <div class="rank-big">{{ rank.rankName }}</div>
              <div class="small text-muted">
                可拥有城市 <b class="text-info">{{ rank.citySlots }}</b> 座
                · 当前已拥有 {{ rank.cityCount }} 座
              </div>
            </div>
            <div class="rank-order">{{ rank.rankCode }}<span>/18</span></div>
          </div>

          <div v-if="!rank.maxRank" class="rank-promo">
            <div class="d-flex align-items-center">
              <div>
                <span class="rank-kicker">下一级</span>
                <strong class="ms-1">{{ rank.nextRankName }}</strong>
              </div>
              <span class="badge text-bg-secondary ms-auto">{{ rank.nextRankCode }} / 18</span>
            </div>

            <div class="rank-reward">晋升奖励：{{ rank.rewardText }}</div>

            <div class="rank-cost-title">升品消耗（提交后立即消耗）</div>
            <div class="rank-costs">
              <div v-for="c in rank.cost" :key="c.type" class="rank-cost"
                   :class="{ missing: !c.enough }">
                <span class="rank-cost-icon">{{ c.icon }}</span>
                <span>{{ c.name }}</span>
                <b>{{ c.owned }} / {{ c.need }}</b>
              </div>
            </div>
            <div v-if="rank.reason" class="small text-danger mt-1">{{ rank.reason }}</div>

            <button class="btn btn-sm btn-primary w-100 mt-2"
                    :disabled="!rank.canPromote || rankActing"
                    @click="promoteRank">
              {{ rankActing ? '晋升中…' : (rank.canPromote ? `晋升 ${rank.nextRankName}` : '珠宝不足，暂时不能晋升') }}
            </button>
          </div>
          <div v-else class="alert alert-warning py-1 small">已至正一品（最高官职），无法继续晋升。</div>

          <div class="small text-muted mt-2">
            官职只影响可拥有城市名额，不提供资源产出、战斗、存储或野地数量加成；
            晋升不消耗黄金、资源、人口，也不要求建筑前置。
          </div>

          <details class="rank-route">
            <summary>查看全部 18 级品级与城市名额</summary>
            <div class="rank-route-grid">
              <div v-for="r in rank.ranks" :key="r.code" class="rank-route-item"
                   :class="{ current: r.code === rank.rankCode, future: r.code > rank.rankCode }">
                <span>{{ r.name }}</span>
                <span>{{ r.citySlots }} 城</span>
              </div>
            </div>
          </details>
        </template>
        <div v-else class="text-center py-3">
          <div class="small mb-2" :class="rankErr ? 'text-danger' : 'text-muted'">
            {{ rankErr ? `官职读取失败：${rankErr}` : '加载中…' }}
          </div>
          <button class="btn btn-sm btn-outline-light" @click="loadRank">重试</button>
          <div v-if="rankErr" class="small text-muted mt-2">
            若一直失败，多为后端版本未包含 /api/rank 接口，请重新部署后端。
          </div>
        </div>
      </div>
    </div>

    <!-- 种族：首次选择 / 换族令 / 资料查看 -->
    <RacePicker v-if="raceOpen && raceStore.view" :view="raceStore.view" :mode="raceMode"
                :busy="raceBusy" @select="confirmRace" @close="raceOpen = false" />
</template>

<style scoped>
.login-main { padding: 0; }
.nav-link { color: #adb5bd; }
.nav-disabled { color: #555c63 !important; cursor: not-allowed !important; text-decoration: line-through; }
.overlay {
  position: fixed; inset: 0;
  background: rgba(0, 0, 0, 0.55);
  display: flex; align-items: center; justify-content: center;
  z-index: 1050;
  cursor: var(--game-cursor-pointer, pointer);
}
.bag-dialog {
  max-width: 620px;
  max-height: 88vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.bag-head { flex-shrink: 0; }
.bag-head .btn { white-space: nowrap; }
.bag-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  padding-right: 4px;
}
.dialog {
  background: #212529;
  border: 1px solid #2a2f36;
  border-radius: 10px;
  padding: 16px;
  width: 90%;
  max-width: 440px;
  cursor: var(--game-cursor-default, default);
}
.cat-title {
  font-size: 0.78rem;
  color: #8b939d;
  border-bottom: 1px solid #2a2f36;
  padding-bottom: 4px;
  margin: 8px 0;
}
.bag-tabs {
  display: flex;
  gap: 6px;
  border-bottom: 1px solid #2a2f36;
  margin-bottom: 10px;
}
.bag-tab {
  border: 1px solid transparent;
  border-bottom: none;
  border-radius: 7px 7px 0 0;
  background: transparent;
  color: #8b939d;
  padding: 6px 12px;
  font-size: 0.85rem;
}
.bag-tab:hover { color: #fff; background: #1b1f24; }
.bag-tab.active {
  color: #ffc107;
  background: #1b1f24;
  border-color: #2a2f36;
}
.tab-count {
  display: inline-block;
  min-width: 20px;
  padding: 0 5px;
  margin-left: 4px;
  border-radius: 999px;
  background: #343a40;
  color: #ced4da;
  font-size: 0.72rem;
}
.jewel-summary {
  font-size: 0.78rem;
  color: #ffc107;
  margin: 2px 0 8px;
}
.jewel-cell { border-color: #4b3f1f; background: #221f16; }
.jewel-cell:hover { border-color: #ffc107; }
.jewel-cell.empty { opacity: 0.38; filter: grayscale(0.7); }
.jewel-cell.empty .count { color: #8b939d; }
.bag-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, 92px);
  gap: 8px;
}
.bag-cell {
  position: relative;
  width: 92px;
  height: 108px;
  border: 1px solid #2a2f36;
  border-radius: 8px;
  background: #1b1f24;
  cursor: help;
  text-align: center;
  padding: 9px 4px 5px;
  user-select: none;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
}
.bag-cell:hover { border-color: #0d6efd; }
.bag-cell .icon { height: 48px; display: flex; align-items: center; justify-content: center; flex: none; }
.bag-cell .nm {
  width: 100%;
  min-height: 15px;
  font-size: 0.7rem;
  line-height: 1.2;
  color: #b6c2ce;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.bag-cell .count {
  position: absolute;
  right: 4px;
  top: 2px;
  font-size: 0.72rem;
  font-weight: 700;
  color: #ffc107;
  text-shadow: 0 0 3px #000;
}
.bag-use {
  width: 100%;
  margin-top: auto;
  flex: none;
  min-height: 20px;
  border: 1px solid #2f6f9f;
  border-radius: 4px;
  background: #12324a;
  color: #9fd8ff;
  font-size: 0.66rem;
  line-height: 1.2;
  padding: 1px 0;
}
.bag-use:hover { background: #1a4a6b; }
.bag-use-hint {
  display: flex;
  align-items: center;
  justify-content: center;
  border-color: #3a3a3a;
  background: #181818;
  color: #8b939d;
  cursor: default;
  text-align: center;
}
.accel-queue {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  margin-bottom: 6px;
  padding: 9px 10px;
  border: 1px solid #2a3a48;
  border-radius: 7px;
  background: #151c23;
  color: #d7e2ec;
  text-align: left;
}
.accel-queue:hover { border-color: #4da3d9; background: #182634; }
.accel-label { flex: 1; font-size: 0.86rem; }
.accel-time { color: #ffc107; font-size: 0.76rem; }
.accel-go { color: #6ec1ff; font-size: 0.78rem; }

/* 种族：官职右侧的城市切换左侧，红框位置 */
.race-chip-wrap { position: relative; z-index: 1052; }
.race-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 1px solid #3f5c68;
  background: linear-gradient(180deg, #1c2d36, #141e25);
  color: #bfe4f2;
  border-radius: 999px;
  padding: 3px 10px 3px 5px;
  font-size: 0.8rem;
  line-height: 1.2;
}
.race-chip:hover { border-color: #6fb6d4; background: #223644; }
.race-chip.empty { border-style: dashed; color: #9fb2c4; }
.race-kicker { color: #7fa6b8; font-size: 0.68rem; }
.race-label { font-size: 0.8rem; }
.race-popover {
  position: absolute;
  left: 0;
  top: calc(100% + 8px);
  z-index: 1060;
  width: 260px;
  border: 1px solid #3f5c68;
  border-radius: 10px;
  background: #121c22;
  box-shadow: 0 10px 30px rgba(0,0,0,.55);
  padding: 9px 11px;
  cursor: default;
}
.race-pop-head { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; }
.race-pop-bonus {
  border-top: 1px solid #26343e;
  padding: 4px 0;
  font-size: 0.72rem;
  color: #cfe4f5;
}

/* 官职：导航栏 logo 右侧，点击查看晋升奖励与消耗 */
.rank-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 1px solid #7a6137;
  background: linear-gradient(180deg, #2b2317, #211b12);
  color: #f0d89a;
  border-radius: 999px;
  padding: 3px 10px 3px 7px;
  font-size: 0.8rem;
  line-height: 1.2;
}
.rank-chip:hover { border-color: #d4af37; background: #332918; }
.rank-medal { width: 19px; height: 19px; object-fit: contain; display: block; filter: drop-shadow(0 0 3px rgba(212, 175, 55, .35)); }
.rank-name { font-weight: 700; letter-spacing: .02em; }
.rank-city { color: #a99a7a; font-size: 0.72rem; }
.rank-dialog { max-width: 620px; }
.rank-hero {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid #6b5730;
  border-radius: 10px;
  background: radial-gradient(circle at 0 0, #332817, #1b1f24 70%);
}
.rank-seal { width: 44px; height: 44px; object-fit: contain; display: block; filter: drop-shadow(0 0 6px rgba(212, 175, 55, .3)); }
.rank-kicker { color: #9b8b6c; font-size: 0.72rem; letter-spacing: .08em; }
.rank-big { font-size: 1.35rem; font-weight: 800; color: #f0d89a; line-height: 1.2; }
.rank-order { margin-left: auto; color: #d4af37; font-size: 1.2rem; font-weight: 800; }
.rank-order span { color: #8b939d; font-size: 0.7rem; font-weight: 400; }
.rank-promo {
  margin-top: 10px;
  border: 1px solid #2a2f36;
  border-radius: 10px;
  background: #1b1f24;
  padding: 10px 12px;
}
.rank-reward {
  margin-top: 8px;
  padding: 6px 9px;
  border-radius: 7px;
  background: #18251c;
  border: 1px solid #285335;
  color: #8fe0a8;
  font-size: 0.82rem;
}
.rank-cost-title { margin-top: 10px; font-size: 0.75rem; color: #8b939d; }
.rank-costs { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 4px; }
.rank-cost {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 1px solid #3a414a;
  border-radius: 7px;
  background: #15191e;
  padding: 3px 8px;
  font-size: 0.8rem;
}
.rank-cost b { color: #8fe0a8; font-weight: 700; }
.rank-cost.missing { border-color: #6b2b2b; background: #241717; }
.rank-cost.missing b { color: #ff8b8b; }
.rank-cost-icon { font-size: 0.9rem; }
.rank-route { margin-top: 12px; }
.rank-route summary { color: #8b939d; font-size: 0.78rem; cursor: var(--game-cursor-pointer, pointer); }
.rank-route-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 4px;
  margin-top: 6px;
}
.rank-route-item {
  display: flex;
  justify-content: space-between;
  gap: 4px;
  border: 1px solid #2a2f36;
  border-radius: 5px;
  padding: 3px 6px;
  font-size: 0.72rem;
  color: #8b939d;
}
.rank-route-item.future { opacity: .55; }
.rank-route-item.current { border-color: #d4af37; color: #f0d89a; background: #2b2317; }
@media (max-width: 768px) {
  .rank-route-grid { grid-template-columns: repeat(2, 1fr); }
  .rank-chip .rank-city { display: none; }
}

/* 全局城市切换：官职右侧，所有页面通用 */
.navbar { flex-wrap: wrap; row-gap: 6px; }
.city-switch-wrap { position: relative; z-index: 1050; }
.city-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 1px solid transparent;
  background: transparent;
  color: #cfe8f5;
  border-radius: 6px;
  padding: 4px 6px;
  font-size: 0.8rem;
  line-height: 1.25;
  white-space: nowrap;
}
.city-chip:hover, .city-chip.open { border-color: #2a3a46; background: #161f27; }
.city-kicker { color: #7f8c99; font-size: 0.68rem; letter-spacing: 0.04em; }
.city-name { color: #e7edf3; font-weight: 700; font-size: 0.82rem; }
.city-coord { color: #8394a4; font-size: 0.72rem; }
.city-switch-action { color: #7db8ff; font-size: 0.7rem; margin-left: 2px; padding-left: 7px; border-left: 1px solid #2a3038; }
.city-menu-mask { position: fixed; inset: 0; z-index: 1040; background: transparent; }
.city-menu {
  position: absolute;
  left: 0;
  top: calc(100% + 8px);
  z-index: 1051;
  min-width: 300px;
  max-width: 380px;
  max-height: 60vh;
  overflow-y: auto;
  border: 1px solid #31566b;
  border-radius: 10px;
  background: #121c22;
  box-shadow: 0 10px 30px rgba(0, 0, 0, .55);
  padding: 7px;
}
.city-menu-title { color: #7fa6b8; font-size: 0.72rem; padding: 3px 8px 6px; }
.city-option {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: #cfe8f5;
  padding: 7px 8px;
  font-size: 0.8rem;
  text-align: left;
}
.city-option:hover { background: #1a2b34; border-color: #31566b; }
.city-option.active { background: #173747; border-color: #4ea8d8; color: #e4f8ff; }
.city-option-name { font-weight: 700; }
.city-option-coord { color: #8fb6c7; font-size: 0.74rem; }
.city-option-level { margin-left: auto; color: #7f9fad; font-size: 0.7rem; }
.city-menu-empty { color: #7f9fad; font-size: 0.8rem; padding: 8px; }
.city-menu-tip { border-top: 1px solid #243843; color: #6f929f; font-size: 0.7rem; margin-top: 5px; padding: 6px 8px 2px; }
@media (max-width: 900px) {
  .city-kicker { display: none; }
  .city-coord { display: none; }
}

</style>

<!-- 光标必须放在非 scoped 样式里，:root / html / body 才能全局命中 -->
<style>
:root {
  --game-cursor-default: url("data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='28'%20height='28'%20viewBox='0%200%2028%2028'%3E%3Cpath%20d='M3%202L3%2023L9.6%2016.9L14.2%2026L18.4%2024L13.8%2015.3L23%2015.1Z'%20fill='%23f3c969'%20stroke='%23121a21'%20stroke-width='1.8'%20stroke-linejoin='round'/%3E%3Cpath%20d='M5%205L5%2017.6L8.4%2014.2'%20fill='none'%20stroke='%23fff2bd'%20stroke-width='1.1'%20stroke-linecap='round'%20opacity='.85'/%3E%3C/svg%3E") 3 2, default;
  --game-cursor-pointer: url("data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='24'%20height='24'%20viewBox='0%200%2024%2024'%3E%3Ccircle%20cx='12'%20cy='12'%20r='7'%20fill='none'%20stroke='%23f3c969'%20stroke-width='1.6'/%3E%3Ccircle%20cx='12'%20cy='12'%20r='2'%20fill='%238fe8ff'%20stroke='%23121a21'%20stroke-width='.8'/%3E%3Cpath%20d='M12%201.5v5M12%2017.5v5M1.5%2012h5M17.5%2012h5'%20fill='none'%20stroke='%23f3c969'%20stroke-width='1.2'%20stroke-linecap='round'/%3E%3C/svg%3E") 12 12, pointer;
}
html, body { cursor: var(--game-cursor-default, default); }
a, button, .btn, select, summary, [role="button"], label[for],
.city-chip, .city-option, .rank-chip, .bag-tab, .report-card, .unit-link,
.troop-card, .city-badge, .off-officer-row { cursor: var(--game-cursor-pointer, pointer); }
button:disabled, .btn:disabled, [aria-disabled="true"], .nav-disabled { cursor: not-allowed !important; }
input:not([type]), input[type="text"], input[type="search"], input[type="email"],
input[type="number"], input[type="password"], input[type="tel"], input[type="url"], textarea { cursor: text; }

/* 应用自身负责暗色主题，不依赖浏览器/插件强制暗色 */
:root {
  color-scheme: dark;
  --bs-body-bg: #0f1216;
  --bs-body-color: #e7edf3;
  --bs-secondary-color: #9aa6b2;
  --bs-tertiary-bg: #1b1f24;
  --bs-border-color: #2a3038;
  --bs-link-color: #7db8ff;
  --bs-link-hover-color: #a9d1ff;
  --bs-emphasis-color: #ffffff;
}
html, body, #app {
  min-height: 100%;
  background-color: #0f1216;
  color: #e7edf3;
}
/* Bootstrap 的次级文字在暗色主题下对比度过低，统一提亮 */
body .text-muted, body .text-body-secondary {
  color: #aab8c6 !important;
}
body { margin: 0; }
.navbar { background-color: #151a20 !important; border-bottom: 1px solid #252c35; }
.navbar .navbar-brand, .navbar .nav-link { color: #dbe6f1 !important; }
.navbar .nav-link:hover { color: #ffffff !important; }
.navbar .nav-link { display: inline-flex; align-items: center; gap: 5px; }
.nav-ico { opacity: 0.9; filter: drop-shadow(0 1px 2px rgba(0,0,0,.55)); }
.notice-link { position: relative; }
.notice-dot { display: inline-flex; align-items: center; justify-content: center; min-width: 17px; height: 17px; padding: 0 5px; margin-left: 5px; border-radius: 9px; background: #e5484d; color: #fff; font-size: 10px; font-weight: 700; line-height: 1; }
.card, .list-group-item, .dropdown-menu, .modal-content, .offcanvas {
  background-color: #171c22;
  color: #e7edf3;
  border-color: #2a3038;
}
:root {
  --bs-card-bg: #171c22;
  --bs-card-color: #e7edf3;
  --bs-card-border-color: #2a3038;
  --bs-card-cap-bg: #141a20;
  --bs-card-cap-color: #e7edf3;
}
body .card > .card-header,
body .card > .card-footer {
  background-color: #141a20;
  color: #e7edf3;
  border-color: #2a3038;
}
body .alert-secondary {
  background-color: #1b2027;
  border-color: #343d48;
  color: #c2d0de;
}
.form-control, .form-select {
  background-color: #12171d;
  color: #e7edf3;
  border-color: #343d48;
}
.form-control:focus, .form-select:focus {
  background-color: #12171d;
  color: #ffffff;
  border-color: #4b8bd6;
  box-shadow: 0 0 0 0.18rem rgba(78, 168, 216, 0.18);
}
.form-control::placeholder { color: #7d8996; }
.table { --bs-table-bg: transparent; --bs-table-color: #e7edf3; --bs-table-border-color: #2a3038; }
.alert-danger { background-color: #2a1719; border-color: #6b2b2b; color: #ffb4b4; }
.alert-success { background-color: #12251a; border-color: #2e6542; color: #9de7b4; }
.alert-warning { background-color: #2a2413; border-color: #6d5a21; color: #f5d98a; }
.alert-info { background-color: #12232e; border-color: #2b566b; color: #a8e2ff; }
.badge.text-bg-light { background-color: #e9ecef !important; color: #111 !important; }

/* 统一操作按钮：派遣 / 运输 / 加速 / 降级 / 拆除 */
.action-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 28px;
  padding: 0.18rem 0.6rem;
  font-size: 0.78rem;
  font-weight: 600;
  line-height: 1.2;
  border-radius: 6px;
  white-space: nowrap;
}
.action-btn:disabled { opacity: 0.45; }
.action-btn.accel-mini {
  min-height: 20px;
  padding: 0 5px;
  font-size: 0.68rem;
  border-radius: 4px;
}

/* 全局按钮规范：所有页面同一高度、圆角、间距与字体 */
body .btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.3rem;
  min-height: 30px;
  padding: 0 0.75rem;
  border-radius: 7px;
  border-width: 1px;
  font-size: 0.8rem;
  font-weight: 600;
  line-height: 1;
  box-shadow: none;
  text-decoration: none;
}
body .btn-sm {
  min-height: 28px;
  padding: 0 0.65rem;
  border-radius: 6px;
  font-size: 0.75rem;
}
body .btn:focus-visible { outline: 2px solid #4e9ad0; outline-offset: 2px; }
body .btn:disabled, body .btn.disabled { opacity: 0.42; }
body .btn-primary {
  background: #1f5f8a;
  border-color: #3b8cbe;
  color: #f4fbff;
}
body .btn-primary:hover { background: #2875a6; border-color: #63b4df; color: #fff; }
body .btn-outline-primary, body .btn-outline-success, body .btn-outline-info,
body .btn-outline-warning, body .btn-outline-secondary, body .btn-outline-light {
  background: #1a232c;
  border-color: #3a4b5d;
  color: #dbe8f5;
}
body .btn-outline-primary:hover, body .btn-outline-success:hover, body .btn-outline-info:hover,
body .btn-outline-warning:hover, body .btn-outline-secondary:hover, body .btn-outline-light:hover {
  background: #243342;
  border-color: #6286a3;
  color: #ffffff;
}
body .btn-success, body .btn-info, body .btn-warning {
  background: #1f5f8a;
  border-color: #3b8cbe;
  color: #f4fbff;
}
body .btn-success:hover, body .btn-info:hover, body .btn-warning:hover {
  background: #2875a6;
  border-color: #63b4df;
  color: #fff;
}
body .btn-danger {
  background: #7f2f38;
  border-color: #b65a64;
  color: #fff1f2;
}
body .btn-danger:hover { background: #9a3a45; border-color: #d27a83; color: #fff; }
body .btn-outline-danger {
  background: #23191b;
  border-color: #7d3b42;
  color: #ffb6bd;
}
body .btn-outline-danger:hover { background: #3a2226; border-color: #c6646e; color: #fff; }

/* 统一页面标题栏：地图、野地、指挥部等全宽页面 */
.page-hero {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 10px 12px;
  margin-bottom: 12px;
  border: 1px solid #2a3038;
  border-radius: 10px;
  background: linear-gradient(90deg, #151c24 0%, #10151b 100%);
}
.page-hero-icon {
  width: 40px;
  height: 40px;
  flex: none;
  display: grid;
  place-items: center;
  border: 1px solid #34414e;
  border-radius: 9px;
  background: #0d1319;
}
.page-title {
  margin: 0;
  font-size: 1.06rem;
  font-weight: 700;
  line-height: 1.25;
  letter-spacing: .02em;
  color: #eef6ff;
}
.page-sub {
  margin-top: 2px;
  font-size: .73rem;
  line-height: 1.35;
  color: #98a9ba;
}
.page-hero-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 6px;
}
@media (max-width: 720px) {
  .page-hero { align-items: flex-start; flex-wrap: wrap; }
  .page-hero-actions { width: 100%; margin-left: 0; justify-content: flex-start; }
}


body .btn-close {
  filter: invert(1) grayscale(1) brightness(1.8);
  opacity: .7;
}
body .btn-close:hover { opacity: 1; }
</style>

<style>
.game-number { font-variant-numeric: tabular-nums; cursor: help; }
.game-number:hover { text-decoration: underline dotted currentColor; }
.choice-overlay { z-index: 1200; }
.choice-dialog { max-width: 480px; }
.choice-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(88px, 1fr));
  gap: 8px;
  margin-top: 10px;
}
.choice-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 96px;
  padding: 10px 6px;
  border: 1px solid #34414e;
  border-radius: 9px;
  background: #151c24;
  color: #dbe8f5;
  font-size: .8rem;
  font-weight: 600;
}
.choice-card:hover { border-color: #4e9ad0; background: #1b2835; }
.choice-card.selected {
  border-color: #67b7ff;
  background: #182b3d;
  box-shadow: 0 0 0 2px rgba(103, 183, 255, .2);
}
.choice-card span { line-height: 1.2; }
</style>
