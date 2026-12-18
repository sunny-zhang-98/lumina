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
const PREVIEW_SCHEME = 'lumina-preview'

/** 调试用日志（「输出」面板 → Lumina）。 */
const out = vscode.window.createOutputChannel('Lumina 预览')
function log(...args: unknown[]): void {
  out.appendLine(`${new Date().toISOString().slice(11, 23)}  ${args.map((a) => JSON.stringify(a)).join(' ')}`)
}

/**
 * 预览用的虚拟文档 URI —— **唯一**的组装入口。
 *
 * query 带 `tool=<tool_use_id>`：它是这次预览的唯一标识（同一条审批重复 preview
 * 得到同一个 URI，VS Code 复用同一个文档/tab）。`path` 默认沿用原文件路径；
 * 新建文件预览要改 tab 标题时传 `path`（普通文本 tab 的标题 = path 的 basename）。
 */
function previewUri(uri: vscode.Uri, toolUseId?: string, path?: string): vscode.Uri {
  return uri.with({
    scheme: PREVIEW_SCHEME,
    query: `tool=${encodeURIComponent(toolUseId ?? '')}`,
    path: path ?? uri.path,
  })
}

interface PendingPreview {
  /**
   * 用户点了「接受 / 拒绝」时调它。
   *
   * 目标是把**决定**送出去（`/api/chat/approve`）；`preview()` 本身不等待 ——
   * 它只负责把界面弹出来，用户点按钮是之后的事。
   */
  onDecide: (accept: boolean) => void
  /** 预览两侧 URI 的字符串形式，反查时两边都要比。 */
  left: string
  right: string
  /** 这条预览对应的工具调用 id（宿主 `tool_use_id`）。宿主先定了要关界面时用它找。 */
  toolUseId?: string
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
  return previewWith(args.file, replaceOnce(args.old_string, args.new_string), undefined, undefined, 'Edit')
}

/**
 * 预览 = 发起审批：开 diff，并登记成一条「待决定」，diff 标题栏出现接受/拒绝。
 *
 * **无副作用** —— 只建虚拟文档、只开编辑器，不写盘。用户可以反复触发预览
 * （面板每次刷新都会重新问），每次得到同样的结果。
 *
 * `onDecide` 在用户点「接受 / 拒绝」（或关掉页签 = 拒绝）时被调一次 ——
 * 由调用方把它转成 `POST /api/chat/approve`。`preview` 自身不等这个决定。
 */
export async function previewWith(
  path: string,
  transform: Transform,
  onDecide?: (accept: boolean) => void,
  toolUseId?: string,
  toolLabel?: string,
): Promise<{ left: string; right: string }> {
  const uri = resolvePath(path)
  const original = await readText(path)
  const updated = transform(original!, path)

  // 左侧用**真实文件**：diff 里点「转到文件」能落到原文件上，用户也能直接编辑它。
  // 右侧是本插件的虚拟文档（改后内容），只读、随这次预览存活。
  const left = uri
  const right = previewUri(uri, toolUseId)
  beforeDocs.set(right.toString(), updated)

  log('previewWith', path, 'left=', left.toString(), 'right=', right.toString())
  await vscode.commands.executeCommand(
    'vscode.diff',
    left,
    right,
    `${toolLabel ?? '预览'}：${path}（未保存）`,
    // `preview: false` 是必须的：预览编辑器会被「在同一组里打开别的文件」直接
    // 顶掉，用户点一下项目树里别的文件，diff 就没了，而审批还在等 —— 表现为
    // 「页签自己消失，只能等超时」。常驻页签不会被顶替。
    { preview: false },
  )
  log('diff 已执行，tabs=', vscode.window.tabGroups.all.flatMap((g) => g.tabs.length))

  // 登记为待决定：标题栏的「接受 / 拒绝」按钮据此出现（when 条件看
  // `lumina.previewPending`）。
  //
  // **key 用右侧（虚拟文档）**，不用左侧 —— 左侧是**真实文件**的 URI，对同一个
  // 文件反复预览时它是同一个 key，后一次会把前一次的登记覆盖掉（同一条 diff
  // 只能认一个决定）。右侧带 `tool=`，唯一。
  const leftStr = left.toString()
  const rightStr = right.toString()
  pending.set(rightStr, {
    onDecide: (accept) => onDecide?.(accept),
    left: leftStr,
    right: rightStr,
    toolUseId,
  })
  await vscode.commands.executeCommand('setContext', 'lumina.previewPending', true)

  return { left: leftStr, right: rightStr }
}

