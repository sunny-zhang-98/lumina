import * as vscode from 'vscode'
import { ToolError } from '@agent/plugin-sdk'

/**
 * 改动预览与落盘。
 *
 * 两段式：`preview()` 打开 diff 给用户看（无副作用），审批通过后 `run()` 才真正
 * 写进编辑器。这个分界是整块设计的支点 —— 预览必须能随便调、调多次、被拒后什么
 * 都不留。
 */

export interface EditFileArgs {
  /** workspace 相对路径 */
  file: string
  /** 要被替换的原文，必须在文件里**唯一**出现（空串 = 在文件开头插入） */
  old: string
  /** 替换成的内容。空串 = 删除 */
  new: string
}

/** 打开 diff 时用的虚拟文档 scheme，避免污染真实文件。 */
const PREVIEW_SCHEME = 'agent-preview'

let previewSeq = 0

/** 等用户点「接受/拒绝」的最长时间。必须小于宿主侧声明的 `invokeTimeoutMs`。 */
const APPROVE_TIMEOUT_MS = 600_000

interface PendingPreview {
  resolve: (accept: boolean) => void
  /** 预览两侧 URI 的字符串形式，反查时两边都要比。 */
  left: string
  right: string
  timer: NodeJS.Timeout
}

/** key 为左侧 URI 的字符串。 */
const pending = new Map<string, PendingPreview>()

/**
 * 一次精确替换。`old` 必须在文件里恰好出现一次，`new` 是替换后的内容。
 *
 * 定位靠内容、不靠行号 —— 文件在别处被改过也不会改错位置。找不到或不唯一时
 * 直接报错：宁可让模型重读文件，也不能猜一处改下去。
 */
function applyReplacement(text: string, old: string, next: string, file: string): string {
  if (old === '') return next + text

  const first = text.indexOf(old)
  if (first === -1) {
    throw new ToolError(
      `\`${file}\` 里找不到要替换的原文。它必须与文件内容完全一致（含缩进和空白），` +
        `请先读取文件再照抄一段`,
      'OLD_NOT_FOUND',
    )
  }
  if (text.indexOf(old, first + 1) !== -1) {
    throw new ToolError(
      `\`${file}\` 里这段原文出现了不止一次，无法确定改哪一处。` +
        `请带上更多上下文让它唯一`,
      'OLD_NOT_UNIQUE',
    )
  }
  return text.slice(0, first) + next + text.slice(first + old.length)
}

async function readTarget(args: EditFileArgs): Promise<{ uri: vscode.Uri; original: string }> {
  const root = vscode.workspace.workspaceFolders?.[0]?.uri
  if (!root) throw new ToolError('没有打开任何文件夹', 'NO_WORKSPACE')

  const uri = vscode.Uri.joinPath(root, args.file)
  let raw: string
  try {
    raw = new TextDecoder().decode(await vscode.workspace.fs.readFile(uri))
  } catch {
    throw new ToolError(`文件 \`${args.file}\` 不存在`, 'NOT_FOUND')
  }
  return { uri, original: raw }
}

/**
 * 执行前预览：在 VSCode 里打开 diff。
 *
 * **无副作用** —— 只建虚拟文档、只开编辑器，不写盘。用户可以反复触发预览
 * （面板每次刷新都会重新问），每次得到同样的结果。
 */
export async function previewEdit(args: EditFileArgs): Promise<{ left: string; right: string }> {
  const { uri, original } = await readTarget(args)
  const updated = applyReplacement(original, args.old, args.new, args.file)

  const seq = ++previewSeq
  // 左侧用**真实文件**：diff 里点「转到文件」能落到原文件上，用户也能直接编辑它。
  // 右侧是本插件的虚拟文档（改后内容），只读、随这次预览存活。
  const left = uri
  const right = uri.with({
    scheme: PREVIEW_SCHEME,
    query: `seq=${seq}&side=after`,
    path: uri.path,
  })
  beforeDocs.set(right.toString(), updated)

  await vscode.commands.executeCommand(
    'vscode.diff',
    left,
    right,
    `预览：${args.file}（未保存）`,
    { preview: true },
  )

  return { left: left.toString(), right: right.toString() }
}

/**
 * 等用户点「接受/拒绝」。10 分钟无人操作按拒绝处理。
 *
 * 宿主声明了 `invokeTimeoutMs: 600000`，这个 timer 必须不大于它 ——
 * 否则会先被宿主判超时，插件这边还在傻等。
 */
