import { defineStore } from 'pinia'
import { cityApi, type CityListItem } from '@/api/game'

/**
 * 26-前端设计状态清单：
 * currentCityContext（切城换上下文，12.5）/ reportFeed 等。
 */
export const useCityStore = defineStore('city', {
  state: () => ({
    cities: [] as CityListItem[],
    currentCityId: Number(localStorage.getItem('ag_city') || 0),
    reportFeed: [] as { id: number; type: string; time: number }[]
  }),
  getters: {
    currentCity(state): CityListItem | undefined {
      return state.cities.find((c) => c.id === state.currentCityId) ?? state.cities[0]
    }
  },
  actions: {
    async refresh() {
      this.cities = await cityApi.list()
      // localStorage 里的城市可能已被删除或属于旧账号：失效时立即切到第一座城。
      const valid = this.cities.some((c) => c.id === this.currentCityId)
      if ((!valid || !this.currentCityId) && this.cities.length) this.switchCity(this.cities[0].id)
    },
    switchCity(id: number) {
      this.currentCityId = id
      localStorage.setItem('ag_city', String(id))
    },
    pushReport(item: { id: number; type: string; time: number }) {
      this.reportFeed.unshift(item)
      if (this.reportFeed.length > 50) this.reportFeed.pop()
    }
  }
})
