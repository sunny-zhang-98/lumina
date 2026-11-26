/**
 * 本地大模型调用（LM Studio，OpenAI 兼容接口）
 * 浏览器直连需要 LM Studio 开启 CORS。
 */
const BASE = 'http://127.0.0.1:1234/v1'

import { toolRead, toolEdit, toolWrite, toolGrep } from './workspace'

let cachedModel = ''

/** 取 LM Studio 里 loaded 的第一个模型 */
export async function getModel(): Promise<string> {
  if (cachedModel) return cachedModel
  const r = await fetch(`${BASE}/models`)
  const j = await r.json()
  cachedModel = j?.data?.[0]?.id ?? 'local-model'
  return cachedModel
}

export interface AskOpts {
  system?: string
  /** 温度，默认 0.7 */
  temperature?: number
  /** 最大输出 token */
  maxTokens?: number
  /** 工具名列表，如 ['read','edit'] */
  tools?: string[]
  /** 工具调用最多轮次，默认 5 */
  maxTurns?: number
  /** 历史消息（user/assistant 交替），超出条数自动截尾 */
  history?: { role: 'user' | 'assistant'; content: string }[]
  /** 每次工具调用完成后的回调，用来在界面上展示 */
  onTool?: (name: string, args: any, result: string) => void
}

