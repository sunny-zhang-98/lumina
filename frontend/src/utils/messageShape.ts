import { splitToolResultContent } from '@/api/chat'
import type { ContentBlock, DbMessage, Message, ToolDef, ToolUseBlock } from '@/api/chat'
import { plainBlock, textBlock } from '@/utils/markdown'

/**
 * 把数据库里的消息行还原成 UI 的形状。
 *
 * 为什么需要这一步：同一次对话在系统里有**两套形状**。
 *
 * | | tool_result 在哪 | tool_use 叫什么 |
 * |---|---|---|
 * | 实时流（`useChatStream`） | 产生它的那条 assistant 气泡里 | 内部名 `fs.read_file` |
 * | 数据库 | 单独一行 `role='user'` 的消息 | API 名 `fs_read_file` |
 *
 * 两个差异都是**传输层约束**的产物，不是给界面看的：
 * Anthropic API 要求 tool_result 跟在 user turn 里回来；模型又不接受 `a.b`
 * 形式的工具名，所以发给它之前把点号换成了下划线。
 *
 * 历史重建如果不做这次转换，界面就会和实时流对不上，具体表现为刷新后：
 * 已完成工具仍显示「需要确认」（在单条 assistant 消息里找不到它的 result）、
 * 工具名显示成 `fs_read_file`、富视图因查不到模板而丢失、多出一堆「你」气泡
 * 的工具返回气泡。所以：**这里产出什么形状，`useChatStream` 就必须产出什么形状**，
 * 两边是有意对齐的。
 */

/**
 * `api_name` → 内部名。**正向**构造，不做任何字符串猜测。
 *
 * 别想着把 `_` 换回 `.`：`gitlab.create_issue` 的 API 名是
 * `gitlab_create_issue`，反向替换会拼成 `gitlab.create.issue`。
 * 映射的单射性由后端注册期的命名约束与 `ApiNameConflict` 保证。
 */
export function buildToolNameIndex(tools: ToolDef[]): Map<string, string> {
  const index = new Map<string, string>()
  for (const tool of tools) {
    if (tool.api_name) index.set(tool.api_name, tool.name)
  }
  return index
}

function isToolResult(block: ContentBlock): boolean {
  return block.type === 'tool_result'
}

/**
 * 把库里的一条 `tool_result` 归一成 UI 的形状：`content` 一律是字符串，
 * 图片单独放 `images`（只有 asset_id）。
 *
 * 库里的 `content` 是自由 JSONB，两种形态都可能出现 —— 字符串（绝大多数工具，
 * 以及全部历史数据）和块数组（带图的工具结果）。
 *
 * 这里用 `unknown` 强转读 `content`：`DbMessage.content` 的类型声明假设了
 * `tool_result.content: string`，而实际可能是数组。**归一之后**类型才对得上，
 * 所以这是唯一允许绕过类型系统的地方，绕完立刻恢复。
 */
function normalizeToolResult(block: ContentBlock): ContentBlock {
  // 只有 tool_result 带 `content` 字段；别的块原样返回，别去猜。
  if (block.type !== 'tool_result') return block
  const { content, images } = splitToolResultContent(
    (block as unknown as { content?: unknown }).content,
  )
  const next = { ...block, content }
  if (images.length > 0) next.images = images
  return next
}

function toMessage(row: DbMessage, content: ContentBlock[]): Message {
  return {
    id: row.id,
    role: row.role as Message['role'],
    content,
    timestamp: new Date(row.created_at).getTime(),
    action: row.action ?? null,
    summarize_text: row.summarize_text ?? null,
    branch: row.branch ?? null,
    step_id: row.step_id ?? null,
    // 三次 `?? 0` 不是防御性编程：旧数据的 usage 列可能缺失，漏进 undefined
    // 会让整条 chip 算出 NaN。缺字段就是「没拿到 usage」，当作 0。
    usage: {
      input_tokens: row.input_tokens ?? 0,
      output_tokens: row.output_tokens ?? 0,
      cache_read_input_tokens: row.cache_read_input_tokens ?? 0,
      cache_creation_input_tokens: row.cache_creation_input_tokens ?? 0,
    },
  }
}

/** 一条被摘出来的 tool_result 行，等着第二趟送回它的属主气泡。 */
interface PendingResult {
  row: DbMessage
  blocks: ContentBlock[]
  /** 该行原本会落在 `messages` 的哪个下标 —— 兜底找「后继 assistant」时用 */
  at: number
  /** 该行之前最近的一条 assistant 气泡 —— 兜底的第一选择 */
  preceding: Message | null
}

/**
 * 第二趟里挂不上属主的 result，退而求其次找一条 assistant 气泡安放。
 *
 * 绝不丢，也**绝不留在 `role='user'`** —— 那会渲染成一个假的「你」气泡，
 * 还会在消息目录里诈尸。
 */
function findFallbackHome(
  pending: PendingResult,
  messages: Message[],
): Message | null {
  if (pending.preceding) return pending.preceding
  for (let i = pending.at; i < messages.length; i++) {
    const msg = messages[i]
    if (msg?.role === 'assistant') return msg
  }
  return null
}

