import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 26-前端设计：Vue3 + Vite + Bootstrap 文字版；数据层与渲染层严格分层
// 本地开发默认代理 localhost；仍用 Docker 时设置 VITE_API_TARGET=http://app:8080 即可。
const apiTarget = process.env.VITE_API_TARGET || 'http://localhost:8080'
const wsTarget = apiTarget.replace(/^http/, 'ws')

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) }
  },
  server: {
    port: 5173,
    proxy: {
      '/api': { target: apiTarget, changeOrigin: true },
      '/ws': { target: wsTarget, ws: true }
    }
  }
})
