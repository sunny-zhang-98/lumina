// toRunEvent：线上帧 → reducer 事件的映射。
//
// 这一层薄但值得测：它是**唯一**知道后端字段名（`tool_use_id` / `is_error` /
// `max_tokens`）的地方，改错了不会有编译错误，只会安静地少显示东西。

import { describe, expect, it } from 'vitest'
import { toRunEvent } from '../agentEvents'

describe('toRunEvent', () => {
  it('tool_result：蛇形字段映射成驼峰，is_error 缺省为 false', () => {
    expect(
      toRunEvent({ type: 'tool_result', tool_use_id: 't1', content: 'ok' }),
    ).toEqual({ type: 'tool_result', toolUseId: 't1', content: 'ok', render: undefined, isError: false })

    expect(
      toRunEvent({ type: 'tool_result', tool_use_id: 't1', content: 'x', is_error: true }),
    ).toMatchObject({ isError: true })
  })

  it('tool_use_id 或 content 缺失时不产生事件（半截帧丢掉）', () => {
    expect(toRunEvent({ type: 'tool_result', content: 'x' })).toBeNull()
    expect(toRunEvent({ type: 'tool_result', tool_use_id: 't1' })).toBeNull()
  })

  it('usage：四个字段都缺省为 0', () => {
    expect(toRunEvent({ type: 'usage' })).toEqual({
      type: 'usage',
      usage: {
        input_tokens: 0,
        output_tokens: 0,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
      },
    })
  })

  it('truncated：max_tokens 映射成 maxTokens，reason 未知时归一化为 unknown', () => {
    expect(toRunEvent({ type: 'truncated', level: 2, max_tokens: 99, reason: 'weird' })).toEqual({
      type: 'truncated',
      level: 2,
      maxTokens: 99,
      reason: 'unknown',
    })
  })

  it('session / plugin_status 不归 reducer 管', () => {
    expect(toRunEvent({ type: 'session', session_id: 's1' })).toBeNull()
    expect(toRunEvent({ type: 'plugin_status' })).toBeNull()
  })
})
