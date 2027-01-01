// 命令：`/`（更多）＋ 场景栈三条：`>`（替换栈顶）/ `>>`（压入）/ `>|`（重置）。
//
// 前缀长度和语义都归命令自己 —— 状态机只做「最长前缀匹配」，
// 不认识 `>`、`>>` 的区别，也不做任何特判。

import { listScenes } from '@/api/sop'
import SceneCandidate from '@/components/input/SceneCandidate.vue'
import { suggestInstructions, type Instruction } from '../api/instructions'
import type { Candidate, CompletionLayer, InputCommand } from './useCompletion'

/** `/` 菜单项与场景命令的内部 kind。 */
export type SlashKind = 'send_command' | 'enter_scene' | 'help'

export interface SlashItem {
  kind: SlashKind
  /** 英文名：匹配用它，也是候选的主显示 */
  label: string
  /** 中文名：只做副标题 */
  zh: string
  nodeType?: string
}

/** 场景栈操作。`>` replace / `>>` push / `>|` reset。 */
export type SceneOp = 'push' | 'replace' | 'reset'

export interface Deps {
  sopName: () => string | null
  /** 场景栈（底 → 顶），栈顶 = 当前场景。`<<` 用它判断能不能弹。 */
  sceneStack: () => string[]
  /** 选中 `/` 里的固定项：交给 `ControlPanel` 进模式（不执行）。 */
  onPickNode: (item: SlashItem) => void
  /** 选中一个场景 + 栈操作种类：停在确认态，Enter 才跳。 */
  onPickScene: (op: SceneOp, sceneName: string, label: string) => void
  /** `<<`：直接弹出栈顶（一次 Enter 就完成，不需要选场景）。 */
  onPopScene: () => void
  /** `/send_command` 选中一条已存指令：停到确认态，不立刻发。 */
  onPickSend?: (content: string) => void
  /** 给状态机提供 pushLayer */
  pushLayer: (layer: CompletionLayer, q?: string) => void
  /** 已注册的全部补全命令（`/help` 列菜单用）。 */
  allCommands: () => { prefix: string; zh?: string }[]
  /** 把整行写回输入框（`/help` 选中后回填该前缀）。 */
  setInput: (text: string) => void
}

const SLASH_ITEMS: SlashItem[] = [
  { kind: 'send_command', label: 'send_command', zh: '发送一条指令', nodeType: 'send_command' },
  { kind: 'help', label: 'help', zh: '所有输入命令' },
]

function toCandidate(s: SlashItem): { id: string; label: string; sub: string; raw: SlashItem } {
  return { id: `slash:${s.kind}`, label: s.label, sub: s.zh, raw: s }
}

