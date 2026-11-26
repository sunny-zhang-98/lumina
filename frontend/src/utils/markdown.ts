import MarkdownIt from 'markdown-it'
import type { ContentBlock } from '@/api/chat'

const md = new MarkdownIt({
  html: false,
  breaks: true,
  linkify: true,
  typographer: true,
})

export function renderMarkdown(text: string): string {
  return md.render(text)
}

/** 消息里走 markdown 渲染的文本块。 */
export type TextBlock = Extract<ContentBlock, { type: 'text' }>

/**
 * assistant 的文本块：**渲染好**的 markdown。
 *
 * 展示层只读 `html`，从不回读 `text` 去重渲染 —— 所以文本和它的 HTML 必须在
 * 同一个地方一起产生：谁改了 `text`，谁就得顺手把 `html` 刷新（流式追加在
 * `useChatStream.onTextDelta` 里）。
 */
export function textBlock(text: string): TextBlock {
  return { type: 'text', text, html: md.render(text) }
}

/**
 * user 的文本块：转义后**原样**显示，不做 markdown 解析。
 *
 * 用户会往里贴代码、贴 markdown 源码，那些是**字面内容**，渲染出来就是错的
 * （``` 会吞掉一段、`#` 会变成标题）。所以这里只转义、不解析 —— `html` 仍是
 * 预渲染好的字段，只是产出的是安全的纯文本。换行由 `.plain-text` 的
 * `white-space: pre-wrap` 负责，不靠 markdown 的 `<br>`。
 */
export function plainBlock(text: string): TextBlock {
  return { type: 'text', text, html: md.utils.escapeHtml(text) }
}
