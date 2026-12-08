import { createApp } from 'vue'
import { createPinia } from 'pinia'
import 'bootstrap/dist/css/bootstrap.min.css'
import App from './App.vue'
import router from './router'

// 26-前端设计：Pinia 状态管理 + Vue Router；数值全部读服务端 configVersion
createApp(App).use(createPinia()).use(router).mount('#app')
