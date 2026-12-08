import { defineStore } from 'pinia'

/** 登录态：JWT 无状态（23-技术选型） */
export const useAuthStore = defineStore('auth', {
  state: () => ({
    token: localStorage.getItem('ag_token') || '',
    playerId: Number(localStorage.getItem('ag_pid') || 0)
  }),
  actions: {
    setLogin(token: string, playerId: number) {
      this.token = token
      this.playerId = playerId
      localStorage.setItem('ag_token', token)
      localStorage.setItem('ag_pid', String(playerId))
    },
    logout() {
      this.token = ''
      this.playerId = 0
      localStorage.removeItem('ag_token')
      localStorage.removeItem('ag_pid')
    }
  }
})
