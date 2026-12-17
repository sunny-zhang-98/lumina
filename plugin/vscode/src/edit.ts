import * as vscode from 'vscode'
import { ToolError } from '@lumina-harness/plugin'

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
  old_string: string
  /** 替换成的内容。空串 = 删除 */
  new_string: string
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

/**
 * 一次改动的「算法」部分：拿到原文，算出改后全文。
 *
 * 抛 `ToolError` 算业务失败（找不到原文、正则不匹配…）—— 报错方式与 `run()`
 * 一致，模型看到的是同一套措辞。**必须无副作用**：预览会调用它。
 */
export type Transform = (original: string, path: string) => string

/** 工作区根目录。没开文件夹时没有可操作的位置。 */
export function workspaceRoot(): vscode.Uri {
  const root = vscode.workspace.workspaceFolders?.[0]?.uri
  if (!root) throw new ToolError('没有打开任何文件夹', 'NO_WORKSPACE')
  return root
}

/** 相对路径 → 绝对 URI。 */
export function resolvePath(path: string): vscode.Uri {
  return vscode.Uri.joinPath(workspaceRoot(), path)
}

/**
 * 读文件。`allowMissing` 为真时文件不存在返回 `undefined`，否则抛 `NOT_FOUND`。
 */
export async function readText(
  path: string,
  allowMissing = false,
): Promise<string | undefined> {
  try {
    return new TextDecoder().decode(await vscode.workspace.fs.readFile(resolvePath(path)))
  } catch {
    if (allowMissing) return undefined
    throw new ToolError(`文件 \`${path}\` 不存在`, 'NOT_FOUND')
  }
}

async function readTarget(args: EditFileArgs): Promise<{ uri: vscode.Uri; original: string }> {
  const uri = resolvePath(args.file)
  const original = await readText(args.file)
  return { uri, original: original! }
}

/** 精确替换一处的 `Transform`。 */
export function replaceOnce(old: string, next: string): Transform {
  return (text, file) => applyReplacement(text, old, next, file)
}

/**
 * 执行前预览：在 VSCode 里打开 diff。
 *
 * **无副作用** —— 只建虚拟文档、只开编辑器，不写盘。用户可以反复触发预览
 * （面板每次刷新都会重新问），每次得到同样的结果。
 */
export async function previewEdit(args: EditFileArgs): Promise<{ left: string; right: string }> {
  return previewWith(args.file, replaceOnce(args.old_string, args.new_string))
}

/**
 * 通用预览：按 `transform` 算出改后全文，在编辑器里开 diff。
 *
 * **无副作用** —— 只建虚拟文档、只开编辑器，不写盘。用户可以反复触发预览
 * （面板每次刷新都会重新问），每次得到同样的结果。
 */
export async function previewWith(
  path: string,
  transform: Transform,
): Promise<{ left: string; right: string }> {
  const uri = resolvePath(path)
  const original = await readText(path)
  const updated = transform(original!, path)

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
    `预览：${path}（未保存）`,
    // `preview: false` 是必须的：预览编辑器会被「在同一组里打开别的文件」直接
    // 顶掉，用户点一下项目树里别的文件，diff 就没了，而审批还在等 —— 表现为
    // 「页签自己消失，只能等超时」。常驻页签不会被顶替。
    { preview: false },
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
  const hit = findPendingFromTabs()
  if (hit) settle(hit[0], hit[1], true)
}

/** 标题栏「拒绝」命令。 */
export function rejectPreview(): void {
  const hit = findPendingFromTabs()
  if (hit) settle(hit[0], hit[1], false)
}

/**
 * 从**当前活动页签**找待确认项。
 *
 * 不能只看 `activeTextEditor`：diff 是「两个编辑器的组合」，用户点了左侧（真实文件）
 * 或点了别处再切回来时，活动编辑器未必是右侧那个虚拟文档；而标签页本身一直是
 * 可以定位的。找不到活动页签时才回落到扫一遍全部页签。
 */
