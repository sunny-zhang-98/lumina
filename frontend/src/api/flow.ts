// SOP 流程图的 API 封装。
//
// **SOP 即流**：没有「流程表」了，一张图就是一份 `sop.yaml`。
// 编辑模型也跟着变了 —— 以前节点/连线各有一个接口、点一下发一次请求；
// 现在只有一个 `PUT /api/sops/{name}`，要求提交**完整的** `SopSpec`。
// 所以画布不能再「改一处发一次」，必须先攒草稿，最后一次性保存。
//
// 两个函数就够了：
// - `getSop(name)` 拿原始 spec + 指纹
// - `saveSop(name, spec, expectHash)` 原样送回

import { req } from './client'
import type { ResourceAccess, ResourceMode } from './sop'

// ── 与后端 `SopSpec` 一对一的类型 ─────────────────────────────────────────
//
// 字段名、大小写、可选性必须与 `src/sop/spec.rs` 完全一致，否则
// `PUT` 会被后端拒掉（`deny_unknown_fields` 没开，但缺必填字段会失败）。

export type StepType = 'switch_mode' | 'scene' | 'send_command' | 'user_talk' | 'prune' | 'tool_call'

export interface StepNode {
  id: string
  type: StepType
  title: string
  /** 不透明配置。switch_mode 是 `{ mode_id }`，send_command 是一整套发送参数，tool_call 是 `{ tool, params }`。 */
  config: Record<string, unknown>
  /** 下游出口，就是目标节点的 id。连线不存名字，按钮文字取目标节点标题。 */
  next: string[]
  /**
   * 画布坐标。`undefined` = 文件里没写（前端网格兜底摆放，不回写）。
   *
   * 拖动结束和「自动布局」都走 `patchSopPositions` 单独落盘，**不**产生
   * 「未保存」状态 —— 摆位置是纯展示操作。
   */
  position?: { x: number; y: number }
}

export interface PromptSpec {
  layout: string
}

export interface ToolPerm {
  auto_run: boolean
}

export interface ModeDef {
  name: string
  /** 工具名 → 是否免确认。 */
  auto_run?: Record<string, boolean>
  /** 工具名 → 策略名列表（引用顶层 `policies`）。 */
  policies?: Record<string, string[]>
}

export interface PolicyDef {
  /** `blacklist` / `whitelist` / `danger`。 */
  kind: string
  /** 绑定的工具名。 */
  tool: string
  name?: string
  /** Lua 脚本，必须定义 `function check(params)`。 */
  script: string
}

/**
 * 一份完整的 `sop.yaml`。
 *
 * 这个结构会被原样 `PUT` 回去，所以**不要**在这里做任何字段增删 ——
 * 后端序列化时用的就是同一份结构。
 */
export interface SopSpec {
  apiVersion: number
  name: string
  title?: string | null
  description?: string | null
  version?: string | null
  prompt: PromptSpec
  tools: Record<string, ToolPerm>
  /** 是否下发元工具基础对（`tool.list` / `tool.detail`）。 */
  meta_tools?: boolean
  /** 是否额外下发 `tool.invoke`。依赖 `meta_tools`。 */
  enable_invoke?: boolean
  /** 是否额外下发 `tool.request`。依赖 `meta_tools`。 */
  enable_request?: boolean
  default_model?: string | null
  /** 模式 id（UUID）→ 模式定义。 */
  modes: Record<string, ModeDef>
  /** 策略名 → 策略定义。定义一次，全局复用。 */
  policies: Record<string, PolicyDef>
  /** 会话开局的默认工作模式，必须是 `modes` 的某个 key。 */
  default_mode?: string | null
  /** 脚本原文，本步不解析。 */
  scripts: Record<string, unknown>
  /** 起点节点 id。 */
  entry: string
  nodes: StepNode[]
}

