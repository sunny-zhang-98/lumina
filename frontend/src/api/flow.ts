// 流程图 / 运行态 API 封装。
//
// 场景与 SOP 的读写（scene / 链 / 元信息）在 `./sop.ts`，这里只管**运行态**：
// 拉 flow 状态、推进、场景栈操作。`patchStep` 是 flow 侧的写口。

import { req } from './client'
import type { ResourceAccess, ResourceMode, StepType } from './sop'

export type { StepType }

// ── 写 ──

/**
 * 改一个节点的完整内容：`type` / `title` / `config` / `next`。
 *
 * 后端 `PATCH /api/sops/{name}/steps/{step_id}`：在同一把写锁里「读 scene → 改 → 写回」,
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
    next: { scene: string | null; node: string | null; op?: string | null }[] | null
  },
): Promise<void> {
  return req<void>(
    `/api/sops/${encodeURIComponent(name)}/steps/${encodeURIComponent(stepId)}`,
    {
      method: 'PATCH',
      body: patch,
    },
  )
}

// ── 运行态（按 session 查） ──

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
    body: {
      session_id: sessionId,
      target_step_id: targetStepId,
      next_index: nextIndex,
    },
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
    body: {
      session_id: sessionId,
      from_step_id: fromStepId,
      to_step_id: toStepId,
    },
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
    body: { session_id: sessionId, text },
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
    body: { session_id: sessionId, op, scene },
  })
}

