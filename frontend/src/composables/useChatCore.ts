/**
 * 聊天核心状态：`ChatView` provide，`ControlPanel` 注入。
 *
 * 界线：**状态归 ChatView，动作归 ControlPanel**。
 *
 * - ChatView 持有 `sessionId` / `messages` / `isStreaming` 这些「整页共享」的
 *   状态（WS 归约、会话加载、流程推进都要写它们），并以 setter 的形式暴露写入口。
 * - 「发一轮」这件事的所有逻辑（`postMessage` → 建会话补档位 → `startRun`、
 *   继续 / 补流 / 中断、存指令）归输入区，因为触发点在输入区。
 *
 * 所以这里只有状态 + setter，没有任何业务动作。`chatSessions` 也放这里 ——
 * 它是「会话运行时」的唯一来源，`isStreaming` 由它推导，输入区读得到才判得了。
 */
import { inject, provide, type InjectionKey } from 'vue'
import type { Message, TrustSpec } from '@/api/chat'
import type { ChatSessions } from '@/api/chatSessions'

export interface ChatCoreContext {
  /** 当前会话 id（null = 还没建）。ControlPanel 建出会话后会写回来。 */
  sessionId: string | null
  setSessionId: (sid: string | null) => void
  /** 会话绑定的 SOP 名（`sessions.sop_name`）。改名 / 读 SOP 要用。 */
  sessionSopName: string | null

  /** 消息列表（含从库里归一来的历史）。 */
  messages: Message[]
  pushMessage: (m: Message) => void

  /** 这一轮是不是在跑（流式 / 等审批）。 */
  isStreaming: boolean

  /** 会话运行时表（多会话并行，按 sessionId 取）。 */
  sessions: ChatSessions

  /** 新会话还没落库时要带的实例绑定。 */
  sessionBindings: Record<string, string>

  /** 信任度档位。 */
  trustLevel: number
  setTrustLevel: (v: number) => void
  /** 档位表（展示用，后端给的）。 */
  trustLevels: TrustSpec[]

  /** 思考模式开关。 */
  showThinking: boolean
  setShowThinking: (v: boolean) => void

  /** 选中的模型。 */
  selectedModelId: string
  setSelectedModelId: (id: string) => void

  /** 本轮开流失败的错误（本地那条，比 WS 的泛错误更具体）。 */
  localRunError: string | null
  setLocalRunError: (e: string | null) => void

  /** 强制吸底（自己发的消息一定要看见）。 */
  scrollToBottom: (force?: boolean) => void

  /** 发完一轮之后要让 ChatView 同步的那些事（流程状态、模式）。 */
  onFlowChanged: (sid: string) => void

  /** 把一句话交给「等输入」的流程节点（走 `useFlowEditor.submitInput`，含轮询）。 */
  submitFlowInput: (text: string) => Promise<void>
}

const KEY: InjectionKey<ChatCoreContext> = Symbol('chat-core')

/** `ChatView` 里调用。传的是一个普通对象（字段本身是 getter，读即可响应）。 */
export function provideChatCore(ctx: ChatCoreContext): void {
  provide(KEY, ctx)
}

/** `ControlPanel` 里调用。 */
export function useChatCore(): ChatCoreContext {
  const ctx = inject(KEY)
  if (!ctx) throw new Error('ControlPanel 缺少 chat-core 上下文：须由 ChatView 提供')
  return ctx
}
