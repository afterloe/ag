import axios from 'axios'
import { useAuthStore } from '@/stores/auth'
import router from '@/router'

/**
 * 契约请求层（25-API设计规范）：
 * 统一响应 { code, message, data, serverTime, configVersion }；
 * 倒计时用 serverTime 校正，configVersion 变化触发前端数值缓存失效。
 */
export const http = axios.create({ baseURL: '/api', timeout: 10000 })

let lastConfigVersion = ''

http.interceptors.request.use((cfg) => {
  const auth = useAuthStore()
  if (auth.token) cfg.headers.Authorization = `Bearer ${auth.token}`
  return cfg
})

http.interceptors.response.use(
  (resp) => {
    const body = resp.data
    if (typeof body.code !== 'number') return body
    if (body.configVersion && lastConfigVersion && body.configVersion !== lastConfigVersion) {
      console.warn('[config] 数值版本变化', lastConfigVersion, '->', body.configVersion)
      // TODO: 清空 Pinia 中缓存的兵种/阵法数值
    }
    if (body.configVersion) lastConfigVersion = body.configVersion

    if (body.code === 0) return body.data
    if (body.code >= 4001 && body.code < 5000) {
      useAuthStore().logout()
      router.push('/login')
    }
    return Promise.reject(new Error(`${body.code}: ${body.message}`))
  },
  (err) => Promise.reject(err)
)
