import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import router from './router'
// Element Plus 全量样式。按需引入（unplugin-vue-components）只带模板里出现的
// 组件，命令式 API（ElMessageBox / ElMessage）没有标签可挂，样式会漏 —— 引全量最省心。
import 'element-plus/dist/index.css'
// 主题映射必须排在 EL 之后：两边都是 :root 下的 --el-color-primary，
// 只有先后顺序能决定谁赢。写在 App.vue 的 <style> 里会晚于本文件、
// 被 Vite 的注入时机打乱，这里显式紧跟 EL 样式。
import './assets/element-overrides.css'
import Icon from './components/Icon.vue'

const app = createApp(App)
// 全局注册图标出口，模板里直接 <Icon name="close" />，不用每个文件 import。
// 类型声明见 src/global-components.d.ts（否则 vue-tsc 认不出模板里的 Icon）。
app.component('Icon', Icon)
app.use(createPinia())
app.use(router)
app.mount('#app')