/** 工具定义（OpenAI 格式） */
export const TOOL_DEFS: Record<string, unknown> = {
  read: {
    type: 'function',
    function: {
      name: 'read',
      description: '读内容编辑区的若干行',
      parameters: {
        type: 'object',
        properties: {
          start: { type: 'number', description: '起始行，1-based' },
          end: { type: 'number', description: '结束行，含' },
        },
        required: ['start', 'end'],
      },
    },
  },
  edit: {
    type: 'function',
    function: {
      name: 'edit',
      description: '把内容编辑区里唯一出现的 old 替换成 new',
      parameters: {
        type: 'object',
        properties: {
          old: { type: 'string', description: '原文片段，必须唯一' },
          new: { type: 'string', description: '替换成的内容' },
        },
        required: ['old', 'new'],
      },
    },
  },
  write: {
    type: 'function',
    function: {
      name: 'write',
      description: '写入内容到内容编辑区，如果编辑区有内容会失败',
      parameters: {
        type: 'object',
        properties: {
          content: { type: 'string', description: '要写入的完整内容' },
        },
        required: ['content'],
      },
    },
  },
  grep: {
    type: 'function',
    function: {
      name: 'grep',
      description: '在内容编辑器里按子串搜索内容，返回命中的行号与该行内容',
      parameters: {
        type: 'object',
        properties: {
          pattern: { type: 'string', description: '要搜索的子串（非正则）' },
          max: { type: 'number', description: '最多返回多少行，默认 50' },
          ignore_case: { type: 'boolean', description: '是否忽略大小写，默认 true' },
        },
        required: ['pattern'],
      },
    },
  },
  recall: {
    type: 'function',
    function: {
      name: 'recall',
      description: '召回被压缩或已淡出上下文的历史消息原文。可按关键词检索，也可按序号区间取。',
      parameters: {
        type: 'object',
        properties: {
          keyword: { type: 'string', description: '关键词，在原文与摘要里匹配' },
          from: { type: 'number', description: '起始序号（0-based，含）' },
          to: { type: 'number', description: '结束序号（0-based，含）' },
          limit: { type: 'number', description: '最多返回多少条，默认 20' },
          mode: { type: 'string', enum: ['full', 'digest'], description: 'full 原文 / digest 只要摘要' },
        },
      },
    },
  },
  todo_add: {
    type: 'function',
    function: {
      name: 'todo_add',
      description: '新建一条待办',
      parameters: {
        type: 'object',
        properties: {
          title: { type: 'string', description: '一句话标题' },
          note: { type: 'string', description: '补充说明，可空' },
        },
        required: ['title'],
      },
    },
  },
  todo_list: {
    type: 'function',
    function: {
      name: 'todo_list',
      description: '查询待办：可按关键词和状态过滤',
      parameters: {
        type: 'object',
        properties: {
          keyword: { type: 'string', description: '在标题与说明里匹配' },
          status: { type: 'string', enum: ['pending', 'done'], description: '只看待办 / 只看已完成' },
        },
      },
    },
  },
  todo_update: {
    type: 'function',
    function: {
      name: 'todo_update',
      description: '修改待办的标题或说明',
      parameters: {
        type: 'object',
        properties: {
          id: { type: 'string', description: '待办 id' },
          title: { type: 'string', description: '新标题' },
          note: { type: 'string', description: '新说明' },
        },
        required: ['id'],
      },
    },
  },
  todo_delete: {
    type: 'function',
    function: {
      name: 'todo_delete',
      description: '删除一条待办',
      parameters: {
        type: 'object',
        properties: { id: { type: 'string', description: '待办 id' } },
        required: ['id'],
      },
    },
  },
  memory_detail: {
    type: 'function',
    function: {
      name: 'memory_detail',
      description: '回忆细节：按道 id 取这条记忆的完整内容。',
      parameters: {
        type: 'object',
        properties: { id: { type: 'string', description: '道 id' } },
        required: ['id'],
      },
    },
  },
  memory_before: {
    type: 'function',
    function: {
      name: 'memory_before',
      description: '回忆：按道 id 列出与它相连的其他道（进来的和出去的都算）。',
      parameters: {
        type: 'object',
        properties: { id: { type: 'string', description: '道 id' } },
        required: ['id'],
      },
    },
  },
  memory_about: {
    type: 'function',
    function: {
      name: 'memory_about',
      description: '联想：按道 id 列出与它在同一场景出现过的其他道。',
      parameters: {
        type: 'object',
        properties: { id: { type: 'string', description: '道 id' } },
        required: ['id'],
      },
    },
  },
  todo_ask_done: {
    type: 'function',
    function: {
      name: 'todo_ask_done',
      description: '申请把某条待办标记为完成，需要用户确认',
      parameters: {
        type: 'object',
        properties: { id: { type: 'string', description: '待办 id' } },
        required: ['id'],
      },
    },
  },
  push_goal: {
    type: 'function',
    function: {
      name: 'push_goal',
      description: '声明一个新的子目标并压入目标栈，之后的行为都属于这个子目标，直到它完成或放弃。',
      parameters: {
        type: 'object',
        properties: {
          title: { type: 'string', description: '一句话子目标' },
        },
        required: ['title'],
      },
    },
  },
  find_tools: {
    type: 'function',
    function: {
      name: 'find_tools',
      description: '按关键词列出可用工具的简介（名字 + 一句话说明）。要参数用 tool_def 查，要调用用 run_tool。',
      parameters: {
        type: 'object',
        properties: {
          query: { type: 'string', description: '关键词，匹配工具名或描述；省略 = 全部' },
        },
      },
    },
  },
  tool_def: {
    type: 'function',
    function: {
      name: 'tool_def',
      description: '查某个工具的完整定义（含参数 schema）。调用前先看一眼参数怎么填。',
      parameters: {
        type: 'object',
        properties: {
          tool: { type: 'string', description: '工具名' },
        },
        required: ['tool'],
      },
    },
  },
  run_tool: {
    type: 'function',
    function: {
      name: 'run_tool',
      description: '执行本通道的某个工具。参数先用 tool_def 查好再填。',
      parameters: {
        type: 'object',
        properties: {
          tool: { type: 'string', description: '工具名' },
          args: { type: 'object', description: '该工具的参数对象' },
        },
        required: ['tool'],
      },
    },
  },
}

/** 工具统一返回结构 */
export interface ToolResult {
  ok: boolean
  text: string
}

/** 外部注入的工具执行器（避免 localLLM 反向依赖业务目录） */
let extraRunner: ((name: string, args: any) => ToolResult | Promise<ToolResult> | null) | null = null

