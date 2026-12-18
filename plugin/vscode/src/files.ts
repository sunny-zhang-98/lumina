import * as vscode from 'vscode'
import { ToolError } from '@lumina-harness/plugin'
import {
  applyEditWith,
  previewWith,
  resolvePath,
  type Transform,
} from './edit'

/**
 * 文件级工具：打开 / 新建 / 删除 / 追加 / 正则替换。
 *
 * 写操作一律走 `applyEditWith` —— 复用 `edit.ts` 那条「开 diff → 用户点按钮 → 落盘」
 * 的链路，而不是各自写一套。理由和 `apply_edit` 一样：模型改文件这件事必须让人看见，
 * 而且写完要落在**编辑器**上（用户可能有未保存修改），不能绕过去直接写盘。
 */

// ── 打开文件 ────────────────────────────────────────────────────────────

export interface OpenFileArgs {
  /** workspace 相对路径 */
  path: string
  /** 0-based 行号。配 `text` 一起用做双重校验；单独给则只定位 */
  line?: number
  /**
   * 该行的**特征内容**（子串即可）。
   *
   * 和 `line` 一起构成双重校验：行号对不上内容时，会在附近重新找。模型给的行号
   * 常常基于另一版文件，光信行号会把它带到错误的位置 —— 有了内容锚点，偏差能纠正，
   * 找不到才报错。
   */
  text?: string
  /** 选中范围：从 `line` 起连续 `selectLines` 行。缺省 0 = 只放光标不选 */
  selectLines?: number
}

/** 行号与内容对不上时，在附近多大范围内重新找。 */
const SEARCH_RADIUS = 200

/**
 * 在编辑器里打开文件，并把光标 / 选区落到指定位置。
 *
 * 已经是打开状态的文档会直接被激活 —— `showTextDocument` 传 `Uri` 时 VSCode
 * 自己就会复用已有页签，不需要我们查一遍。
 */
export async function openFile(args: OpenFileArgs): Promise<string> {
  const path = requirePath(args.path)
  const uri = resolvePath(path)

  let exists = true
  try {
    await vscode.workspace.fs.stat(uri)
  } catch {
    exists = false
  }
  if (!exists) throw new ToolError(`文件 \`${path}\` 不存在`, 'NOT_FOUND')

  const doc = await vscode.workspace.openTextDocument(uri)
  const editor = await vscode.window.showTextDocument(doc, { preview: false })

  const line = typeof args.line === 'number' && args.line >= 0 ? args.line : undefined
  const anchor = typeof args.text === 'string' && args.text !== '' ? args.text : undefined
  const selectLines = Math.max(0, Math.floor(args.selectLines ?? 0))

  let target: number | undefined
  let note = ''

  if (line !== undefined && anchor !== undefined) {
    // 双重校验：行号对且该行含锚点 → 直接用；否则在附近找锚点。
    target = locate(doc, line, anchor)
    if (target === undefined) {
      throw new ToolError(
        `第 ${line} 行附近找不到内容 \`${anchor}\`。文件可能已改动，` +
          `请重新读取后再确认行号`,
        'ANCHOR_NOT_FOUND',
      )
    }
    if (target !== line) {
      note = `（内容在第 ${target} 行，已按内容定位）`
    }
  } else if (line !== undefined) {
    // 只有行号：越界就夹到末尾，不报错 —— 停到最近的位置比整个调用失败有用
    target = Math.min(line, Math.max(doc.lineCount - 1, 0))
  } else if (anchor !== undefined) {
    // 只有内容：全文找第一处
    target = findLine(doc, 0, doc.lineCount - 1, anchor)
    if (target === undefined) {
      throw new ToolError(`文件里找不到内容 \`${anchor}\``, 'ANCHOR_NOT_FOUND')
    }
  }

  if (target !== undefined) {
    const start = new vscode.Position(target, 0)
    const endLine = selectLines > 0
      ? Math.min(target + selectLines - 1, doc.lineCount - 1)
      : target
    const end = selectLines > 0
      ? new vscode.Position(endLine, doc.lineAt(endLine).text.length)
      : start

    editor.selection = new vscode.Selection(start, end)
    editor.revealRange(
      new vscode.Range(start, end),
      vscode.TextEditorRevealType.InCenterIfOutsideViewport,
    )
  }

  const where = target === undefined ? '' : `，光标在第 ${target} 行`
  const selection = selectLines > 1 ? `（已选中 ${selectLines} 行）` : ''
  return `已打开 ${path}（${doc.lineCount} 行${where}${selection}）${note}`
}