function findPendingFromTabs(): [string, PendingPreview] | undefined {
  const active = vscode.window.tabGroups.activeTabGroup?.activeTab
  if (active) {
    for (const uri of urisOfTab(active)) {
      const hit = lookupPending(uri)
      if (hit) return hit
    }
  }

  // 活动页签不是这次的预览（用户切走了）——但只要有且只有一个待确认项，
  // 点「接受/拒绝」的意图就无歧义，仍然处理它。
  if (pending.size === 1) {
    const [key, entry] = pending.entries().next().value!
    return [key, entry]
  }
  return undefined
}

/** 一个标签页涉及的文档 URI（diff 标签有两侧）。 */
function urisOfTab(tab: vscode.Tab): string[] {
  const input = tab.input as
    | { uri?: vscode.Uri; modified?: vscode.Uri; original?: vscode.Uri }
    | undefined
  if (!input) return []
  return [input.uri, input.modified, input.original]
    .filter((u): u is vscode.Uri => !!u)
    .map((u) => u.toString())
}

/**
 * 关掉 diff 页签 = 拒绝这次修改。
 *
 * 以前这里刻意不把关闭当成拒绝（理由：VSCode 在很多无关场合关闭文档，用户没
 * 表达意见）。但页签现在是常驻的（`preview: false`），不会再被「打开别的文件」
 * 顺手顶掉 —— 能关掉它，基本就是用户主动关的。把它当成明确拒绝，比让模型干等
 * 十分钟好得多；万一仍是误关，模型收到 `USER_REJECTED` 会重新发起一次预览，
 * 代价远小于一次十分钟的挂起。
 *
 * 同时仍要清掉内容缓存：虚拟文档被关了，留着它没有意义。
 */
export function registerCloseWatcher(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.workspace.onDidCloseTextDocument((doc) => {
      const uriStr = doc.uri.toString()
      beforeDocs.delete(uriStr)
      const hit = lookupPending(uriStr)
      if (hit) settle(hit[0], hit[1], false)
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
  return applyEditWith(args.file, replaceOnce(args.old_string, args.new_string))
}

/** 通用落盘：预览 → 等用户点按钮 → 写回编辑器。 */
export async function applyEditWith(path: string, transform: Transform): Promise<string> {
  // 插件自审：先开 diff，再等用户在标题栏点按钮
  const { left, right } = await previewWith(path, transform)
  const accept = await waitForDecision(left, right)
  if (!accept) {
    throw new ToolError('用户拒绝了对该文件的修改', 'USER_REJECTED')
  }

  const uri = resolvePath(path)
  const original = await readText(path)
  // 再算一遍而不是复用预览的产物：预览与落盘之间用户可能改过文件，
  // 重算能把这个改动包含进来，也保证两处判定完全一致（同一份代码）。
  const updated = transform(original!, path)

  const doc = await vscode.workspace.openTextDocument(uri)
  const edit = new vscode.WorkspaceEdit()
  // 整文件替换：已经算出最终内容，再逐段替换只会多一处可能与磁盘状态对不上的地方
  const full = new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length))
  edit.replace(uri, full, updated)

  if (!(await vscode.workspace.applyEdit(edit))) {
    throw new ToolError(`无法修改 \`${path}\`，文件可能在别处被改过或只读`, 'EDIT_FAILED')
  }
  await doc.save()

  // 落盘后关掉 diff 预览页签，避免残留
  for (const tab of vscode.window.tabGroups.all.flatMap((g) => g.tabs)) {
    const input = tab.input as { modified?: vscode.Uri; original?: vscode.Uri }
    if (input?.modified?.toString() === right || input?.original?.toString() === left) {
      void vscode.window.tabGroups.close(tab)
    }
  }

  return `已修改 ${path}：${summarize(original!, updated)}`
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
