import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import router from './router'
// Element Plus 全量样式。按需引入（unplugin-vue-components）只带模板里出现的
// 组件，命令式 API（ElMessageBox / ElMessage）没有标签可挂，样式会漏 —— 引全量最省心。
import 'element-plus/dist/index.css'

const app = createApp(App)
app.use(createPinia())
app.use(router)
app.mount('#app')
