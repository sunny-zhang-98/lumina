<script setup lang="ts">
/**
 * 经验系统布局壳 —— 导航已提升到全局左栏（GlobalNav），
 * 这里只剩内容区 + 底部导出链接。
 *
 * 子页面通过 `<router-view>` 注入 `.main`。样式直接在 `experience.css`
 * 里（原版逐字复制），非 scoped，随本组件挂载/卸载自动生效/移除。
 */
import { RouterView } from 'vue-router'
</script>

<template>
  <div class="exp-app-root">
    <main class="main">
      <RouterView />
    </main>
  </div>
</template>

<style>
@import '@/assets/experience.css';

/* 经验页面的根：把原版为 <body> 写的背景/字体落到这一层，
   这样全局 body 不受影响，切回聊天页也干净。
   导航已移至全局左栏，这里只负责内容区撑满。 */
.exp-app-root {
  min-height: 100%;
  position: relative;
  z-index: 1;
  color: var(--ds-text-strong);
  font-family: var(--ds-font-sans);
  line-height: 1.6;
  display: flex;
  flex-direction: column;
}

/* 原版 `.main` 是 flex:1 撑开，让 footer 贴底 —— 这里根也设了 flex 列 */
.exp-app-root .main {
  flex: 1;
}
</style>