export function setExtraToolRunner(fn: (name: string, args: any) => ToolResult | Promise<ToolResult> | null) {
  extraRunner = fn
}

/** 执行工具（可能是异步的，如待办申请完成要等用户） */
export function runTool(name: string, args: any): ToolResult | Promise<ToolResult> {
  if (name === 'read') return toolRead(args?.start, args?.end)
  if (name === 'edit') return toolEdit(args?.old, args?.new)
  if (name === 'write') return toolWrite(args?.content)
  if (name === 'grep') return toolGrep(args?.pattern, { max: args?.max, ignoreCase: args?.ignore_case })
  if (extraRunner) {
    const out = extraRunner(name, args)
    if (out != null) return out
  }
  return { ok: false, text: `错误：未知工具 ${name}` }
}

/** 按工具名取定义（OpenAI 格式），过滤掉不存在的 */
export function pickToolDefs(names: string[]): any[] {
  return names.map((n) => TOOL_DEFS[n]).filter(Boolean)
}

/** 请求一次模型，返回 message（可能带 tool_calls）。不做循环、不执行工具。 */
export async function callModel(
  msgs: any[],
  opts: { system?: string; temperature?: number; maxTokens?: number; tools?: string[] },
): Promise<any> {
  const model = await getModel()
  const tools = pickToolDefs(opts.tools ?? [])
  const messages: any[] = []
  if (opts.system) messages.push({ role: 'system', content: opts.system })
  messages.push(...msgs)

  const body: any = {
    model,
    messages,
    temperature: opts.temperature ?? 0.7,
    max_tokens: opts.maxTokens ?? 512,
    stream: false,
  }
  if (tools.length) body.tools = tools

  const r = await fetch(`${BASE}/chat/completions`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
  if (!r.ok) throw new Error(`LM Studio ${r.status}: ${await r.text()}`)
  const j = await r.json()
  return j?.choices?.[0]?.message ?? {}
}

/** 发一轮对话：msgs 原数组进出，模型的回答和工具结果都直接追加进去 */
export async function runChat(
  msgs: any[],
  opts: { system?: string; temperature?: number; maxTokens?: number; tools?: string[]; maxTurns?: number; onMsg?: (m: any) => void },
): Promise<string> {
  const model = await getModel()
  const toolNames = Array.isArray(opts.tools) ? opts.tools : []
  const tools = toolNames.map(n => TOOL_DEFS[n]).filter(Boolean)
  const maxTurns = opts.maxTurns ?? 5
  const push = (m: any) => { msgs.push(m); opts.onMsg?.(m) }

  for (let turn = 0; turn < maxTurns; turn++) {
    const messages: any[] = []
    if (opts.system) messages.push({ role: 'system', content: opts.system })
    messages.push(...msgs)

    const body: any = {
      model,
      messages,
      temperature: opts.temperature ?? 0.7,
      max_tokens: opts.maxTokens ?? 512,
      stream: false,
    }
    if (tools.length) body.tools = tools

    const r = await fetch(`${BASE}/chat/completions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
    if (!r.ok) throw new Error(`LM Studio ${r.status}: ${await r.text()}`)
    const j = await r.json()
    const msg = j?.choices?.[0]?.message
    const calls = msg?.tool_calls

    if (!tools.length || !calls?.length) {
      const final = msg?.content ?? ''
      if (final) push({ role: 'assistant', content: final })
      return final
    }

    push(msg)
    for (const c of calls) {
      let args: any = {}
      try { args = JSON.parse(c.function?.arguments || '{}') } catch { /* 忽略 */ }
      const out = runTool(c.function?.name, args)
      const r = await out
      push({ role: 'tool', tool_call_id: c.id, name: c.function?.name, content: r.text })
    }
  }
  const out = `（工具调用超过 ${maxTurns} 轮，已中断）`
  push({ role: 'assistant', content: out })
  return out
}
