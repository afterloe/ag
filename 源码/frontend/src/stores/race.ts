import { defineStore } from 'pinia'
import { raceApi, type RaceInfo, type RaceView } from '@/api/game'

/** 账号级种族：顶栏、强制选择弹窗、换族令共用同一份状态。 */
export const useRaceStore = defineStore('race', {
  state: () => ({
    view: null as RaceView | null,
    error: ''
  }),
  getters: {
    selected: (s): RaceInfo | null => s.view?.races.find(r => r.id === s.view?.selectedId) ?? null,
    needChoice: (s): boolean => s.view?.needChoice ?? false
  },
  actions: {
    async load() {
      try {
        this.view = await raceApi.view()
        this.error = ''
      } catch (e: any) {
        this.view = null
        this.error = e?.message ?? '种族加载失败'
      }
    },
    async choose(raceId: number) {
      this.view = await raceApi.choose(raceId)
      this.error = ''
      return this.view
    }
  }
})