/**
 * 行号优先、内容校正的定位。
 *
 * 先看给定行是否命中；没命中就在 `SEARCH_RADIUS` 内找。取**离原行号最近**的命中，
 * 而不是第一处 —— 同名内容常有重复，就近的那个最可能对。
 */
function locate(doc: vscode.TextDocument, line: number, anchor: string): number | undefined {
  const safe = Math.min(line, Math.max(doc.lineCount - 1, 0))
  if (doc.lineAt(safe).text.includes(anchor)) return safe

  const from = Math.max(0, safe - SEARCH_RADIUS)
  const to = Math.min(doc.lineCount - 1, safe + SEARCH_RADIUS)

  let best: number | undefined
  for (let i = from; i <= to; i++) {
    if (!doc.lineAt(i).text.includes(anchor)) continue
    if (best === undefined || Math.abs(i - safe) < Math.abs(best - safe)) best = i
  }
  return best
}

function findLine(
  doc: vscode.TextDocument,
  from: number,
  to: number,
  anchor: string,
): number | undefined {
  for (let i = from; i <= to; i++) {
    if (doc.lineAt(i).text.includes(anchor)) return i
  }
  return undefined
}

// ── 创建文件 ────────────────────────────────────────────────────────────

export interface CreateFileArgs {
  path: string
  /** 初始内容。缺省建一个空文件 */
  content?: string
  /** 自动创建父目录，默认 false */
  mkdir?: boolean
}

/**
 * 新建文件 —— **preview 阶段**：把「若创建会是什么样」摆出来。
 *
 * 有内容 → 开 diff（左边是空的虚拟文档）；空文件没 diff 可看 → 返回一份纯数据
 * （前端按 JSON 展示）。
 */
export async function previewCreate(args: CreateFileArgs): Promise<unknown> {
  const path = requirePath(args.path)
  const uri = resolvePath(path)
  if (await exists(uri)) {
    throw new ToolError(`文件 \`${path}\` 已存在，不能重复创建`, 'ALREADY_EXISTS')
  }
  const content = args.content ?? ''
  if (content === '') return { path, content: '', empty: true }

  await previewWith(path, () => content, undefined, undefined, 'Create')
  return { path, content }
}

/**
 * 新建文件。
 *
 * 已存在就报错 —— 这是 `create_file` 和 `append_file`/`apply_edit` 的全部区别，
 * 也是唯一能防住「以为在新建、其实在覆盖」的地方。
 *
 * 审批在 preview 阶段完成（diff / 空文件确认），这里只管落盘。
 */
export async function createFile(args: CreateFileArgs): Promise<string> {
  const path = requirePath(args.path)
  const uri = resolvePath(path)
  const content = args.content ?? ''

  if (await exists(uri)) {
    throw new ToolError(`文件 \`${path}\` 已存在，不能重复创建`, 'ALREADY_EXISTS')
  }

  if (args.mkdir) {
    const parent = vscode.Uri.joinPath(uri, '..')
    await vscode.workspace.fs.createDirectory(parent)
  }

  if (content !== '') {
    // 先建空的，再走「改写」这条落盘链 —— 预览阶段已经在左边摆过 diff 了。
    await createEmpty(uri, path)
    const transform: Transform = () => content
    return applyEditWith(path, transform)
  }

  await createEmpty(uri, path)
  return `已创建空文件 ${path}`
}

async function createEmpty(uri: vscode.Uri, path: string): Promise<void> {
  try {
    await vscode.workspace.fs.writeFile(uri, new Uint8Array())
  } catch (e) {
    throw new ToolError(
      `无法创建 \`${path}\`：目录可能不存在（试试 mkdir），或没有写权限`,
      'CREATE_FAILED',
    )
  }
}

// ── 删除文件 ────────────────────────────────────────────────────────────

export interface DeleteFileArgs {
  path: string
}

