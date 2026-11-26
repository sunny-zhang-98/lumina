/**
 * 目标图的层级导航：当前停在哪一层、面包屑、进入子图 / 返回上层。
 *
 * 层级状态以 URL 的 `?parent=<id>` 为准（刷新、分享链接都能回到同一层），
 * 本 hook 负责「读 URL → 改 URL → 通知外部重新拉图」这一条闭环。
 */
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { ExpGoal } from '@/api/experience-graph'

/** 面包屑里超过这个段数就在中间折叠成 `…`。 */
const MAX_CRUMB_SEGMENTS = 4
/** 折叠占位项的 id（真实 id 都是正数，不会撞）。 */
const ELLIPSIS_ID = -1

export function useGoalLayer(onLayerChange: () => void | Promise<void>) {
  const route = useRoute()
  const router = useRouter()

  /** 当前所在层的父目标 id（null = 顶层）。 */
  const currentParentId = ref<number | null>(route.query.parent ? Number(route.query.parent) : null)
  /** 面包屑：从顶到当前层（末位 = 当前层本身）。由后端随图一起返回。 */
  const breadcrumb = ref<ExpGoal[]>([])
  /** 用户点开 `…` 展开全部段。 */
  const crumbsExpanded = ref(false)

  const visibleCrumbs = computed<ExpGoal[]>(() => {
    const all = breadcrumb.value
    if (crumbsExpanded.value || all.length <= MAX_CRUMB_SEGMENTS) return all
    const ellipsis = { id: ELLIPSIS_ID, title: '…' } as ExpGoal
    return [all[0]!, ellipsis, ...all.slice(-2)]
  })

  /** 切到某一层：`null` = 顶层。写 URL 后让外部重拉。 */
  async function goToLayer(parentId: number | null): Promise<void> {
    currentParentId.value = parentId
    const query = { ...route.query }
    if (parentId === null) delete query.parent
    else query.parent = String(parentId)
    await router.replace({ query })
    await onLayerChange()
  }

  /** 进入某目标的子图。 */
  function enterSubgraph(goalId: number): Promise<void> {
    return goToLayer(goalId)
  }

  /** 返回上一层（顶层时无操作）。 */
  function goUp(): Promise<void> {
    if (currentParentId.value === null) return Promise.resolve()
    // 面包屑末位是当前层，倒数第二位才是它的父；再往前就是顶层
    const chain = breadcrumb.value
    return goToLayer(chain.length > 1 ? chain[chain.length - 2]!.id : null)
  }

  /** 点面包屑的某一段；`…` 则展开全部。 */
  function clickCrumb(goal: ExpGoal): Promise<void> | void {
    if (goal.id === ELLIPSIS_ID) {
      crumbsExpanded.value = true
      return
    }
    return goToLayer(goal.id)
  }

  // 浏览器前进 / 后退改了 URL 时，把层状态跟回来（否则图停在旧层，与地址不符）
  watch(
    () => route.query.parent,
    (p) => {
      const id = p ? Number(p) : null
      if (id === currentParentId.value) return
      currentParentId.value = id
      void onLayerChange()
    },
  )

  return {
    currentParentId,
    breadcrumb,
    visibleCrumbs,
    goToLayer,
    goUp,
    enterSubgraph,
    clickCrumb,
  }
}
