// 历史消息候选：输入框 `#` 的补全来源。后端见 `src/api/history.rs`。
//
// 指令库（`/api/instructions*`）已删除，候选只剩「我发过的话」。

import { req } from './client'

export interface HistoryText {
  text: string
}

/** 历史 user 消息正文候选（按出现次数倒序）。 */
export const suggestUserTexts = (q: string, limit = 10) =>
  req<HistoryText[]>(
    `/api/history/user?q=${encodeURIComponent(q)}&limit=${limit}`,
  )
