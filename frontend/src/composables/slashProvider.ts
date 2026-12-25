// Provider：`/`（固定项）。选中任何一项都只**进入固定项模式**（和工具模式
// 共用一条通路），不立刻执行 —— 「选」和「发」分开，发在 `ControlPanel` 里按 Enter。
//
//   - `switch_mode`     → 进二级补全选一个 mode，选中后停在确认态，Enter 才切
//   - `prune` / `scene` → 参数表单（只有标题字段），Enter 存节点
//
// `>`（`routeProvider`，见文件末尾）：跳过 `/` 菜单直接进「场景节点」二级补全，
// 选中后停在确认态，Enter 跳到该场景节点 —— 这条链路内部 kind 仍是 `route`。
//
// 二级补全用 `useCompletion.pushLayer` 实现，层是数据不是枚举。

import { getSop } from '../api/flow'
import type { Candidate, CompletionLayer, CompletionProvider } from './useCompletion'

/** `route` 不出现于 `/` 菜单，只作为 `>` 入口选中场景节点后的内部 kind。 */
export type SlashKind = 'route' | 'prune' | 'scene' | 'switch_mode'

export interface SlashItem {
  kind: SlashKind
  /** 英文名：匹配用它，也是候选的主显示 */
  label: string
  /** 中文名：只做副标题 */
  zh: string
  nodeType?: string
}

export interface Deps {
  sopName: () => string | null
  /** 选中一项：交给 `ControlPanel` 进模式（不执行）。 */
  onPickNode: (item: SlashItem) => void
  /** 二级补全选出一个工作模式：只停到确认态，不立刻切。 */
  onPickMode: (modeId: string, label: string) => void
  /** 二级补全选出一个 `scene` 节点：只停到确认态，不立刻跳。 */
  onPickRoute: (stepId: string, label: string) => void
  /** 二级补全：给状态机提供 pushLayer */
  pushLayer: (layer: CompletionLayer, q?: string) => void
}

/** `label` 是英文名（匹配 + 主显示），中文名放 `sub` 做副标题。 */
const SLASH_ITEMS: SlashItem[] = [
  { kind: 'prune', label: 'prune', zh: '清理（本场景未标记的消息）', nodeType: 'prune' },
  { kind: 'scene', label: 'scene', zh: '场景分隔', nodeType: 'scene' },
  { kind: 'switch_mode', label: 'switch_mode', zh: '切换工作模式' },
]

function toCandidate(s: SlashItem): Candidate {
  return { id: `slash:${s.kind}`, label: s.label, sub: s.zh, raw: s }
}

/** 通用：该 SOP 里所有 `scene` 节点的二级补全层，供 `>` 使用。 */
function sceneLayer(deps: Deps): CompletionLayer {
  return {
    key: '场景节点',
    load: async (q: string) => {
      const name = deps.sopName()
      if (!name) return []
      const sop = await getSop(name)
      const nodes = sop.spec?.nodes ?? []
      const kw = q.trim().toLowerCase()
      return nodes
        .filter(n => n.type === 'scene')
        .filter(n => !kw || (n.title ?? n.id).toLowerCase().includes(kw))
        .map(n => ({
          id: n.id,
          sub: n.id,
          label: n.title || '未命名节点',
          value: n.id,
          raw: n.id,
        }))
    },
    onPick(item) {
      deps.onPickRoute(String(item.value ?? item.raw), item.label ?? '')
      return true
    },
  }
}

export function slashProvider(deps: Deps): CompletionProvider {
  /** `switch_mode` 的二级候选：该 SOP 的 modes。 */
  function modeLayer(): CompletionLayer {
    return {
      key: '工作模式',
      load: async (q: string) => {
        const name = deps.sopName()
        if (!name) return []
        const sop = await getSop(name)
        const modes = (sop.spec?.modes ?? {}) as Record<string, { name?: string }>
        const kw = q.trim().toLowerCase()
        return Object.entries(modes)
          .filter(([id, m]) => !kw || (m.name ?? id).toLowerCase().includes(kw))
          .map(([id, m]) => ({
            id,
            sub: m.name || id,
            label: id,
            value: id,
            raw: id,
          }))
      },
      onPick(item) {
        deps.onPickMode(String(item.value ?? item.raw), item.sub ?? String(item.value ?? item.raw))
        return true
      },
    }
  }

  return {
    trigger: '/',
    layer(): CompletionLayer {
      return {
        key: '更多',
        load(q: string) {
          const kw = q.trim().toLowerCase()
          const list = kw
            ? SLASH_ITEMS.filter(s => s.label.toLowerCase().includes(kw))
            : SLASH_ITEMS
          return list.map(toCandidate)
        },
        onPick(item) {
          const s = item.raw as SlashItem
          if (s.kind === 'switch_mode') {
            // 选完先停在二级补全里挑 mode；mode 选中后也只进确认态
            deps.pushLayer(modeLayer(), '')
            return false
          }
          deps.onPickNode(s)
          return true
        },
      }
    },
  }
}

/** `>` 专用：直接进「场景节点」二级补全，选一个 scene 节点后停在确认态。 */
export function routeProvider(deps: Deps): CompletionProvider {
  return {
    trigger: '>',
    layer(): CompletionLayer {
      return sceneLayer(deps)
    },
  }
}
