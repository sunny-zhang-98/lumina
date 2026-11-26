import * as vscode from 'vscode'

/**
 * 状态的取值与推送。
 *
 * 两条硬约束（见插件协议 `state.get` 的 500ms 超时）：
 *
 * 1. **`get()` 只读内存**，不碰磁盘、不等异步 —— 每轮对话都会被调用
 * 2. 值的形状要稳定，字段缺省不要报错：没有活动编辑器是常态，不是异常
 */

/** 状态 key（协议里的局部名，完整名是 `vscode.<key>`）。 */
export const STATE = {
  selection: 'selection',
  workspace: 'workspace',
} as const

/**
 * 当前选区。
 *
 * 用 `position`（行/列都是 0-based）而不是 offset —— 后者对模型没有意义，
 * 它要的是「第几行」。
 */
export interface SelectionState {
  file: string
  /** workspace 相对路径，模型据此知道该打开哪个文件 */
  relativePath: string
  language: string
  /** 光标位置（0-based） */
  line: number
  column: number
  /** 有选区时为选区的首尾行（0-based，含两端）；无选区时等于光标行 */
  startLine: number
  endLine: number
  /** 选中的文本。截断到 2000 字符 —— 全选一个文件塞进上下文是灾难 */
  text?: string
  /** 文件有未保存修改 */
  dirty: boolean
}

export function readSelection(): SelectionState | undefined {
  const editor = vscode.window.activeTextEditor
  if (!editor) return undefined

  const doc = editor.document
  const sel = editor.selection
  const text = editor.document.getText(sel)

  return {
    file: doc.fileName,
    relativePath: vscode.workspace.asRelativePath(doc.uri, false),
    language: doc.languageId,
    line: sel.active.line,
    column: sel.active.character,
    startLine: sel.start.line,
    endLine: sel.end.line,
    // 空白选区（只有光标）时不给 text —— 给个空串会让模型以为「选中了但内容是空的」
    text: sel.isEmpty ? undefined : text.slice(0, 2000),
    dirty: doc.isDirty,
  }
}

export interface WorkspaceState {
  /** 打开的文件夹（多根工作区取第一个）。没开文件夹时缺省 */
  root?: string
  /** 全部根目录，多根工作区时用 */
  roots: string[]
  name?: string
}

export function readWorkspace(): WorkspaceState {
  const folders = vscode.workspace.workspaceFolders ?? []
  return {
    root: folders[0]?.uri.fsPath,
    roots: folders.map((f) => f.uri.fsPath),
    name: vscode.workspace.name,
  }
}
