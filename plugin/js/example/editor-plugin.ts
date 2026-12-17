/**
 * 一个最小的编辑器插件 —— 同时也是 SDK 的活文档。
 *
 * 跑起来（先在 `plugin/js/` 里 `pnpm build`）：
 *
 * ```sh
 * AGENT_PLUGIN_TOKEN=… node --experimental-strip-types example/editor-plugin.ts
 * ```
 *
 * 它演示两件事：
 *
 * * 一个**动作工具** `insert_text` —— 模型主动调，会改动编辑器
 * * 一个**观察工具** `get_value` —— 同样是模型主动调，只读、返回值
 *
 * v2 没有「状态」这个概念了：要看得见什么，就写一个工具让模型去问。
 */

import { ToolError, definePlugin } from '@lumina-harness/plugin'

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

    /**
     * 读当前光标位置。
     *
     * v2 没有「状态」，要观察什么就写一个工具让模型自己问 —— 这样它有明确的入参
     * 和返回值，也走同一套放行与审计，不用另开一条通道。
     */
    get_cursor: {
      chineseName: '读取光标',
      group: '文本编辑.查看',
      description: '读取编辑器当前光标的行列位置。插入内容前可以先调用它确认位置。',
      parameters: { type: 'object', properties: {} },
      run() {
        return { result: JSON.stringify(cursor) }
      },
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
