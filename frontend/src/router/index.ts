import { createRouter, createWebHistory } from 'vue-router'
import ChatView from '../views/ChatView.vue'
import ExperienceLayout from '../views/experience/ExperienceLayout.vue'
import HomeView from '../views/experience/HomeView.vue'
import ConclusionsListView from '../views/experience/ConclusionsListView.vue'
import ConclusionDetailView from '../views/experience/ConclusionDetailView.vue'
import IdeasView from '../views/experience/IdeasView.vue'
import GoalsGraphView from '../views/experience/GoalsGraphView.vue'
import CapitalsView from '../views/experience/CapitalsView.vue'
import InstructionsView from '../views/InstructionsView.vue'
import LuaToolsView from '../views/LuaToolsView.vue'
import ProvidersView from '../views/ProvidersView.vue'
import ScenesView from '../views/ScenesView.vue'
import PacksView from '../views/PacksView.vue'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    {
      path: '/',
      name: 'chat',
      component: ChatView,
    },
    {
      path: '/instructions',
      name: 'instructions',
      component: InstructionsView,
    },
    {
      path: '/lua-tools',
      name: 'lua-tools',
      component: LuaToolsView,
    },
    {
      path: '/scenes',
      name: 'scenes',
      component: ScenesView,
    },
    {
      path: '/packs',
      name: 'packs',
      component: PacksView,
    },
    {
      path: '/settings/providers',
      name: 'settings-providers',
      component: ProvidersView,
    },
    {
      // 经验系统是一组独立页面，共用一个带导航栏的布局壳
      path: '/experience',
      component: ExperienceLayout,
      children: [
        { path: '', name: 'experience-home', component: HomeView },
        { path: 'ideas', name: 'experience-ideas', component: IdeasView },
        { path: 'capitals', name: 'experience-capitals', component: CapitalsView },
        { path: 'goals', name: 'experience-goals', component: GoalsGraphView },
        { path: 'conclusions', name: 'experience-conclusions', component: ConclusionsListView },
        { path: 'conclusions/:id', name: 'experience-conclusion-detail', component: ConclusionDetailView },
      ],
    },
  ],
})

/**
 * 路由 query 记忆：切换导航 / 刷新后回来时，把上次的 query 补回。
 *
 * - sessionStorage 持久化（刷新保留，关标签页清空）
 * - 仅当导航目标「没有 query」时补回，显式带 query 的导航以用户为准
 */
const QUERY_MEMO_KEY = 'ds-route-query-memo'

function readMemo(): Record<string, Record<string, string | string[]>> {
  try {
    const raw = sessionStorage.getItem(QUERY_MEMO_KEY)
    return raw ? JSON.parse(raw) : {}
  } catch {
    return {}
  }
}

const queryMemo = readMemo()

function persistMemo(): void {
  try {
    sessionStorage.setItem(QUERY_MEMO_KEY, JSON.stringify(queryMemo))
  } catch {
    /* 存不下就算了，内存里还有 */
  }
}

router.beforeEach((to) => {
  if (Object.keys(to.query).length > 0) return true
  const saved = queryMemo[to.path]
  if (!saved) return true
  return { path: to.path, query: { ...saved }, hash: to.hash, replace: true }
})

router.afterEach((to) => {
  const q: Record<string, string | string[]> = {}
  for (const [k, v] of Object.entries(to.query)) {
    if (v == null) continue
    q[k] = Array.isArray(v) ? (v.filter(Boolean) as string[]) : v
  }
  if (Object.keys(q).length > 0) {
    queryMemo[to.path] = q
    persistMemo()
  }
})

export default router
