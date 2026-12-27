// Provider：`/`（固定项）＋ `>`（场景跳转）。
//
// 只剩两种：
//   - `/send_command`：选中一条已存指令，确认后发送。
//   - `>`：列出 SOP 的 scene，选中后进入确认态，Enter 跳场景。

import { listScenes } from '@/api/sop'
import { suggestInstructions, type Instruction } from '../api/instructions'
import type { CompletionLayer, CompletionProvider } from './useCompletion'

/** `/` 菜单项与 `>` 入口选中后的内部 kind。 */
export type SlashKind = 'send_command' | 'enter_scene'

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
  /** `>` 选中一个 scene：停在确认态，Enter 才跳。 */
  onPickScene: (sceneName: string, label: string) => void
  /** `/send_command` 选中一条已存指令：停到确认态，不立刻发。 */
  onPickSend?: (content: string) => void
  /** 给状态机提供 pushLayer */
  pushLayer: (layer: CompletionLayer, q?: string) => void
}

const SLASH_ITEMS: SlashItem[] = [
  { kind: 'send_command', label: 'send_command', zh: '发送一条指令', nodeType: 'send_command' },
]

function toCandidate(s: SlashItem): { id: string; label: string; sub: string; raw: SlashItem } {
  return { id: `slash:${s.kind}`, label: s.label, sub: s.zh, raw: s }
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

/** `>` 专用：列出 SOP 的 scene，选一个后停在确认态。
 *  手打一个不存在的 scene 名 + Enter：新建空 scene 并进入。 */
function sceneLayer(deps: Deps): CompletionLayer {
  // 最近一次 load 拿到的 scene 名集合：prompt 用它判断「新建还是进入」。
  const known = new Set<string>()
  return {
    key: '情景模式',
    load: async (q: string) => {
      const name = deps.sopName()
      if (!name) return []
      const scenes = await listScenes(name)
      known.clear()
      for (const s of scenes) known.add(s.name)
      const kw = q.trim().toLowerCase()
      return scenes
        .filter(s => !kw || (s.title ?? s.name).toLowerCase().includes(kw))
        .map(s => ({
          id: s.name,
          label: s.title || s.name,
          sub: s.name,
          value: s.name,
          raw: s.name,
        }))
    },
    onPick(item) {
      const name = String(item.value ?? item.raw)
      const label = item.label ?? name
      deps.onPickScene(name, label)
      return true
    },
    // 提示栏：输入的名字是否已存在 → 「Enter 进入」/「Enter 新建场景 xxx」。
    prompt(line: string) {
      const name = line.slice(1).trim()
      if (!name) return '输入场景名，Enter 进入；不存在则新建'
      return known.has(name)
        ? `Enter 进入场景 ${name}`
        : `没有这个场景，Enter 新建并进入 ${name}`
    },
    // 手打名字 + Enter：严格匹配（scene 名全等）→ 进；不存在 → 新建空 scene 再进。
    validate(line: string) {
      const name = line.slice(1).trim()
      if (!name) return '请输入场景名'
      return null
    },
    async onCommit(line: string) {
      const name = line.slice(1).trim()
      if (!name) return false
      deps.onPickScene(name, name)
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
          if (s.kind === 'send_command') {
            deps.pushLayer(instructionLayer(deps), '')
            return false
          }
          deps.onPickNode(s)
          return true
        },
      }
    },
  }
}

/** `>` 专用：直接进「scene」二级补全。 */
export function sceneProvider(deps: Deps): CompletionProvider {
  return {
    trigger: '>',
    layer(): CompletionLayer {
      return sceneLayer(deps)
    },
  }
}
