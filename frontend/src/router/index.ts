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

export default router
