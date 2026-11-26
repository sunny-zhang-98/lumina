// 经验系统前端的共用小工具。对应原版后端注入的 STATUS_ICON / CONCLUSION_ICON
// 和 EJS 模板里的各种格式化。

/** 结论状态图标。对应原版 `CONCLUSION_ICON`。 */
export const CONCLUSION_ICON: Record<string, string> = {
  unverified: '⬜',
  verified: '✅',
}

export function conclusionIcon(status: string): string {
  return CONCLUSION_ICON[status] ?? '⬜'
}

export const CONCLUSION_STATUS_LABEL: Record<string, string> = {
  unverified: '未验证',
  verified: '已验证',
}

/** 目标状态图标。open / doing / done / dropped。 */
export const GOAL_ICON: Record<string, string> = {
  open: '⚪',
  doing: '🟡',
  done: '🟢',
  dropped: '⚫',
}

export const GOAL_STATUS_LABEL: Record<string, string> = {
  open: '未开始',
  doing: '进行中',
  done: '已完成',
  dropped: '已放弃',
}

/** 目标状态色：灰=未开始，蓝=进行中，绿=完成，黄=放弃。图节点与列表共用。 */
export const GOAL_STATUS_COLOR: Record<string, string> = {
  open: 'var(--ds-text-dim)',
  doing: 'var(--ds-primary, #4f8cff)',
  done: 'var(--ds-success)',
  dropped: 'var(--ds-warning)',
  planned: 'var(--ds-text-dim)',
}

export function goalIcon(status: string): string {
  return GOAL_ICON[status] ?? '⚪'
}

/** 把匹配分/相关度转成百分比字符串，如 0.923 → "92%"。对应原版 `(score*100).toFixed(0)}%`。 */
export function pct(score: number): string {
  return `${(score * 100).toFixed(0)}%`
}

/** 截断描述文本。对应原版 `description.slice(0, 80) + '...'`。 */
export function truncate(text: string, max = 80): string {
  if (!text) return ''
  return text.length > max ? text.slice(0, max) + '...' : text
}

/** 逗号/中文逗号分隔的标签串 → 数组。对应原版 `parseTags`。 */
export function parseTags(input: string): string[] {
  return input
    .split(/[,，]/)
    .map((t) => t.trim())
    .filter(Boolean)
}
