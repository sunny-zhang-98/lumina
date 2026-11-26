import { describe, expect, it } from 'vitest'
import { computed } from 'vue'
import { ChatSessions } from '../chatSessions'

describe('reactivity', () => {
  it('apply 之后 computed 能读到新值', () => {
    const s = new ChatSessions()
    const phase = computed(() => s.get('x').run.phase)
    expect(phase.value).toBe('idle')
    s.apply('x', 1, { type: 'message_start', messageId: 'm1' })
    expect(phase.value).toBe('streaming')
    s.apply('x', 2, { type: 'text_delta', text: 'a' })
    expect(s.get('x').run.blocks.length).toBe(1)
  })
})
