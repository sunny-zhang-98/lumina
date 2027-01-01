<script setup lang="ts">
/**
 * 全局导航下拉 —— 原 GlobalNav 左栏的替代品。
 *
 * 钉在页面右上角的一个按钮，悬停展开浮层菜单：
 * 对话 / 模型设置 / 经验系统（4 个子页平铺）/ 主题切换。
 * 导航不占位（不挤内容宽度），页面更专注。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { useTheme } from '@/composables/useTheme'

const route = useRoute()
const { theme, toggle } = useTheme()

const open = ref(false)
const root = ref<HTMLElement | null>(null)

/** 经验系统子页（与旧版导航一致）。 */
const EXP_LINKS = [
  { to: '/experience/ideas', icon: 'idea', label: '灵感' },
  { to: '/experience/capitals', icon: 'capital', label: '资本' },
  { to: '/experience/goals', icon: 'target', label: '目标' },
  { to: '/experience/conclusions', icon: 'conclusion', label: '结论' },
] as const

/** 鼠标离开后延迟关闭：给从按钮移到浮层留一条通路，不闪。 */
let closeTimer: number | undefined
function onEnter(): void {
  window.clearTimeout(closeTimer)
  open.value = true
}
function onLeave(): void {
  window.clearTimeout(closeTimer)
  closeTimer = window.setTimeout(() => { open.value = false }, 120)
}

function onKey(e: KeyboardEvent): void {
  if (e.key === 'Escape') open.value = false
}

onMounted(() => {
  document.addEventListener('keydown', onKey)
})
onBeforeUnmount(() => {
  document.removeEventListener('keydown', onKey)
  window.clearTimeout(closeTimer)
})

// 路由变了就收起菜单（点条目后自动关）
watch(() => route.fullPath, () => { open.value = false })
</script>

<template>
  <div ref="root" class="nav-menu" @mouseenter="onEnter" @mouseleave="onLeave">
    <button
      type="button"
      class="nav-menu__btn"
      :class="{ active: open }"
      title="导航"
      :aria-expanded="open"
      @focus="onEnter"
    >
      <img class="nav-menu__logo" src="/logo.png" alt="Lumina" />
      <span class="nav-menu__brand">Lumina</span>
      <Icon name="expand" :size="12" class="nav-menu__caret" />
    </button>

    <div v-if="open" class="nav-menu__panel">
      <RouterLink to="/" class="nm-item" :class="{ active: route.path === '/' }" title="对话">
        <span class="nm-icon"><Icon name="chat" :size="18" /></span>
        <span class="nm-label">对话</span>
      </RouterLink>

      <RouterLink
        to="/settings/providers"
        class="nm-item"
        :class="{ active: route.path === '/settings/providers' }"
        title="模型设置"
      >
        <span class="nm-icon"><Icon name="settings" :size="18" /></span>
        <span class="nm-label">模型设置</span>
      </RouterLink>

      <div class="nm-group">
        <RouterLink
          to="/experience"
          class="nm-item"
          :class="{ active: route.path === '/experience' }"
          title="经验系统"
        >
          <span class="nm-icon"><Icon name="experience" :size="18" /></span>
          <span class="nm-label">经验系统</span>
        </RouterLink>
        <RouterLink
          v-for="l in EXP_LINKS"
          :key="l.to"
          :to="l.to"
          class="nm-item nm-sub"
          :class="{ active: route.path.startsWith(l.to) }"
          :title="l.label"
        >
          <span class="nm-icon"><Icon :name="l.icon" :size="16" /></span>
          <span class="nm-label">{{ l.label }}</span>
        </RouterLink>
      </div>

      <div class="nm-sep" />

      <button
        type="button"
        class="nm-item"
        :title="theme === 'dark' ? '切到浅色主题' : '切到深色主题'"
        @click="toggle"
      >
        <span class="nm-icon"><Icon :name="theme === 'dark' ? 'themeLight' : 'themeDark'" :size="18" /></span>
        <span class="nm-label">{{ theme === 'dark' ? '浅色' : '深色' }}</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.nav-menu {
  position: fixed;
  top: 12px;
  right: 16px;
  z-index: 400;
}
/* 按钮与浮层之间的空隙也归 .nav-menu，鼠标移过去不丢 hover */
.nav-menu__btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-full, 999px);
  background: var(--ds-panel-strong);
  backdrop-filter: var(--ds-glass-blur);
  color: var(--ds-text);
  font-family: inherit;
  font-size: 0.85rem;
  cursor: pointer;
  box-shadow: var(--ds-shadow-float);
  transition: color 0.15s, border-color 0.15s;
}
.nav-menu__btn:hover,
.nav-menu__btn.active {
  color: var(--ds-primary);
  border-color: var(--ds-primary-border-soft);
}
.nav-menu__logo {
  width: 20px;
  height: 20px;
  border-radius: var(--ds-r-sm);
  object-fit: contain;
}
.nav-menu__brand {
  font-weight: 600;
  color: var(--ds-text-strong);
  white-space: nowrap;
}
.nav-menu__caret {
  transition: transform 0.15s;
}
.nav-menu__btn.active .nav-menu__caret {
  transform: rotate(90deg);
}

.nav-menu__panel {
  position: absolute;
  top: 100%;
  right: 0;
  /* 用 padding 占住按钮到面板的间隙，而不是 margin：margin 处 hover 会断 */
  padding-top: 6px;
  background: transparent;
}
.nav-menu__panel::before {
  content: '';
  position: absolute;
  inset: 6px 0 0 0;
  background: var(--ds-panel-strong);
  backdrop-filter: var(--ds-glass-blur);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
}
.nav-menu__panel > * {
  position: relative;
}
.nav-menu__panel {
  min-width: 168px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 12px 6px 8px;
  background: transparent;
  border: none;
}

.nm-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border: none;
  border-radius: var(--ds-r-md);
  background: transparent;
  color: var(--ds-text);
  text-decoration: none;
  font-family: inherit;
  font-size: 0.87rem;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.12s, color 0.12s;
}
.nm-item:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}
.nm-item.active {
  background: var(--ds-primary-bg);
  color: var(--ds-primary);
  font-weight: 600;
}
.nm-sub {
  padding-left: 26px;
  font-size: 0.83rem;
  color: var(--ds-text-soft);
}
.nm-group {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.nm-icon {
  flex-shrink: 0;
  width: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.nm-sep {
  height: 1px;
  margin: 4px 2px;
  background: var(--ds-border);
}
</style>