/**
 * 删除文件 —— **preview 阶段**：返回要删的文件信息（没有 diff 可看）。
 */
export async function previewDelete(args: DeleteFileArgs): Promise<unknown> {
  const path = requirePath(args.path)
  const uri = resolvePath(path)
  let stat: vscode.FileStat
  try {
    stat = await vscode.workspace.fs.stat(uri)
  } catch {
    throw new ToolError(`文件 \`${path}\` 不存在`, 'NOT_FOUND')
  }
  if (stat.type === vscode.FileType.Directory) {
    throw new ToolError(`\`${path}\` 是目录，本工具只能删除文件`, 'IS_DIRECTORY')
  }
  return { path, size: stat.size, action: 'delete' }
}

/**
 * 删除文件 —— **进回收站**，不是真删。
 *
 * 模型删错文件是常见事故，`useTrash` 让用户在系统回收站里还能捞回来。
 * 不用 `recursive`：这是「删文件」工具，删目录需要用户自己去做。
 */
export async function deleteFile(args: DeleteFileArgs): Promise<string> {
  const path = requirePath(args.path)
  const uri = resolvePath(path)

  let stat: vscode.FileStat
  try {
    stat = await vscode.workspace.fs.stat(uri)
  } catch {
    throw new ToolError(`文件 \`${path}\` 不存在`, 'NOT_FOUND')
  }
  if (stat.type === vscode.FileType.Directory) {
    throw new ToolError(`\`${path}\` 是目录，本工具只能删除文件`, 'IS_DIRECTORY')
  }

  try {
    await vscode.workspace.fs.delete(uri, { useTrash: true, recursive: false })
  } catch {
    // 有的平台/文件系统不支持回收站，退化成真删 —— 这一步不可撤销
    await vscode.workspace.fs.delete(uri, { useTrash: false, recursive: false })
  }

  return `已删除 ${path}（移入回收站）`
}

// ── 追加写入 ────────────────────────────────────────────────────────────

export interface AppendFileArgs {
  path: string
  content: string
  /** 缺省 true：文件末尾没有换行时先补一个，避免新内容粘在最后一行上 */
  ensureNewline?: boolean
}

/** 追加到文件末尾 —— preview：开 diff（左边是原文件，右边是追加后）。 */
export async function previewAppend(
  args: AppendFileArgs & { onDecide?: (accept: boolean) => void; toolUseId?: string },
): Promise<unknown> {
  const path = requirePath(args.path)
  const content = args.content ?? ''
  if (content === '') throw new ToolError('追加的内容为空', 'EMPTY_CONTENT')
  await previewWith(path, appendTransform(args), args.onDecide, args.toolUseId, 'Append')
  return { path, append: content }
}

export function appendTransform(args: AppendFileArgs): Transform {
  const content = args.content ?? ''
  return (original) => {
    const ensureNewline = args.ensureNewline ?? true
    const needsNewline = ensureNewline && original !== '' && !original.endsWith('\n')
    return original + (needsNewline ? '\n' : '') + content
  }
}

/** 追加到文件末尾。审批在 preview，这里只管落盘。 */
export async function appendFile(args: AppendFileArgs): Promise<string> {
  const path = requirePath(args.path)
  const content = args.content ?? ''
  if (content === '') throw new ToolError('追加的内容为空', 'EMPTY_CONTENT')
  return applyEditWith(path, appendTransform(args))
}

// ── 正则替换（sed 式）────────────────────────────────────────────────────

export interface SedEditArgs {
  path: string
  /** JavaScript 正则源码。特殊字符要转义；想匹配字面量 `(` 就写 `\\(` */
  pattern: string
  /** 替换串。支持 `$1` `$2` 反向引用，`$&` 表示整个匹配 */
  replacement: string
  /** 正则标志，`g` 全局替换、`i` 忽略大小写、`m` 多行、`s` dotAll。缺省空（只换第一处） */
  flags?: string
  /** 预期替换次数。给了就严格校验，用于「我以为只该改 3 处」的防呆 */
  expect?: number
}

const ALLOWED_FLAGS = 'gimsuy'