/** `/send_command` 的二级候选：已存指令库。 */
function instructionLayer(deps: Deps): CompletionLayer {
  return {
    key: '指令',
    load: async (args: string) => {
      const list = await suggestInstructions(args, 50)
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

const SCENE_VERB: Record<SceneOp, string> = {
  replace: '替换栈顶',
  push: '压入栈',
  reset: '重置栈并进入',
}

/**
 * 场景槽：列 SOP 的所有 scene。三条场景命令共用它，`op` 在闭包里。
 *
 * 只认已存在的场景名：手打一个不存在的名字会被 `validate` 拦住。
 */
function sceneLayer(deps: Deps, op: SceneOp): CompletionLayer {
  // 最近一次 load 拿到的 scene 名集合：prompt / validate 用它判存在性。
  const known = new Set<string>()
  const verb = SCENE_VERB[op]
  return {
    key: verb,
    load: async (args: string) => {
      const name = deps.sopName()
      if (!name) return []
      const scenes = await listScenes(name)
      known.clear()
      for (const s of scenes) known.add(s.name)
      const kw = args.trim().toLowerCase()
      // `inherit_only` 的场景只能被 `extends` 继承，不进入栈候选。
      return scenes
        .filter(s => !s.inherit_only)
        .filter(s => !kw || s.name.toLowerCase().includes(kw) || (s.title ?? '').toLowerCase().includes(kw))
        .map(s => ({
          id: s.name,
          label: s.name,
          // 流链交给 `SceneCandidate` 自己排版（多行 / 配色）。
          render: SceneCandidate,
          renderProps: { title: s.title || s.name, name: s.name, chain: s.chain },
          value: s.name,
          raw: s.name,
        }))
    },
    onPick(item) {
      const name = String(item.value ?? item.raw)
      deps.onPickScene(op, name, item.label ?? name)
      return true
    },
    prompt(args: string) {
      const n = args.trim()
      if (!n) return `输入场景名，Enter ${verb}`
      return known.has(n) ? `Enter ${verb} ${n}` : `没有这个场景：${n}`
    },
    validate(args: string) {
      const n = args.trim()
      if (!n) return '请输入场景名'
      if (!known.has(n)) return `没有这个场景：${n}`
      return null
    },
    async onCommit(args: string) {
      const n = args.trim()
      if (!n || !known.has(n)) return false
      deps.onPickScene(op, n, n)
      return true
    },
  }
}

/** `/`：更多。 */
export function slashCommand(deps: Deps): InputCommand {
  return {
    prefix: '/',
    zh: '更多',
    layer(): CompletionLayer {
      return {
        key: '更多',
        load(args: string) {
          const kw = args.trim().toLowerCase()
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
          if (s.kind === 'help') {
            deps.pushLayer(helpLayer(deps), '')
            return false
          }
          deps.onPickNode(s)
          return true
        },
      }
    },
  }
}

/** 场景栈四条命令：`>` replace / `>>` push / `>|` reset / `<<` pop。 */
export function sceneCommands(deps: Deps): InputCommand[] {
  return (['replace', 'push', 'reset'] as SceneOp[]).map(op => ({
    prefix: op === 'push' ? '>>' : op === 'reset' ? '>|' : '>',
    zh: SCENE_VERB[op],
    layer: (): CompletionLayer => sceneLayer(deps, op),
  }))
}

/**
 * `<<`：弹出栈顶，回到上一层。
 *
 * 不需要选场景 —— 目标就是栈里下一层。所以它是**纯动作槽**：没有候选、
 * 没有 `load`（面板不弹列表，只显示提示栏），Enter 直接执行。
 * 栈只剩一层时 `validate` 拦住，提示已到栈底。
 */
export function popCommand(deps: Deps): InputCommand {
  const depth = (): number => deps.sceneStack().length
  return {
    prefix: '<<',
    zh: '弹出场景',
    layer(): CompletionLayer {
      return {
        key: '弹出场景',
        prompt: () => {
          const st = deps.sceneStack()
          if (st.length <= 1) return '已在栈底，没有可弹出的场景'
          return `Enter 弹出 ${st[st.length - 1]}，回到 ${st[st.length - 2]}`
        },
        validate: () => (depth() <= 1 ? '已在栈底' : null),
        async onCommit() {
          if (depth() <= 1) return false
          deps.onPopScene()
          return true
        },
      }
    },
  }
}

/**
 * `/help` 的帮助槽：把已注册的全部命令列出来（`prefix` + `zh`），
 * 选中一条就把那个前缀写回输入框 —— 输入框内容一变，状态机自然切到该前缀。
 */
function helpLayer(deps: Deps): CompletionLayer {
  return {
    key: '帮助',
    load() {
      return deps
        .allCommands()
        // `/help` 自己不列，避免在帮助里看到「帮助」
        .filter(c => c.prefix !== '/help')
        .map(c => ({
          id: `help:${c.prefix}`,
          label: c.prefix,
          sub: c.zh,
          raw: c.prefix,
        }))
    },
    onPick(item) {
      deps.setInput(String(item.label))
      return true
    },
    prompt: '选择一条命令，Enter 写入输入框',
  }
}

/**
 * `/help`：所有输入命令的入口。
 *
 * 前缀写成字面量 `"/help"`，和 `/` 是两条命令（最长前缀优先，`/h…` 会命中
 * 这条；打 `/` 但后面不是 `help` 的仍然走 `/` 菜单）。
 */
export function helpCommand(deps: Deps): InputCommand {
  return {
    prefix: '/help',
    zh: '所有输入命令',
    layer: () => helpLayer(deps),
  }
}
