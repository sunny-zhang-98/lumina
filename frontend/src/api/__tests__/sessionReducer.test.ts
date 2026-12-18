// sessionReducer 的单测。
//
// 值钱的地方全在「多步事件组合」上：文本是拼出来的、tool_use 和 tool_result 靠
// id 配对、审批会阻塞而后恢复。单条事件看一眼就知道对不对，组合不看测试看不出来。

import { describe, expect, it } from 'vitest'
import { IDLE, sessionReducer, type RunEvent, type RunState } from '../sessionReducer'

/** 依次喂一串事件，返回最终状态。 */
function run(events: RunEvent[], from: RunState = IDLE): RunState {
  return events.reduce(sessionReducer, from)
}

describe('sessionReducer', () => {
  it('连续的 text_delta 拼成同一个 text 块', () => {
    const s = run([
      { type: 'message_start', messageId: 'm1' },
      { type: 'text_delta', text: '你' },
      { type: 'text_delta', text: '好' },
    ])
    expect(s.phase).toBe('streaming')
    expect(s.messageId).toBe('m1')
    expect(s.blocks).toHaveLength(1)
    expect(s.blocks[0]).toMatchObject({ type: 'text', text: '你好' })
  })

  it('text → thinking → text 断成三个块，不会拼回去', () => {
    const s = run([
      { type: 'text_delta', text: 'a' },
      { type: 'thinking', thinking: '想' },
      { type: 'text_delta', text: 'b' },
    ])
    expect(s.blocks.map((b) => b.type)).toEqual(['text', 'thinking', 'text'])
  })

  it('tool_result 按 id 找到 tool_use 并把它标成 approved', () => {
    const s = run([
      { type: 'tool_call', id: 't1', name: 'read', input: {} },
      { type: 'tool_result', toolUseId: 't1', content: 'ok', isError: false },
    ])
    const toolUse = s.blocks.find((b) => b.type === 'tool_use')
    expect(toolUse).toMatchObject({ id: 't1', approvalStatus: 'approved' })
    expect(s.blocks.some((b) => b.type === 'tool_result')).toBe(true)
  })

  it('tool_result 找不到对应 tool_use 时只追加结果，不炸', () => {
    const s = run([{ type: 'tool_result', toolUseId: 'ghost', content: 'x', isError: false }])
    expect(s.blocks).toHaveLength(1)
    expect(s.blocks[0]).toMatchObject({ type: 'tool_result', tool_use_id: 'ghost' })
  })

  it('审批：进入 awaiting_approval，收到结果后解除', () => {
    const waiting = run([
      { type: 'tool_call', id: 't1', name: 'write', input: {} },
      {
        type: 'tool_approval_required',
        toolUseId: 't1',
        previewData: { path: 'a.ts', summary: '写一个文件' },
      },
    ])
    expect(waiting.phase).toBe('awaiting_approval')
    expect(waiting.pendingApprovals).toEqual(['t1'])
    expect(waiting.blocks.find((b) => b.type === 'tool_use')).toMatchObject({
      approvalStatus: 'pending',
      previewData: { path: 'a.ts', summary: '写一个文件' },
    })

    const resumed = sessionReducer(waiting, {
      type: 'tool_result',
      toolUseId: 't1',
      content: 'done',
      isError: false,
    })
    expect(resumed.pendingApprovals).toEqual([])
  })

  it('审批已被另一侧决定（settled）→ 收起卡片、按结果标状态', () => {
    const waiting = run([
      { type: 'tool_call', id: 't1', name: 'write', input: {} },
      { type: 'tool_approval_required', toolUseId: 't1' },
    ])
    const settled = sessionReducer(waiting, {
      type: 'tool_approval_settled',
      toolUseId: 't1',
      approved: false,
      by: 'plugin',
    })
    expect(settled.pendingApprovals).toEqual([])
    expect(settled.blocks.find((b) => b.type === 'tool_use')).toMatchObject({
      approvalStatus: 'denied',
    })
    expect(settled.phase).toBe('streaming')
  })

  it('usages 是增量累加，不是覆盖', () => {
    const u = (n: number) => ({
      input_tokens: n,
      output_tokens: n,
      cache_read_input_tokens: n,
      cache_creation_input_tokens: n,
    })
    const s = run([
      { type: 'usage', usage: u(1) },
      { type: 'usage', usage: u(2) },
    ])
    expect(s.usage.input_tokens).toBe(3)
    expect(s.usage.output_tokens).toBe(3)
  })

  it('done 留住 blocks 和 usage（调用方还要用它们落消息）', () => {
    const s = run([
      { type: 'message_start', messageId: 'm1' },
      { type: 'text_delta', text: 'hi' },
      { type: 'done' },
    ])
    expect(s.phase).toBe('done')
    expect(s.blocks).toHaveLength(1)
    expect(s.messageId).toBe('m1')
  })

  it('message_start 清空上一轮残留（停止后立刻重发会跳过 done）', () => {
    const s = run([
      { type: 'text_delta', text: '旧内容' },
      { type: 'message_start', messageId: 'm2' },
    ])
    expect(s.blocks).toEqual([])
    expect(s.phase).toBe('streaming')
  })

  it('truncated 追加一个耐久标记块', () => {
    const s = run([{ type: 'truncated', level: 1, maxTokens: 100, reason: 'max_tokens' }])
    expect(s.blocks[0]).toMatchObject({ type: 'truncated', reason: 'max_tokens' })
  })

  it('一轮里多条 assistant 消息：前一条收进 finished，不会被清掉', () => {
    const s = run([
      { type: 'message_start', messageId: 'm1' },
      { type: 'text_delta', text: '先看下文件' },
      { type: 'tool_call', id: 't1', name: 'read', input: {} },
      { type: 'tool_result', toolUseId: 't1', content: 'ok', isError: false },
      { type: 'message_start', messageId: 'm2' },
      { type: 'text_delta', text: '结论' },
    ])
    expect(s.finished).toHaveLength(1)
    expect(s.finished[0].id).toBe('m1')
    expect(s.finished[0].blocks.map((b) => b.type)).toEqual(['text', 'tool_use', 'tool_result'])
    expect(s.messageId).toBe('m2')
    expect(s.blocks).toHaveLength(1)
    expect(s.blocks[0]).toMatchObject({ type: 'text', text: '结论' })
  })
})