export function toUiMessages(rows: DbMessage[], tools: ToolDef[]): Message[] {
  const nameIndex = buildToolNameIndex(tools)

  const messages: Message[] = []
  const pending: PendingResult[] = []
  /** tool_use id → 承载它的那条 assistant 气泡 */
  const owner = new Map<string, Message>()
  let lastAssistant: Message | null = null

  // ── 第一趟：建骨架，顺带把 tool_use 的名字翻回内部名 ──
  for (const row of rows) {
    const results: ContentBlock[] = []
    const rest: ContentBlock[] = []
    for (const block of row.content) {
      // 只有非 assistant 行里的 tool_result 才是那个 API 约束的产物。
      //
      // **归一必须在这里做**：这些块直接进 `pending`，第二趟只把它们挂回属主，
      // 不再经过 `rest.map` 那条路。只在 `rest` 里归一的话，纯 tool_result
      // 行（带图工具结果的实际形态）会漏掉，展示层就拿不到 `images`。
      if (row.role !== 'assistant' && isToolResult(block)) results.push(normalizeToolResult(block))
      else rest.push(block)
    }

    // 纯 tool_result 的行不产出气泡（实时流里它也在 assistant 气泡内）。
    // 混有别的块时（当前后端不会产生，但 content 是自由 JSONB，没有约束禁止）
    // 那些块照常成一条消息，不丢；空 content 的行同样保留。
    if (rest.length > 0 || results.length === 0) {
      const msg = toMessage(
        row,
        rest.map(block => {
          if (block.type === 'tool_use') {
            // 查不到就保留原值：插件离线时它的工具不在 /api/tools 里，
            // 此时只是名字难看一点，不该崩，也不该把块丢掉。
            const next: ToolUseBlock = {
              ...block,
              name: nameIndex.get(block.name) ?? block.name,
            }
            // 预览**已落库**（随 tool_use 块存）。库里是 snake_case，读回来补到
            // 驼峰字段上，与实时流产出的形状对齐 —— 实时流的预览走 SSE 事件，
            // 键本就是驼峰（见 `useChatStream.onToolApprovalRequired`）。
            const raw = block as {
              preview_data?: unknown
              danger?: boolean
              policy_note?: string
            }
            if (raw.preview_data !== undefined) next.previewData = raw.preview_data
            if (raw.danger) next.danger = true
            if (raw.policy_note) next.policyNote = raw.policy_note
            return next
          }
          // 库里只存原始文本、没有预渲染的 html —— 在这里补上，与实时流产出
          // 同一种形状：assistant 走 markdown，user 原样（见 `plainBlock`）。
          if (block.type === 'text') {
            return row.role === 'assistant' ? textBlock(block.text) : plainBlock(block.text)
          }
          // 带图的工具结果，库里 `content` 是块数组。归一成
          // 「`content` 文本 + `images`」，让展示层只面对一种形状。
          if (block.type === 'tool_result') {
            return normalizeToolResult(block)
          }
          return block
        }),
      )
      messages.push(msg)

      if (msg.role === 'assistant') {
        for (const block of msg.content) {
          if (block.type === 'tool_use') owner.set(block.id, msg)
        }
        lastAssistant = msg
      }
    }

    if (results.length > 0) {
      pending.push({ row, blocks: results, at: messages.length, preceding: lastAssistant })
    }
  }

  // ── 第二趟：把 result 送回属主 ──
  // 刻意分成两趟而不是边扫边挂：这样正确性就不依赖 result 行与 assistant 行的
  // 相对顺序（`ORDER BY created_at` 并列时顺序是未定义的），乱序也照样对。
  const resolved = new Set<string>()

  for (const item of pending) {
    const orphans: ContentBlock[] = []
    for (const block of item.blocks) {
      if (block.type !== 'tool_result') continue
      const target = owner.get(block.tool_use_id)
      if (!target) {
        orphans.push(block)
        continue
      }
      // 追加到末尾，而不是插在 tool_use 后面 —— 实时流也是这么 append 的，
      // 于是两边得到同一个序列 [text, tuA, tuB, trA, trB]。
      target.content.push(block)
      resolved.add(block.tool_use_id)
      const call = target.content.find(
        b => b.type === 'tool_use' && b.id === block.tool_use_id,
      )
      // 有结果即已处理；但「拒绝/中断」返回的结果是错误，应显示为已拒绝而非
      // 已确认 —— 否则刷新后拒绝过的工具会假装执行成功了。
      if (call?.type === 'tool_use')
        call.approvalStatus = block.is_error === true ? 'denied' : 'approved'
    }

    if (orphans.length === 0) continue
    let home = findFallbackHome(item, messages)
    if (!home) {
      // 连一条 assistant 气泡都没有（数据损坏到极致）。合成一条来安放，
      // id 取确定性值 —— 用随机值会让 v-for 的 key 每刷新一次就变。
      // 它**只承载孤儿 result，绝不承载 tool_use**，否则会有人拿这个合成 id
      // 去调审批接口，后端 find_by_id 必然 404。
      home = {
        id: `merged-${item.row.id}`,
        role: 'assistant',
        content: [],
        timestamp: new Date(item.row.created_at).getTime(),
      }
      messages.push(home)
    }
    home.content.push(...orphans)
  }

  // ── 第三趟：没有 result 认领的 tool_use 就是真的停在审批上 ──
  // 这正是「用户中断在审批前」的会话刷新后仍能显示确认按钮的原因 —— 别顺手删了。
  //
  // 预览此时**已在块上**（第一趟读自落库的 `preview_render`）。`refetchPreviews`
  // 只是旧数据兜底：落库前存下的历史没有预览字段，那种才需要重新问插件。
  for (const msg of messages) {
    if (msg.role !== 'assistant') continue
    for (const block of msg.content) {
      if (block.type === 'tool_use' && !resolved.has(block.id)) {
        block.approvalStatus = 'pending'
      }
    }
  }

  return messages
}
