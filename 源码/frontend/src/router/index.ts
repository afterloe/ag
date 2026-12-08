import { createRouter, createWebHistory } from 'vue-router'
import { useAuthStore } from '@/stores/auth'
import LoginView from '@/views/LoginView.vue'
import CityView from '@/views/CityView.vue'
import MapView from '@/views/MapView.vue'
import TroopView from '@/views/TroopView.vue'
import ReportView from '@/views/ReportView.vue'

// 页面清单（26-前端设计）：登录 / 世界地图 / 城市内政 / 部队与出征 / 战报中心
const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', component: LoginView },
    { path: '/', redirect: '/city' },
    { path: '/city', component: CityView, meta: { auth: true } },
    { path: '/recruit', component: () => import('@/views/RecruitView.vue'), meta: { auth: true } },
    { path: '/tech', component: () => import('@/views/TechView.vue'), meta: { auth: true } },
    { path: '/map', component: MapView, meta: { auth: true } },
    { path: '/wildlands', component: () => import('@/views/WildlandView.vue'), meta: { auth: true } },
    { path: '/troops', component: TroopView, meta: { auth: true } },
    { path: '/reports', component: ReportView, meta: { auth: true } },
    { path: '/leaderboard', component: () => import('@/views/LeaderboardView.vue'), meta: { auth: true } },
    { path: '/activities', component: () => import('@/views/ActivitiesView.vue'), meta: { auth: true } },
    { path: '/notices', component: () => import('@/views/NoticesView.vue'), meta: { auth: true } },
    { path: '/signin', redirect: '/activities' }
  ]
})

router.beforeEach((to) => {
  const auth = useAuthStore()
  if (to.meta.auth && !auth.token) return '/login'
})

export default router
