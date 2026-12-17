/**
 * `@lumina-harness/plugin` —— 用 JS/TS 给 agent 写外部插件。
 *
 * 你只声明「有哪些工具」以及它们的回调，连接、握手、报备、`id` 配对、
 * 掉线重连全由 SDK 负责 —— **不用碰 WebSocket**。
 *
 * ```ts
 * import { definePlugin, ToolError } from '@lumina-harness/plugin'
 *
 * const plugin = definePlugin({
 *   id: 'editor',
 *   label: 'a.ts',
 *   tools: {
 *     insert_text: {
 *       chineseName: '插入文本',
 *       description: '在当前光标处插入文本。',
 *       parameters: {
 *         type: 'object',
 *         properties: { text: { type: 'string' } },
 *         required: ['text'],
 *       },
 *       async run({ text }, ctx) {
 *         if (readOnly) throw new ToolError('当前文件是只读的，无法插入', 'READONLY')
 *         return `已在第 ${line} 行插入`
 *       },
 *     },
 *   },
 * })
 *
 * plugin.connect({ url: 'ws://localhost:3000/api/plugin-ws', token })
 * ```
 *
 * 协议细节见 `plugin/protocol/plugin-protocol-v2.md`。
 */

export { definePlugin, Plugin, ToolError } from './plugin'
export type {
  ConnectOptions,
  PluginConfig,
  PluginEvent,
  ToolContext,
  ToolDefinition,
  ToolReturn,
} from './plugin'

export { PluginRequestError } from './connection'
export type { ConnectionStatus } from './connection'

export { PROTOCOL_VERSION, closeCode, method } from './protocol'
export type {
  InvokeContext,
  InvokeResult,
  RejectedItem,
  RegisterResult,
  Render,
} from './protocol'