/** `GET /api/sops/{name}` 的响应（只取本文件用得到的字段）。 */
export interface SopDetail {
  name: string
  ok: boolean
  path: string
  title: string | null
  description: string | null
  version: string | null
  prompt: string | null
  entry: string | null
  tools: unknown
  modes: unknown
  nodes: unknown[]
  connects: unknown[]
  /** 原始 spec，直接改这个。 */
  spec: SopSpec | null
  /** 回写时带上，防覆盖别人的改动。 */
  fingerprint: string | null
  errors: string[]
}

// ── 读写 ──

/** 读一份 SOP。失败（含加载失败）都从 `ok` / `errors` 里看。 */
export function getSop(name: string): Promise<SopDetail> {
  return req<SopDetail>(`/api/sops/${encodeURIComponent(name)}`)
}

/**
 * 保存一份 SOP。
 *
 * `expectHash` 传打开时拿到的 `fingerprint`：磁盘被别人改过会抛 409。
 * 新建传 `null`。
 */
export function saveSop(
  name: string,
  spec: SopSpec,
  expectHash: string | null,
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/sops/${encodeURIComponent(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ spec, expect_hash: expectHash }),
  })
}

// ── 分段写 ──────────────────────────────────────────────────────────────
//
// 两个弹窗（角色设置 / 画布）都在改同一份 `sop.yaml`。如果各自都整份 `PUT`，
// 就会互相覆盖对方没在看的字段。所以按「谁管哪段」拆成两个接口，
// 后端保证每次只动指定的那几个字段，其余原样保留。

/**
 * 只改「角色那一段」：标题 / 提示词 / 工具 / 元工具 / 默认模型 / 默认模式。
 *
 * **全部必填**：传什么就设什么。空字符串就是空值 —— 标题空 = 退回用 `name`
 * 显示，模型空 = 用系统默认，默认模式空 = 不指定。没有「不传 = 不动」。
 *
 * `nodes` / `next` / `modes` / `policies` / `scripts` 永远不碰。
 */
export interface SopMetaPatch {
  title: string
  /** 系统提示词（对应 `prompt.layout`）。 */
  prompt: string
  /** 工具名 → 放行配置。整表替换。 */
  tools: Record<string, ToolPerm>
  meta_tools: boolean
  enable_invoke: boolean
  enable_request: boolean
  /** 默认模型。空字符串 = 用系统默认。 */
  default_model: string
  /** 默认工作模式（UUID 字符串）。空字符串 = 不指定。 */
  default_mode: string
}

