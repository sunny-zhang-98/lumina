import { describe, expect, it } from 'vitest'

import type { ContentBlock, DbMessage, ToolDef } from '@/api/chat'
import { plainBlock, textBlock } from '@/utils/markdown'
import { buildToolNameIndex, toUiMessages } from '@/utils/messageShape'

let seq = 0

function row(role: string, content: ContentBlock[], createdAt = '2026-10-03T11:05:01Z'): DbMessage {
  seq += 1
  return {
    id: `row-${seq}`,
    session_id: 's1',
    role,
    content,
    role_id: null,
    created_at: createdAt,
  }
}

function tool(name: string, apiName: string): ToolDef {
  return {
    name,
    api_name: apiName,
    chinese_name: name,
    description: '',
    params_html: '',
    result_html: '',
    group: '',
  }
}

const TOOLS = [
  tool('fs.read_file', 'fs_read_file'),
  tool('camera-studio.add_nodes', 'camera-studio_add_nodes'),
  tool('camera-studio.get_plan', 'camera-studio_get_plan'),
]

const text = (t: string, role: 'user' | 'assistant' = 'assistant'): ContentBlock =>
  role === 'user' ? plainBlock(t) : textBlock(t)
const use = (id: string, name: string): ContentBlock => ({ type: 'tool_use', id, name, input: {} })
const result = (toolUseId: string, content = 'ok'): ContentBlock => ({
  type: 'tool_result',
  tool_use_id: toolUseId,
  content,
})

/** 一条消息只由 content 的类型序列描述，断言顺序时比逐个字段好读。 */
const shape = (blocks: ContentBlock[]): string[] => blocks.map(b => b.type)

describe('带图的工具结果', () => {
  /**
   * 库里带图的结果是块数组。读回来必须归一成
   * 「`content` 文本 + `images`」，否则展示层要同时认两种形状。
   *
   * 图片块与用户发的图同形：只有 asset_id（不是 base64）。
   */
  it('块数组归一成 content 文本 + images(asset_id)', () => {
    // 后端存的形状就是这样：content 是数组，图片块带 asset_id。
    const raw = {
      type: 'tool_result',
      tool_use_id: 't1',
      content: [
        { type: 'text', text: '图片 a.png，64×48' },
        { type: 'image', asset_id: 'a1b2c3', media_type: 'image/png', w: 64, h: 48 },
      ],
    } as unknown as ContentBlock

    const withOwner = toUiMessages(
      [row('assistant', [use('t1', 'fs_read_image'), raw])],
      TOOLS,
    )
    const block = withOwner
      .flatMap(m => m.content)
      .find(b => b.type === 'tool_result') as Extract<ContentBlock, { type: 'tool_result' }>

    expect(block.content).toBe('图片 a.png，64×48')
    expect(block.images).toHaveLength(1)
    expect(block.images![0]).toEqual({
      asset_id: 'a1b2c3',
      media_type: 'image/png',
      w: 64,
      h: 48,
    })
  })

  /** 纯文本结果不能凭空长出一个 `images` 字段 —— 展示层靠它判断有没有图。 */
  it('字符串结果不带 images', () => {
    const messages = toUiMessages([row('user', [result('t1', 'ok')])], TOOLS)
    const block = messages
      .flatMap(m => m.content)
      .find(b => b.type === 'tool_result') as Extract<ContentBlock, { type: 'tool_result' }>
    expect(block.content).toBe('ok')
    expect(block.images).toBeUndefined()
  })

  /** 没有 asset_id 的图块渲染不出来，跳过而不是产出加载必然失败的 `<img>`。 */
  it('缺 asset_id 的图块被跳过', () => {
    const raw = {
      type: 'tool_result',
      tool_use_id: 't1',
      content: [
        { type: 'text', text: 'x' },
        { type: 'image', media_type: 'image/png' },
      ],
    } as unknown as ContentBlock
    const out = toUiMessages([row('user', [raw])], TOOLS)
    const block = out
      .flatMap(m => m.content)
      .find(b => b.type === 'tool_result') as Extract<ContentBlock, { type: 'tool_result' }>
    expect(block.content).toBe('x')
    expect(block.images).toBeUndefined()
  })
})

describe('buildToolNameIndex', () => {
  it('按 api_name 建表，不做反向猜测', () => {
    const index = buildToolNameIndex([
      // 局部名本身含下划线 —— 反向把 `_` 换成 `.` 会拼成 gitlab.create.issue
      tool('gitlab.create_issue', 'gitlab_create_issue'),
    ])
    expect(index.get('gitlab_create_issue')).toBe('gitlab.create_issue')
  })
})

