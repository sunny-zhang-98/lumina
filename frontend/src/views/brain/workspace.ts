/**
 * 模拟文件编辑工作区（纯内存，不碰磁盘）
 *
 * 全局只有一份文件，没有名字。
 *   read(start, end)  读第 start~end 行（1-based）
 *   edit(old, new)    把文件里唯一的 old 换成 new
 */

/** 工具统一返回结构：ok 表示成功与否，text 给模型看的文本 */
export interface ToolResult {
  ok: boolean
  text: string
}

function okResult(text: string): ToolResult {
  return { ok: true, text }
}

function errResult(text: string): ToolResult {
  return { ok: false, text }
}

let text = ''

const KEY = 'brain.workspace.text'

/** 启动时恢复上次内容（没有就空） */
try {
  text = localStorage.getItem(KEY) ?? ''
} catch { /* 隐私模式等读不到就当空 */ }

function persist(): void {
  try { localStorage.setItem(KEY, text) } catch { /* 存不进就算了 */ }
}

export function getText(): string {
  return text
}

export function setText(next: string): void {
  text = next
  persist()
}

/** read(start, end)：1-based 闭区间，越界自动裁剪 */
export function toolRead(start = 1, end = start + 40): ToolResult {
  const lines = text.split('\n')
  const s = Math.max(1, start)
  const e = Math.min(lines.length, end)
  if (s > e) return errResult(`错误：行号越界 ${start}-${end}（共 ${lines.length} 行）`)
  return okResult(lines.slice(s - 1, e).map((t, i) => `${s + i}| ${t}`).join('\n'))
}

/** edit(old, new)：old 必须唯一出现 */
export function toolEdit(old: string, next: string): ToolResult {
  const first = text.indexOf(old)
  if (first < 0) return errResult('错误：old 在文件里找不到，请先 read 确认原文')
  if (text.indexOf(old, first + 1) >= 0) return errResult('错误：old 出现多次，请给出更长的唯一片段')
  const line = text.slice(0, first).split('\n').length
  text = text.slice(0, first) + next + text.slice(first + old.length)
  persist()
  return okResult(`成功：第 ${line} 行已替换`)
}

/** write(content)：只在文件为空时写入整份内容 */
export function toolWrite(content: string): ToolResult {
  if (text.length > 0) return errResult('错误：文件已有内容，请用 edit 修改，或先清空')
  text = content
  persist()
  return okResult('成功：文件已写入')
}

/** grep(pattern, opts)：在文件里搜子串，返回命中的行号与内容 */
export function toolGrep(pattern: string, opts?: { max?: number; ignoreCase?: boolean }): ToolResult {
  if (!pattern) return errResult('错误：pattern 不能为空')
  const max = Math.max(1, opts?.max ?? 50)
  const ci = opts?.ignoreCase ?? true
  const needle = ci ? pattern.toLowerCase() : pattern
  const lines = text.split('\n')
  const hits: string[] = []
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i] ?? ''
    const hay = ci ? raw.toLowerCase() : raw
    if (!hay.includes(needle)) continue
    const shown = raw.length > 200 ? raw.slice(0, 200) + '…（本行已截断）' : raw
    hits.push(`${i + 1}| ${shown}`)
    if (hits.length >= max) break
  }
  if (!hits.length) return okResult('(无匹配行)')
  const tail = hits.length >= max ? `\n…（已达上限 ${max} 条，可调大 max 或缩小 pattern）` : ''
  return okResult(hits.join('\n') + tail)
}

/** 重置工作区 */
export function resetWorkspace(): void {
  text = ''
  persist()
}