export function patchSopMeta(
  name: string,
  patch: SopMetaPatch,
  expectHash: string | null,
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/sops/${encodeURIComponent(name)}/meta`, {
    method: 'PATCH',
    body: JSON.stringify({ ...patch, expect_hash: expectHash }),
  })
}

/**
 * 只改「一个工作模式」：名称 / 放行表 / 策略。
 *
 * **只传要改的字段** —— 没传的后端保持原值。这和 `patchSopMeta` 的
 * 「传什么就设什么」不同：那边是一个完整编辑面板，这边是就地改一项。
 *
 * `nodes` / `prompt` / `tools` / 顶层 `policies` / 其它模式都不碰，
 * 所以和画布整份 `PUT` 同时开着也不会互相覆盖。
 */
export interface SopModePatch {
  name?: string
  auto_run?: Record<string, boolean>
  policies?: Record<string, string[]>
}

export function patchSopMode(
  name: string,
  modeId: string,
  patch: SopModePatch,
  expectHash: string | null,
): Promise<{ saved: boolean; name: string; mode_id: string }> {
  return req(`/api/sops/${encodeURIComponent(name)}/modes/${encodeURIComponent(modeId)}`, {
    method: 'PATCH',
    body: JSON.stringify({ ...patch, expect_hash: expectHash }),
  })
}

/**
 * 只改「顶层策略库」`spec.policies`（整表替换）。
 */
export function patchSopPolicies(
  name: string,
  policies: Record<string, PolicyDef>,
  expectHash: string | null,
): Promise<{ saved: boolean; name: string }> {
  return req(`/api/sops/${encodeURIComponent(name)}/policies`, {
    method: 'PATCH',
    body: JSON.stringify({ policies, expect_hash: expectHash }),
  })
}

/**
 * 删掉一份 SOP 的整个目录。**不可恢复**，调用方必须先二次确认。
 *
 * 只删磁盘上的文件，不动数据库：已绑这条 SOP 的会话记录还在，
 * 只是它们之后再加载就找不到 spec 了。
 */
/**
 * 改一个节点的完整内容：`type` / `title` / `config` / `next`。
 *
 * 后端 `PATCH /api/sops/{name}/steps/{step_id}`：在同一把写锁里「读 scene → 改 → 写回」，
 * 节点所属 scene 由后端反查。`id` / `position` 保留不变。
 */
export function patchStep(
  name: string,
  stepId: string,
  patch: {
    type: import('./sop').StepType
    title: string
    config: Record<string, unknown>
    /** `null` = 不改出口（只改标题时传）。 */
    next: { scene: string | null; node: string | null }[] | null
  },
): Promise<void> {
  return req<void>(
    `/api/sops/${encodeURIComponent(name)}/steps/${encodeURIComponent(stepId)}`,
    {
      method: 'PATCH',
      body: JSON.stringify(patch),
    },
  )
}

export function deleteSop(name: string): Promise<{ deleted: boolean; name: string }> {
  return req<{ deleted: boolean; name: string }>(`/api/sops/${encodeURIComponent(name)}`, {
    method: 'DELETE',
  })
}

// ── 运行态（这两条没变，仍然按 session 查） ──

export interface FlowChoice {
  /** 目标所在 scene。点卡片推进时后端按 step_id 定位，这个用于展示跨场景。 */
  target_scene: string
  target_step_id: string
  label: string
  type: StepType
  title: string
  /** 这条边是由哪次栈操作产生的（`>>` push / `>` replace / `>|` reset）。手画连线没有。 */
  op?: SceneOp | null
  /** 这条边在 `step.next` 里的下标。点卡片时原样回传，后端据此取回它的 `op` 重放栈。 */
  next_index: number
}

/**
 * 走过的一帧（`flow_frames` 一行）。
 *
 * 前端只用 `id`：它递增，所以「末条 id 变了」== 流程真的又走了一步。
 * 这是唯一能区分「新一次待选」和「重拉同一批状态」的信号。
 */
export interface FlowFrame {
  id: number
  session_id: string
  step_id: string
  payload?: Record<string, unknown>
  created_at?: string
}

export interface FlowChainNode {
  step_id: string
  title: string
  /** 节点类型（决定颜色，和 `.flow-choice.t-*` 一套） */
  type: StepType
  /** 这个节点属于哪个 scene。跨场景链上用它来标分段。 */
  scene?: string
  /** 待选 = 还没走、即将执行的。不点也能看出来它在哪 */
  pending?: boolean
}

/** 栈合并后的一条工具（`flow_state.scene_tools` 的每一项）。 */
export interface SceneTool {
  /** API 名（带下划线），和 `tool_list` 里那套一致。 */
  name: string
  chinese_name?: string
  /** 一句话说明（只取第一行）。 */
  description?: string
  /** 来自栈上哪个场景（同名工具取栈顶那个）。 */
  scene?: string | null
  /** 是否免确认直接执行。 */
  auto_run?: boolean
}

/** 栈合并后的一条资源规则（`flow_state.scene_resources` 的每一项）。 */
export interface SceneResource {
  /** glob 列表，匹配资源值（如文件路径）。 */
  match: string[]
  /** 只对这些操作生效；空 = 全部。 */
  access: ResourceAccess[]
  /** 命中后的处理档位。 */
  mode: ResourceMode
  /** 命中时给人看的原因。 */
  reason?: string
  /** 来自栈上哪个场景（null = 未归属）。 */
  scene?: string | null
  /** 序号（0-based，按最终裁决顺序）。 */
  index?: number
}

export interface FlowRuntimeState {
  /** 当前所在 scene 名（栈顶）。 */
  scene?: string
  /** 场景栈（底 → 顶）。栈顶 = 当前场景。空的 = 没定位到。 */
  scene_stack?: string[]
  /** 栈合并后的工具清单（后端已按栈底 → 栈顶叠好、同名覆盖）。 */
  scene_tools?: SceneTool[]
  /** 栈合并后的资源规则（栈底 → 栈顶叠加，不去重）。 */
  scene_resources?: SceneResource[]
  /** 资源规则都没命中时的默认档位（栈合并后，上层覆盖）。 */
  resource_default?: ResourceMode
  /** 当前所在节点。没有 = 会话没绑 SOP 或 SOP 没有起点。 */
  current_step?: {
    id: string
    type: StepType
    title: string
    config: Record<string, unknown>
  } | null
  choices?: FlowChoice[]
  history?: FlowFrame[]
  /** 走过的路 + 当前位置 + 待选，串成一条从左到右的链（后端排好的）。 */
  chain?: FlowChainNode[]
  /** 诊断：当前节点的类型。 */
  at_type?: StepType | null
  at_id?: string | null
  /** 当前节点是不是 user_talk —— 只有它才有出口卡片。 */
  is_user_talk?: boolean
  /** 上一次推进失败的原因。落库在当前位置那条 frame 里，刷新也还在。 */
  error?: string | null
}

export function getFlowState(sessionId: string): Promise<FlowRuntimeState> {
  return req<FlowRuntimeState>(`/api/flows/state/${sessionId}`)
}

export function nextStep(
  sessionId: string,
  targetStepId: string,
  nextIndex?: number,
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>('/api/flows/next', {
    method: 'POST',
    body: JSON.stringify({
      session_id: sessionId,
      target_step_id: targetStepId,
      next_index: nextIndex,
    }),
  })
}

/**
 * `>` 导航：在 `from` 后面连一条到 `to` 的边，再走上去。
 *
 * 和 `nextStep` 的区别：这里**会改 `sop.yaml`**。`next` 只改位置不写文件，
 * 走过的路留不下来；导航是录制动作的一环，边得留在图里。
 */
export function routeTo(
  sessionId: string,
  fromStepId: string,
  toStepId: string,
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>('/api/flows/route', {
    method: 'POST',
    body: JSON.stringify({
      session_id: sessionId,
      from_step_id: fromStepId,
      to_step_id: toStepId,
    }),
  })
}

/**
 * 给「等输入」的 `send_command` 节点补一句话。
 *
 * 后端把这句话**前置**拼到节点的 `content` 前面再发，所以用户填的在前、
 * 模板长文在后。拼好的整段会当成一条普通 user 消息落库 —— 不需要另存一份。
 */
export function submitFlowInput(sessionId: string, text: string): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>('/api/flows/input', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, text }),
  })
}

// ── 场景栈操作 ────────────────────────────────────────────────────────────
//
// 栈底 → 栈顶，栈顶 = 当前场景。能力 = 栈上各场景叠加。
// 四种操作一个接口，只差 `op`；`pop` 不需要 `scene`。

/** 场景栈操作种类。`>` replace / `>>` push / `>|` reset / `<<` pop。 */
export type SceneOp = 'push' | 'pop' | 'replace' | 'reset' | 'pop_to'

export interface SceneOpResult {
  ok: boolean
  /** 操作后的整条栈（底 → 顶） */
  scene_stack?: string[]
  /** 栈顶 = 当前场景 */
  scene?: string | null
}

/** 场景栈操作。`scene` 只有 `pop` 可省。 */
export function sceneOp(
  sessionId: string,
  op: SceneOp,
  scene?: string,
): Promise<SceneOpResult> {
  return req<SceneOpResult>('/api/flows/scene', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, op, scene }),
  })
}

