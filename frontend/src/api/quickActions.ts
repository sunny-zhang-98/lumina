// 输入框快捷执行 / 快捷插节点：类型与请求。
// 后端见 `src/api/tools.rs`（run / suggest）、`src/api/sops.rs`（apply-after）、
// `src/api/flows.rs`（next）。方案见 `doc/design/快捷执行与快捷插节点.md`。

export interface ToolSuggestion {
  /** 工具内部名（带点） */
  tool: string
  /** 发给 LLM 的 API 名（下划线） */
  api_name: string
  chinese_name: string
  description: string
  /** 参数的 JSON Schema */
  parameters: Record<string, unknown>
  /** 预填的一组参数 */
  params: Record<string, unknown>
  use_count: number
  /** true = 来自历史 / 兜底补位；false = 来自存盘的 tool_call 节点 */
  from_history: boolean
}

/** 一段可插入的新节点配置（`apply-after` 用）。 */
export interface NewNode {
  type: string
  title: string
  config: Record<string, unknown>
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!resp.ok) throw new Error(`${url}: ${resp.status} ${await resp.text()}`)
  return resp.status === 204 ? (undefined as T) : ((await resp.json()) as T)
}

/** 输入框 `:` 面板的候选。`stepId` 决定「这个节点上常用什么」。 */
export function suggestTools(stepId: string | null, q = '', limit = 10): Promise<ToolSuggestion[]> {
  const qs = new URLSearchParams()
  if (stepId) qs.set('step_id', stepId)
  if (q) qs.set('q', q)
  qs.set('limit', String(limit))
  return req<ToolSuggestion[]>('/api/tools/suggest?' + qs.toString())
}

/** 立刻跑一次工具（Enter）。不写 SOP 文件，不改流程位置。无返回体。 */
export function runTool(sessionId: string, tool: string, params: Record<string, unknown>): Promise<void> {
  return req<void>('/api/tools/run', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, tool, params }),
  })
}

/** 在 `after` 节点之后插一个新节点（Ctrl+Enter）。
 *  `after` 为 null = 往 `scene` 指定的空场景插第一个节点（新节点成为 entry）。 */
export function applyAfter(
  sopName: string,
  after: string | null,
  node: NewNode,
  scene?: string | null,
  expectHash?: string | null,
): Promise<{ node_id: string }> {
  return req(`/api/sops/${encodeURIComponent(sopName)}/apply-after`, {
    method: 'POST',
    body: JSON.stringify({ after, scene: scene ?? null, node, expect_hash: expectHash ?? null }),
  })
}