/**
 * 用正则替换文件内容。走 diff 审批。
 *
 * 用 JS 正则而不是 shell `sed` 的 `s/…/…/` 语法：跨平台、不用琢磨分隔符转义，
 * 模型写出来的也更稳。替换 0 处视为失败而不是「成功但没变」 —— 让模型知道
 * 它的正则是错的，而不是以为改完了。
 */
/**
 * 编译 sed 的正则。preview 与 run 共用 —— 校验逻辑只有一处。
 */
function buildSedRegex(args: SedEditArgs): { re: RegExp; transform: Transform } {
  const path = requirePath(args.path)
  const pattern = args.pattern ?? ''
  if (pattern === '') throw new ToolError('正则为空', 'EMPTY_PATTERN')

  const flags = (args.flags ?? '').replace(/[^gimsuy]/g, '')
  const bad = (args.flags ?? '').split('').filter((f) => !ALLOWED_FLAGS.includes(f))
  if (bad.length > 0) {
    throw new ToolError(`不支持的标志 \`${bad.join('')}\`，可用的是 \`gimsuy\``, 'BAD_FLAGS')
  }

  let re: RegExp
  try {
    re = new RegExp(pattern, flags)
  } catch (e) {
    throw new ToolError(`正则 \`${pattern}\` 无法编译：${(e as Error).message}`, 'BAD_PATTERN')
  }

  const transform: Transform = (original, file) => {
    const hits = countMatches(original, re)
    if (hits === 0) {
      throw new ToolError(
        `\`${file}\` 里没有匹配 \`${pattern}\` 的内容。检查正则是否需要转义，` +
          `或文件内容是否和你以为的不一样`,
        'NO_MATCH',
      )
    }
    if (typeof args.expect === 'number' && hits !== args.expect) {
      throw new ToolError(
        `预期替换 ${args.expect} 处，实际匹配到 ${hits} 处。请调整正则让它更精确`,
        'UNEXPECTED_COUNT',
      )
    }
    const next = original.replace(re, args.replacement)
    if (next === original) {
      throw new ToolError(
        `匹配到 ${hits} 处但内容没有变化，检查 replacement 是否与原文相同`,
        'NO_CHANGE',
      )
    }
    return next
  }

  return { re, transform }
}

/** 正则替换 —— preview：开 diff。 */
export async function previewSed(
  args: SedEditArgs & { onDecide?: (accept: boolean) => void; toolUseId?: string },
): Promise<unknown> {
  const path = requirePath(args.path)
  const { transform } = buildSedRegex(args)
  await previewWith(path, transform, args.onDecide, args.toolUseId, 'Sed')
  return { path, pattern: args.pattern ?? '', replacement: args.replacement ?? '' }
}

/**
 * 用正则替换文件内容。审批在 preview，这里只管落盘。
 *
 * 用 JS 正则而不是 shell `sed` 的 `s/…/…/` 语法：跨平台、不用琢磨分隔符转义，
 * 模型写出来的也更稳。替换 0 处视为失败而不是「成功但没变」 —— 让模型知道
 * 它的正则是错的，而不是以为改完了。
 */
export async function sedEdit(args: SedEditArgs): Promise<string> {
  const path = requirePath(args.path)
  const { transform } = buildSedRegex(args)
  return applyEditWith(path, transform)
}

/** 独立数一遍匹配次数。`g` 标志的正则 lastIndex 会被改写，所以用新实例。 */
function countMatches(text: string, re: RegExp): number {
  const flags = re.flags.includes('g') ? re.flags : re.flags + 'g'
  const copy = new RegExp(re.source, flags)
  return (text.match(copy) ?? []).length
}

// ── 小工具 ──────────────────────────────────────────────────────────────

function requirePath(path: unknown): string {
  if (typeof path !== 'string' || path.trim() === '') {
    throw new ToolError('path 不能为空', 'EMPTY_PATH')
  }
  // 绝对路径不接受：工具的定义域就是工作区，放行绝对路径等于悄悄扩大授权范围
  if (path.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(path)) {
    throw new ToolError(
      `path 必须是相对工作区根的路径，不能是绝对路径：\`${path}\``,
      'ABSOLUTE_PATH',
    )
  }
  return path
}

async function exists(uri: vscode.Uri): Promise<boolean> {
  try {
    await vscode.workspace.fs.stat(uri)
    return true
  } catch {
    return false
  }
}
