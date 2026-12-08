import { defineConfig } from 'vite'

// 开发服务器：/api 代理到后端（docker 里用 API_TARGET=http://app:8080 npm run dev）
export default defineConfig({
  server: {
    port: 5174,
    host: true,
    proxy: {
      '/api': {
        target: process.env.API_TARGET || 'http://localhost:8080',
        changeOrigin: true
      }
    }
  }
})