describe('toUiMessages', () => {
  it('把 tool_result 并回属主气泡，得到与实时流一致的形状', () => {
    const messages = toUiMessages(
      [
        row('assistant', [
          text('开始'),
          use('t1', 'camera-studio_add_nodes'),
          use('t2', 'camera-studio_get_plan'),
        ]),
        // 实时流里这两条会在 assistant 气泡内依次出现，
        // 数据库里却是两行独立的 user 消息
        row('user', [result('t1')]),
        row('user', [result('t2')]),
      ],
      TOOLS,
    )

    expect(messages).toHaveLength(1)
    expect(shape(messages[0]!.content)).toEqual([
      'text',
      'tool_use',
      'tool_use',
      'tool_result',
      'tool_result',
    ])
  })

  it('把 tool_use 的名字从 API 名翻回内部名', () => {
    const messages = toUiMessages(
      [row('assistant', [use('t1', 'camera-studio_add_nodes')])],
      TOOLS,
    )
    const block = messages[0]!.content[0]
    expect(block).toMatchObject({ type: 'tool_use', name: 'camera-studio.add_nodes' })
  })

  it('表里查不到的名字原样保留，不崩也不丢块', () => {
    // 插件离线时它的工具不在 /api/tools 里
    const messages = toUiMessages([row('assistant', [use('t1', 'gone_tool_x')])], TOOLS)
    expect(messages[0]!.content[0]).toMatchObject({ name: 'gone_tool_x' })
  })

  it('有结果的 tool_use 标 approved，没结果的标 pending', () => {
    const messages = toUiMessages(
      [
        row('assistant', [use('done', 'fs_read_file'), use('waiting', 'fs_read_file')]),
        row('user', [result('done')]),
      ],
      TOOLS,
    )

    const [done, waiting] = messages[0]!.content
    expect(done).toMatchObject({ id: 'done', approvalStatus: 'approved' })
    // 真的停在审批上的会话 —— 刷新后「需要确认」必须还在
    expect(waiting).toMatchObject({ id: 'waiting', approvalStatus: 'pending' })
  })

  it('没有对应 tool_use 的 result 挂到上一条 assistant，而不是变成假的用户消息', () => {
    const messages = toUiMessages(
      [row('assistant', [text('呃')]), row('user', [result('ghost')])],
      TOOLS,
    )

    expect(messages).toHaveLength(1)
    expect(messages[0]!.role).toBe('assistant')
    expect(shape(messages[0]!.content)).toEqual(['text', 'tool_result'])
  })

  it('连一条 assistant 都没有时合成一条来安放孤儿 result', () => {
    const orphan = row('user', [result('ghost')])
    const messages = toUiMessages([orphan], TOOLS)

    expect(messages).toHaveLength(1)
    expect(messages[0]!.role).toBe('assistant')
    // id 由来源行推导，是确定性的 —— 用随机值会让 v-for 的 key 每刷新一次就变
    expect(messages[0]!.id).toBe(`merged-${orphan.id}`)
    expect(shape(messages[0]!.content)).toEqual(['tool_result'])
  })

  it('混合行拆开：文本照常成一条用户消息，result 走归属', () => {
    // 当前后端不会这么写，但 content 是自由 JSONB，没有约束禁止
    const messages = toUiMessages(
      [
        row('assistant', [use('t1', 'fs_read_file')]),
        row('user', [text('顺便问一句'), result('t1')]),
      ],
      TOOLS,
    )

    expect(messages.map(m => m.role)).toEqual(['assistant', 'user'])
    expect(shape(messages[0]!.content)).toEqual(['tool_use', 'tool_result'])
    expect(messages[1]!.content).toEqual([text('顺便问一句', 'user')])
  })

  it('空 content 的行保留 —— 截断标记就落在这种空 assistant 里', () => {
    const truncated: ContentBlock = {
      type: 'truncated',
      level: 1,
      maxTokens: 1024,
      reason: 'max_tokens',
    }
    const messages = toUiMessages([row('assistant', [truncated])], TOOLS)

    expect(messages).toHaveLength(1)
    expect(messages[0]!.content[0]).toMatchObject({ type: 'truncated' })
  })

  it('result 行排在属主之前（乱序）也照样归位', () => {
    // created_at 并列时 ORDER BY 的顺序是未定义的，正确性不能依赖它
    const messages = toUiMessages(
      [row('user', [result('t1')]), row('assistant', [use('t1', 'fs_read_file')])],
      TOOLS,
    )

    const owner = messages.find(m => m.role === 'assistant')!
    expect(shape(owner.content)).toEqual(['tool_use', 'tool_result'])
    // 孤块没有被误判成一条用户消息
    expect(messages.filter(m => m.role === 'user' && m.content.length > 0)).toHaveLength(0)
  })

  it('连续同 role 的消息不合并 —— 一气泡一轮', () => {
    const messages = toUiMessages(
      [row('user', [text('第一条')]), row('user', [text('第二条')])],
      TOOLS,
    )
    expect(messages).toHaveLength(2)
  })

  it('真实会话：多轮里只有还没跑完的那一轮停在审批上', () => {
    const messages = toUiMessages(
      [
        row('user', [text('跑一下')]),
        row('assistant', [use('t1', 'camera-studio_add_nodes')]),
        row('user', [result('t1', '节点已加')]),
        row('assistant', [text('好了'), use('t2', 'camera-studio_get_plan')]),
      ],
      TOOLS,
    )

    expect(messages.map(m => m.role)).toEqual(['user', 'assistant', 'assistant'])
    expect(shape(messages[1]!.content)).toEqual(['tool_use', 'tool_result'])
    expect(messages[1]!.content[0]).toMatchObject({ approvalStatus: 'approved' })
    expect(shape(messages[2]!.content)).toEqual(['text', 'tool_use'])
    expect(messages[2]!.content[1]).toMatchObject({
      approvalStatus: 'pending',
      name: 'camera-studio.get_plan',
    })
  })

  it('落库的预览读回驼峰字段（preview_render → previewRender）', () => {
    // 库里 tool_use 块上的预览键是 snake_case（后端 Rust 写的），
    // 重建时要映射到前端用的驼峰字段上，与实时流走 SSE 产出的形状一致。
    const raw = {
      type: 'tool_use',
      id: 't1',
      name: 'fs_read_file',
      input: {},
      preview_render: { kind: 'view', html: '<b>hi</b>' },
      preview_summary: '将写入 1 行',
    } as unknown as ContentBlock

    const messages = toUiMessages([row('assistant', [raw])], TOOLS)
    expect(messages[0]!.content[0]).toMatchObject({
      type: 'tool_use',
      approvalStatus: 'pending',
      previewRender: { kind: 'view', html: '<b>hi</b>' },
      previewSummary: '将写入 1 行',
    })
  })
})