async function waitForDecision(left: string, right: string): Promise<boolean> {
  const promise = new Promise<boolean>((resolve) => {
    const timer = setTimeout(() => {
      pending.delete(left)
      void vscode.commands.executeCommand('setContext', 'agent.previewPending', false)
      resolve(false)
    }, APPROVE_TIMEOUT_MS)
    pending.set(left, { resolve, left, right, timer })
  })
  await vscode.commands.executeCommand('setContext', 'agent.previewPending', true)
  const accept = await promise
  await vscode.commands.executeCommand('setContext', 'agent.previewPending', false)
  return accept
}

/** 按 URI 找待确认项 —— 用户可能激活左侧（原文件）也可能右侧（修改后）。 */
/** 按 URI 找待确认项。
 *
 * **只认右侧虚拟文档。** 左侧是真实文件 —— 用户关掉那个文件的任何编辑器
 * （包括预览之外顺手开的），都不该被当成「拒绝这次修改」。
 */
function lookupPending(uriStr: string): [string, PendingPreview] | undefined {
  for (const [key, entry] of pending) {
    if (entry.right === uriStr) return [key, entry]
  }
  return undefined
}

function settle(key: string, entry: PendingPreview, accept: boolean): void {
  clearTimeout(entry.timer)
  pending.delete(key)
  entry.resolve(accept)
}

/** 标题栏「接受」命令。 */
export function acceptPreview(): void {
  const editor = vscode.window.activeTextEditor
  if (!editor) return
  const hit = lookupPending(editor.document.uri.toString())
  if (hit) settle(hit[0], hit[1], true)
}

/** 标题栏「拒绝」命令。 */
export function rejectPreview(): void {
  const editor = vscode.window.activeTextEditor
  if (!editor) return
  const hit = lookupPending(editor.document.uri.toString())
  if (hit) settle(hit[0], hit[1], false)
}

/**
 * 关掉虚拟文档时清掉它的内容缓存 —— **不当作拒绝**。
 *
 * 「关页签 = 拒绝」看着合理，实际会误伤：VSCode 在很多情况下关闭文档（切布局、
 * 关闭预览、编辑器被替换），用户根本没表达意见。先按「没反应」处理，
 * 等超时或用户显式点按钮。
 */
export function registerCloseWatcher(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.workspace.onDidCloseTextDocument((doc) => {
      beforeDocs.delete(doc.uri.toString())
    }),
  )
}

/**
 * 审批通过后真正落盘。
 *
 * 用 `WorkspaceEdit` 而不是 `fs.writeFile`：编辑器里的文档可能是脏的（用户有未保存
 * 修改），直接写盘会让用户那部分修改丢失，或者产生「磁盘变了但编辑器没变」的分裂。
 */
export async function applyEdit(args: EditFileArgs): Promise<string> {
  // 插件自审：先开 diff，再等用户在标题栏点按钮
  const { left, right } = await previewEdit(args)
  const accept = await waitForDecision(left, right)
  if (!accept) {
    throw new ToolError('用户拒绝了对该文件的修改', 'USER_REJECTED')
  }

  const { uri, original } = await readTarget(args)
  const updated = applyReplacement(original, args.old, args.new, args.file)

  const doc = await vscode.workspace.openTextDocument(uri)
  const edit = new vscode.WorkspaceEdit()
  // 整文件替换：已经算出最终内容，再逐段替换只会多一处可能与磁盘状态对不上的地方
  const full = new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length))
  edit.replace(uri, full, updated)

  if (!(await vscode.workspace.applyEdit(edit))) {
    throw new ToolError(`无法修改 \`${args.file}\`，文件可能在别处被改过或只读`, 'EDIT_FAILED')
  }
  await doc.save()

  // 落盘后关掉 diff 预览页签，避免残留
  for (const tab of vscode.window.tabGroups.all.flatMap((g) => g.tabs)) {
    const input = tab.input as { modified?: vscode.Uri; original?: vscode.Uri }
    if (input?.modified?.toString() === right || input?.original?.toString() === left) {
      void vscode.window.tabGroups.close(tab)
    }
  }

  return `已修改 ${args.file}：${summarize(original, updated)}`
}

function summarize(before: string, after: string): string {
  const count = (s: string) => s.split('\n').length
  const delta = count(after) - count(before)
  const sign = delta >= 0 ? '+' : ''
  return `${count(before)} 行 → ${count(after)} 行（${sign}${delta}）`
}

// ── 虚拟文档：diff 的左右两侧都从这里读 ──
//
// 注册成 TextDocumentContentProvider，内容的生命周期跟着这次预览走。用 Map 而不是
// 每次生成临时文件：临时文件要清理，清理漏了就在磁盘上留垃圾。

const beforeDocs = new Map<string, string>()

export function registerPreviewProvider(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.workspace.registerTextDocumentContentProvider(PREVIEW_SCHEME, {
      provideTextDocumentContent(uri: vscode.Uri): string {
        return beforeDocs.get(uri.toString()) ?? ''
      },
    }),
  )
}