/**
 * 新建文件的预览：**一个单独的标签页**（不做左右对比 —— 左边没有东西可比）。
 *
 * 用一个虚拟文档展示要写入的内容，标题栏同样出现「接受 / 拒绝」，登记方式与
 * `previewWith` 一致。
 */
export async function previewNewFile(
  path: string,
  content: string,
  onDecide?: (accept: boolean) => void,
  toolUseId?: string,
  toolLabel?: string,
): Promise<{ left: string; right: string }> {
  const uri = resolvePath(path)
  // 新建预览是**普通文本 tab**（不是 diff），标题来自 URI 的 basename —— 所以
  // 把工具名拼在文件名前面，tab 上才看得出是哪个工具发起的。
  const labeledPath = toolLabel ? uri.path.replace(/([^/]*)$/, (m) => `${toolLabel}: ${m}`) : undefined
  const doc = previewUri(uri, toolUseId, labeledPath)
  beforeDocs.set(doc.toString(), content)
  log('previewNewFile', path, 'doc=', doc.toString())

  await vscode.window.showTextDocument(doc, { preview: false })
  log('showTextDocument 已执行，tabs=', vscode.window.tabGroups.all.flatMap((g) => g.tabs.length))

  const docStr = doc.toString()
  // 两侧都记成这个 URI：`lookupPending` 比 `entry.right`，而这里没有左右之分。
  pending.set(docStr, {
    onDecide: (accept) => onDecide?.(accept),
    left: docStr,
    right: docStr,
    toolUseId,
  })
  await vscode.commands.executeCommand('setContext', 'lumina.previewPending', true)

  return { left: docStr, right: docStr }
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

/**
 * 审批定论后收界面：先等页签关完，再发决定。
 *
 * `tabGroups.close()` 是异步的；不等它就去 `onDecide`，宿主会立刻 `run`
 * → `applyEditWith` → `openTextDocument(真实文件)`，撞上正在 dispose 的
 * diff 页签，抛 `Document has been closed`。
 */
async function settle(key: string, entry: PendingPreview, accept: boolean): Promise<void> {
  pending.delete(key)
  void vscode.commands.executeCommand('setContext', 'lumina.previewPending', pending.size > 0)
  await closePreviewTabs(entry)
  entry.onDecide(accept)
}

/**
 * 关掉这条预览的标签页。只按 pending 的 key（右侧虚拟文档 URI）找 tab ——
 * 不比对 left（真实文件 URI），否则会误关用户的同名真实文件。
 *
 * 返回 Promise：`settle` 要等关完再发决定。
 */
async function closePreviewTabs(entry: PendingPreview): Promise<void> {
  const closing: Thenable<boolean>[] = []
  for (const group of vscode.window.tabGroups.all) {
    for (const tab of group.tabs) {
      if (urisOfTab(tab).includes(entry.right)) closing.push(vscode.window.tabGroups.close(tab))
    }
  }
  await Promise.all(closing)
}

/** 标题栏「接受」命令。 */
export function acceptPreview(): void {
  const hit = findPendingFromTabs()
  if (hit) void settle(hit[0], hit[1], true)
}

/** 标题栏「拒绝」命令。 */
export function rejectPreview(): void {
  const hit = findPendingFromTabs()
  if (hit) void settle(hit[0], hit[1], false)
}

/**
 * 外部（宿主已经决定了，比如宿主卡片点了确认）把这条预览收掉。
 *
 * 只关界面对应的登记，**不再**回调 `onDecide` —— 决定已经有人做了，
 * 再发一次会得到 `duplicated: true`（无意义）。
 */
export function closePreviewBy(toolUseId: string): void {
  const hit = findPendingByToolUseId(toolUseId)
  if (!hit) return
  pending.delete(hit[0])
  void vscode.commands.executeCommand('setContext', 'lumina.previewPending', pending.size > 0)
  void closePreviewTabs(hit[1])
}

function findPendingByToolUseId(toolUseId: string): [string, PendingPreview] | undefined {
  for (const [key, entry] of pending) {
    if (entry.toolUseId === toolUseId) return [key, entry]
  }
  return undefined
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
      if (hit) void settle(hit[0], hit[1], false)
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

/**
 * 落盘：**审批已经在 preivew 阶段完成了**，这里只管写。
 *
 * 用 `WorkspaceEdit` 而不是 `fs.writeFile`：编辑器里的文档可能是脏的（用户有
 * 未保存修改），直接写盘会让用户那部分修改丢失，或者产生「磁盘变了但编辑器没变」
 * 的分裂。
 */
export async function applyEditWith(
  path: string,
  transform: Transform,
): Promise<string> {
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
