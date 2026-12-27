<script setup lang="ts">
/**
 * 全局左侧导航 —— 常驻在 App.vue 上，对话页与经验系统共用。
 *
 * 第一列：系统切换（对话 / 经验系统），经验子页平铺展开。
 * 底部：主题切换。
 * 可折叠成窄条（只留图标），状态记在 localStorage。
 *
 * 注意：经验系统是「一组页面」，不是嵌套菜单——子页直接平铺，不分折叠。
 */
import { ref } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { useTheme } from '@/composables/useTheme'

const route = useRoute()
const { theme, toggle } = useTheme()

const COLLAPSE_KEY = 'ds-nav-collapsed'
const collapsed = ref(localStorage.getItem(COLLAPSE_KEY) === '1')

function toggleCollapse(): void {
  collapsed.value = !collapsed.value
  localStorage.setItem(COLLAPSE_KEY, collapsed.value ? '1' : '0')
}

/** 经验系统子页（与旧版顶部导航一致）。 */
const EXP_LINKS = [
  { to: '/experience/ideas', icon: 'idea', label: '灵感' },
  { to: '/experience/capitals', icon: 'capital', label: '资本' },
  { to: '/experience/goals', icon: 'target', label: '目标' },
  { to: '/experience/conclusions', icon: 'conclusion', label: '结论' },
] as const

</script>

<template>
  <aside class="g-nav" :class="{ collapsed }">
    <!-- 顶部：品牌 + 折叠开关 -->
    <div class="g-nav-head">
      <img class="g-logo" src="/logo.png" alt="Lumina" />
      <span v-if="!collapsed" class="g-brand">Lumina</span>
      <button class="g-nav-toggle" :title="collapsed ? '展开导航' : '折叠导航'" @click="toggleCollapse">
        <Icon :name="collapsed ? 'expand' : 'collapse'" :size="12" />
      </button>
    </div>

    <!-- 对话 -->
    <RouterLink to="/" class="g-item" :class="{ active: route.path === '/' }" title="对话">
      <span class="g-icon"><Icon name="chat" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">对话</span>
    </RouterLink>

    <!-- 指令库管理 -->
    <RouterLink to="/instructions" class="g-item" :class="{ active: route.path === '/instructions' }" title="指令库">
      <span class="g-icon"><Icon name="instructions" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">指令库</span>
    </RouterLink>

    <!-- 组合工具管理 -->
    <RouterLink to="/lua-tools" class="g-item" :class="{ active: route.path === '/lua-tools' }" title="组合工具">
      <span class="g-icon"><Icon name="tools" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">组合工具</span>
    </RouterLink>

    <!-- 情景模式（v2 scene） -->
    <RouterLink to="/scenes" class="g-item" :class="{ active: route.path === '/scenes' }" title="情景模式">
      <span class="g-icon"><Icon name="experience" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">情景模式</span>
    </RouterLink>

    <!-- 包（v2 pack） -->
    <RouterLink to="/packs" class="g-item" :class="{ active: route.path === '/packs' }" title="包">
      <span class="g-icon"><Icon name="tools" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">包</span>
    </RouterLink>

    <!-- 模型设置 -->
    <RouterLink
      to="/settings/providers"
      class="g-item"
      :class="{ active: route.path === '/settings/providers' }"
      title="模型设置"
    >
      <span class="g-icon"><Icon name="settings" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">模型设置</span>
    </RouterLink>

    <!-- 经验系统（分组标题 + 子页平铺） -->
    <div class="g-group">
      <RouterLink
        to="/experience"
        class="g-item"
        :class="{ active: route.path === '/experience' }"
        title="经验系统"
      >
        <span class="g-icon"><Icon name="experience" :size="18" /></span>
        <span v-if="!collapsed" class="g-label">经验系统</span>
      </RouterLink>

      <RouterLink
        v-for="l in EXP_LINKS"
        :key="l.to"
        :to="l.to"
        class="g-item g-sub"
        :class="{ active: route.path.startsWith(l.to) }"
        :title="l.label"
      >
        <span class="g-icon"><Icon :name="l.icon" :size="16" /></span>
        <span v-if="!collapsed" class="g-label">{{ l.label }}</span>
      </RouterLink>
    </div>

    <!-- 底部：主题切换 -->
    <button class="g-theme" :title="theme === 'dark' ? '切到浅色主题' : '切到深色主题'" @click="toggle">
      <span class="g-icon"><Icon :name="theme === 'dark' ? 'themeLight' : 'themeDark'" :size="18" /></span>
      <span v-if="!collapsed" class="g-label">{{ theme === 'dark' ? '浅色' : '深色' }}</span>
    </button>
  </aside>
</template>

<style scoped>
.g-nav {
  width: 176px;
  flex-shrink: 0;
  height: 100vh;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 8px;
  background: var(--ds-panel-strong);
  backdrop-filter: var(--ds-glass-blur);
  border-right: 1px solid var(--ds-border);
  overflow-y: auto;
  transition: width 0.18s ease;
}
.g-nav.collapsed {
  width: 52px;
  padding: 10px 6px;
}

/* 顶部品牌行 */
.g-nav-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  padding: 0 2px;
}
.g-nav.collapsed .g-nav-head {
  flex-direction: column;
  gap: 6px;
  padding: 0;
}
.g-logo {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border-radius: var(--ds-r-sm);
  object-fit: contain;
}
.g-brand {
  font-size: 0.95rem;
  font-weight: 600;
  color: var(--ds-text-strong);
  letter-spacing: 0.02em;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 折叠开关 */
.g-nav-toggle {
  margin-left: auto;
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text-soft);
  cursor: pointer;
  line-height: 1;
  padding: 0;
}
.g-nav.collapsed .g-nav-toggle {
  margin-left: 0;
}
.g-nav-toggle:hover {
  color: var(--ds-primary);
  border-color: var(--ds-primary-border-soft);
}

/* 条目 */
.g-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border-radius: var(--ds-r-md);
  color: var(--ds-text);
  text-decoration: none;
  font-size: 0.87rem;
  white-space: nowrap;
  transition: background 0.12s, color 0.12s;
}
.g-item:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}
.g-item.active {
  background: var(--ds-primary-bg);
  color: var(--ds-primary);
  font-weight: 600;
}

/* 子项：缩进，字略小，弱一档 */
.g-sub {
  padding-left: 26px;
  font-size: 0.83rem;
  color: var(--ds-text-soft);
}
.g-nav.collapsed .g-sub {
  padding-left: 10px;
}

.g-group {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 4px;
}

.g-icon {
  flex-shrink: 0;
  width: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.g-label {
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 主题按钮：贴底 */
.g-theme {
  margin-top: auto;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-surface);
  color: var(--ds-text-soft);
  cursor: pointer;
  font-size: 0.83rem;
  white-space: nowrap;
}
.g-theme:hover {
  color: var(--ds-primary);
  border-color: var(--ds-primary-border-soft);
}
</style>
