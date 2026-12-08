/**
 * 全局组件的类型声明 —— 只给 vue-tsc 看，运行时由 main.ts 的 app.component() 注册。
 *
 * 目前只有一个：Icon（图标出口，见 src/components/Icon.vue）。
 * 新增全局组件时，这里必须同步加一行，否则模板里用会报「找不到属性」。
 */
import type Icon from './components/Icon.vue'

declare module 'vue' {
  interface GlobalComponents {
    Icon: typeof Icon
  }
}

export {}
