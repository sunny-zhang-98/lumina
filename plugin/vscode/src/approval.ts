import * as vscode from 'vscode'
import { ToolError } from '@lumina-harness/plugin'

/**
 * 在编辑器里弹出「接受 / 拒绝」，接受时调 `/api/chat/approve` 并唤醒 agent loop。
 *
 * 参数全部来自 SSE 的 `tool_approval_required` 事件：`session_id`、`message_id`、
 * `tool_use_id` 都在里面。插件工具本身只知道自己被调用了，不知道「这是哪条消息的
 * 第几个工具」，所以审批**不能**只靠插件协议完成。
 */

export interface ApprovalRequest {
  sessionId: string
  messageId: string
  toolUseId: string
  /** 内部工具名，如 `vscode.apply_edit` */
  name: string
  /** 预览摘要（`preview()` 的返回值） */
  summary?: string
}

export type Decision = 'accept' | 'reject'

/** 用户在编辑器里做一次审批。取消对话框按拒绝处理 —— 卡着不动的审批等于挂住的会话。 */
export async function askInEditor(req: ApprovalRequest): Promise<Decision> {
  const detail = req.summary ? `\n\n${req.summary}` : ''
  const pick = await vscode.window.showInformationMessage(
    `Agent 请求执行 ${req.name}${detail}`,
    { modal: true },
    '接受',
    '拒绝',
  )
  return pick === '接受' ? 'accept' : 'reject'
}

/** 把决定回传给服务端。`approved=false` 时 `reason` 会原样进模型上下文。 */
export async function sendDecision(
  base: string,
  token: string,
  req: ApprovalRequest,
  decision: Decision,
  reason?: string,
): Promise<void> {
  const res = await fetch(`${base}/api/chat/approve`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
    body: JSON.stringify({
      session_id: req.sessionId,
      message_id: req.messageId,
      tool_use_id: req.toolUseId,
      approved: decision === 'accept',
      reason: decision === 'accept' ? undefined : reason,
    }),
  })

  if (!res.ok) {
    const text = await res.text().catch(() => '')
    throw new ToolError(`审批提交失败（${res.status}）：${text}`, 'APPROVE_FAILED')
  }
}
