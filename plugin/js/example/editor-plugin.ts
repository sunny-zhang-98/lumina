/**
 * 一个最小的编辑器插件 —— 同时也是 SDK 的活文档。
 *
 * 跑起来（先在 `plugin/js/` 里 `pnpm build`）：
 *
 * ```sh
 * AGENT_PLUGIN_TOKEN=… node --experimental-strip-types example/editor-plugin.ts
 * ```
 *
 * 它做两件互相对照的事：
 *
 * * 一个**工具** `insert_text` —— 模型主动调，有入参、有结果
 * * 一个**状态** `cursor` —— 模型不调，系统每轮自动取回来注入上下文
 *
 * 这两者的区别就是整个 v2 的核心：**工具是模型伸手去够，状态是我们递到它眼前。**
 */

import { ToolError, definePlugin } from '@agent/plugin-sdk'

// 假装这些是编辑器里的真实状态
let cursor = { line: 1, col: 1 }
let readOnly = false
const lines = ['// 示例文件', '', '']

const plugin = definePlugin({
  id: 'editor',
  label: 'example.ts',
  version: '0.1.0',

  tools: {
    /**
     * 在光标处插入文本。
     *
     * `description` 是**给模型看的**，它决定模型会不会用、用得对不对。写清楚
     * 「什么时候该用」，而不只是「这个函数做什么」。
     */
    insert_text: {
      chineseName: '插入文本',
      // 面板分组。**只影响展示** —— 不进工具名、不进发给模型的请求，
      // 所以以后改这里不会让任何人在角色里存的工具白名单失效。
      // 面板取第一段（`文本编辑`）作标题，第二段（`插入`）决定组内次序。
      group: '文本编辑.插入',
      description: '在当前光标所在行的下面插入一行文本。只在用户明确要求修改文件内容时使用。',
      parameters: {
        type: 'object',
        properties: {
          text: { type: 'string', description: '要插入的整行内容，不要带换行符' },
        },
        required: ['text'],
      },
      async run({ text }, ctx) {
        if (readOnly) {
          // 业务失败。这句话会**原样**进模型的上下文 —— 所以要写成模型看了
          // 能自己纠正的话，而不是一句给日志看的错误码。
          throw new ToolError('这个文件是只读的，无法插入内容。请先让用户解除只读。', 'READONLY')
        }

        const insertedAt = cursor.line
        lines.splice(cursor.line, 0, String(text))
        cursor = { line: cursor.line + 1, col: 1 }

        // 状态变了就推一把，让系统那边有一份兜底快照（`get()` 超时时还能显示）
        plugin.pushState({ cursor })

        // 回给模型的话。带上 `ctx.sessionId` 只是为了演示它可用 ——
        // 真实的插件可以用它区分「哪个会话在操作我」。
        return `已在第 ${insertedAt} 行插入。当前光标在第 ${cursor.line} 行。（会话 ${ctx.sessionId.slice(0, 8)}）`
      },
    },

    /** 演示「富视图」：结果不只是一句话，还可以带一段沙箱渲染的 HTML。 */
    show_file: {
      chineseName: '查看文件',
      // 与上面同一个第一段 → 面板里合成同一组「文本编辑」，
      // 但 `.查看` 排在 `.插入` 之后
      group: '文本编辑.查看',
      description: '把当前文件的全部内容展示给用户看。',
      parameters: { type: 'object', properties: {} },
      run() {
        return {
          result: `当前文件共 ${lines.length} 行`,
          render: {
            kind: 'view' as const,
            html:
              '<pre style="margin:0;font:12px/1.6 ui-monospace,monospace">' +
              lines.map((l, i) => `${i + 1}  ${escapeHtml(l)}`).join('\n') +
              '</pre>',
          },
        }
      },
    },
  },

  states: {
    /**
     * 光标位置。
     *
     * **要快** —— 系统给 `state.get` 的超时是 500ms，而且每一轮对话都会调用它。
     * 读内存里的变量，别在这里做 I/O。
     *
     * `description` 同样是给模型看的：它决定模型能不能理解「42」这个数字意味着什么。
     */
    cursor: {
      chineseName: '光标位置',
      description: '编辑器里当前光标的行列位置。插入内容前应当先确认它。',
      schema: {
        type: 'object',
        properties: {
          line: { type: 'integer', description: '行号，从 1 开始' },
          col: { type: 'integer', description: '列号，从 1 开始' },
        },
      },
      get: () => cursor,
    },

    /** 返回 `undefined` = 此刻没有值。系统会把它标成「不可用」，而不是当成错误。 */
    selection: {
      chineseName: '选中内容',
      description: '用户当前选中的文本。没有选中任何东西时这个状态没有值。',
      schema: { type: 'string' },
      get: () => undefined,
    },
  },
})

plugin.on('status', ({ status, reason }) => {
  console.log(`[editor] ${status}（${reason}）`)
})
plugin.on('registered', (result) => {
  console.log(`[editor] 已注册：${result.registered.join('、') || '（无）'}`)
  if (result.rejected.length > 0) {
    console.warn('[editor] 被拒的条目：', result.rejected)
  }
})
plugin.on('error', (error) => {
  console.error('[editor] 出错：', error.message)
})
plugin.on('invoked', ({ tool, input, ctx }) => {
  console.log(`[editor] 被调用 ${tool}`, input, `（实例 ${ctx.instanceId}）`)
})

const url = process.env.AGENT_PLUGIN_URL ?? 'ws://127.0.0.1:3000/api/plugin-ws'
const token = process.env.AGENT_PLUGIN_TOKEN

if (!token) {
  console.error('请设置 AGENT_PLUGIN_TOKEN（服务端的 PLUGIN_REGISTER_TOKEN）')
  process.exit(1)
}

plugin.connect({ url, token })

// 演示 `instance.update`：文件改名了，实例身份不变，只是显示名变了
setTimeout(() => plugin.setLabel('renamed.ts'), 5000)

function escapeHtml(s: string): string {
  return s.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c] ?? c)
}
