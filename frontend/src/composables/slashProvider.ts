// Provider：`/`（固定项）＋ `>`（场景跳转）。
//
// 两种槽：
//   - **选择题**（二级补全）：`>` 场景节点 / `switch_mode` 模式 / `send` 指令库。
//     候选列表里挑一条 → 停在确认态，Enter 执行。
//   - **填空题**（文本槽）：`/scene` `/prune`。
//     选中命令后把 `/scene ` 写回输入框，光标留在后面；输入框里的提示栏提示
//     「场景名称」，Enter 提交 —— 属于这一层自己的 `onCommit`。
//
// 填空题的 `load` 返回空数组：不进候选列表，只显示提示栏。
// 文本槽的数据源在 `useCompletion` 里由 `prompt` / `validate` / `onCommit` 三个
// 可选字段驱动，不是本文件的事。

import { getSop } from '../api/flow'
import { suggestInstructions, type Instruction } from '../api/instructions'
import type { Candidate, CompletionLayer, CompletionProvider } from './useCompletion'

/** `/` 菜单项与 `>` 入口选中后的内部 kind。`route` 只由 `>` 产生。 */
export type SlashKind = 'route' | 'prune' | 'scene' | 'switch_mode' | 'send_command'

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
  /** 二级补全选出一个 `scene` 节点：只停到确认态，不立刻跳。 */
  onPickRoute: (stepId: string, label: string) => void
  /** 二级补全选出一条已存指令（`/send` 用）：停到确认态，不立刻发。 */
  onPickSend?: (content: string) => void
  /** 二级补全：给状态机提供 pushLayer */
  pushLayer: (layer: CompletionLayer, q?: string) => void
  /** 填空题：用户输入了参数并提交（Enter）。 */
  onCommitText?: (kind: 'scene' | 'prune', text: string) => void
  /** 填空题选中后要写回输入框的整行前缀（如 `/scene `） */
  setInput?: (text: string) => void
  /** `switch_mode`：候选选中一个模式（已有 id）。 */
  onCommitMode?: (modeId: string, label: string) => void
  /** `switch_mode`：手打模式名提交，按名字找 id。返回 id，找不到返回 null。 */
  onCommitModeByName?: (name: string) => string | null | Promise<string | null>
}

/** `label` 是英文名（匹配 + 主显示），中文名放 `sub` 做副标题。 */
const SLASH_ITEMS: SlashItem[] = [
  { kind: 'prune', label: 'prune', zh: '清理（本场景未标记的消息）', nodeType: 'prune' },
  { kind: 'scene', label: 'scene', zh: '场景分隔', nodeType: 'scene' },
  { kind: 'switch_mode', label: 'switch_mode', zh: '切换工作模式' },
  { kind: 'send_command', label: 'send_command', zh: '发送一条指令', nodeType: 'send_command' },
]

function toCandidate(s: SlashItem): Candidate {
  return { id: `slash:${s.kind}`, label: s.label, sub: s.zh, raw: s }
}

/** 该 SOP 里所有 `scene` 节点的二级补全层，供 `>` 使用。 */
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

/** `/send_command` 的二级候选：已存指令库。 */
function instructionLayer(deps: Deps): CompletionLayer {
  return {
    key: '指令',
    load: async (q: string) => {
      const list = await suggestInstructions(q, 50)
      return list.map((x: Instruction, i: number) => ({
        id: `${x.id ?? ''}:${x.content}:${i}`,
        label: x.content,
        note: x.note || undefined,
        tag: x.from_history ? '常用' : undefined,
        count: x.use_count,
        raw: x,
      }))
    },
    onPick(item) {
      const x = item.raw as Instruction
      deps.onPickSend?.(x.content)
      return true
    },
  }
}

/** 填空题：`/scene <标题>` / `/prune <标题>`。 */
function textLayer(deps: Deps, kind: 'scene' | 'prune', label: string, zh: string): CompletionLayer {
  return {
    key: zh,
    // 纯填空：不给 `load`，只显示提示栏
    prompt: `${label}：输入${zh}名称，Enter 确认`,
    validate: line => {
      const rest = line.slice(line.indexOf(' ') + 1).trim()
      return rest ? null : '名称不能为空'
    },
    commitHint: 'Enter 确认',
    onCommit: line => {
      const rest = line.slice(line.indexOf(' ') + 1).trim()
      if (!rest) return false
      deps.onCommitText?.(kind, rest)
      return true
    },
    onPick: () => true,
  }
}

/** 填空题 + 候选：`/switch_mode <模式名>`。候选同时显示，也可直接打完名字回车。 */
function modeLayer(deps: Deps): CompletionLayer {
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
          // 主显示模式名，副显示 id（只做区分，避免同名混淆）
          label: m.name || id,
          sub: id,
          value: id,
          raw: id,
        }))
    },
    prompt: 'switch_mode：选择或输入工作模式，Enter 确认',
    paramQuery: line => line.slice(line.indexOf(' ') + 1).trim(),
    validate: line => {
      const rest = line.slice(line.indexOf(' ') + 1).trim()
      return rest ? null : '模式名不能为空'
    },
    onPick(item) {
      // 候选选中：直接把模式名写回整行并提交
      const id = String(item.value ?? item.raw)
      const label = item.label ?? id
      deps.onCommitMode?.(id, label)
      return true
    },
    async onCommit(line) {
      // 手打模式名：按名字找 id，再走和候选选中一样的提交
      const rest = line.slice(line.indexOf(' ') + 1).trim()
      if (!rest) return false
      const id = await deps.onCommitModeByName?.(rest)
      if (!id) return false
      deps.onCommitMode?.(id, rest)
      return true
    },
  }
}

export function slashProvider(deps: Deps): CompletionProvider {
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
            // 填空题 + 候选：先压层（免得中间闪一次菜单候选），再写回整行
            deps.pushLayer(modeLayer(deps), '')
            deps.setInput?.(`/${s.label} `)
            return false
          }
          if (s.kind === 'send_command') {
            deps.pushLayer(instructionLayer(deps), '')
            return false
          }
          if (s.kind === 'scene' || s.kind === 'prune') {
            // 填空题：把命令名写回输入框，参数由用户在输入框里继续打
            deps.setInput?.(`/${s.label} `)
            deps.pushLayer(textLayer(deps, s.kind, s.label, s.zh), '')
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
