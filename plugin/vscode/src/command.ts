import * as vscode from 'vscode'
import { exec } from 'child_process'
import { ToolError } from '@lumina-harness/plugin'
import { readWorkspace } from './state'

/**
 * 在工作区目录里执行命令。
 *
 * 输出会**原样进模型上下文**，所以截断是必须的：一次 `ls -R` 或失败的 `npm install`
 * 能吐几万行，把上下文烧掉还看不到重点。头尾各留一段 —— 编译错误的结论在尾部，
 * 命令回显和头几条错误在头部。
 */
const MAX_OUTPUT = 8000
const DEFAULT_TIMEOUT_MS = 60_000

export interface RunCommandArgs {
  command: string
  /** 相对工作区根的目录。缺省就用根目录 */
  cwd?: string
}

export interface RunCommandResult {
  /** 退出码。-1 表示超时或启动失败 */
  code: number
  output: string
}

export async function runCommand(args: RunCommandArgs): Promise<string> {
  const command = (args.command ?? '').trim()
  if (!command) throw new ToolError('命令为空', 'EMPTY_COMMAND')

  const ws = readWorkspace()
  if (!ws.root) {
    throw new ToolError('没有打开任何文件夹，无法确定工作目录', 'NO_WORKSPACE')
  }

  const cwd = args.cwd ? `${ws.root}/${args.cwd}` : ws.root

  return new Promise<string>((resolve) => {
    exec(
      command,
      {
        cwd,
        timeout: DEFAULT_TIMEOUT_MS,
        maxBuffer: 1024 * 1024,
        // 子进程拿到的环境变量里有 shell 的 PATH 等；不要传任何凭据进去
        env: { ...process.env },
      },
      (error, stdout, stderr) => {
        // exec 的约定：非零退出码也走 error，但那不是「调用失败」，而是命令自己的结果
        const code = error ? (typeof error.code === 'number' ? error.code : -1) : 0
        const body = [stdout, stderr].filter(Boolean).join('\n')
        resolve(format(code, body, command))
      },
    )
  })
}

function format(code: number, body: string, command: string): string {
  if (body.length <= MAX_OUTPUT) {
    return code === 0 ? body || '（无输出）' : `退出码 ${code}\n${body || '（无输出）'}`
  }
  const head = body.slice(0, MAX_OUTPUT / 2)
  const tail = body.slice(-MAX_OUTPUT / 2)
  const omitted = body.length - MAX_OUTPUT
  const text = `${head}\n\n… （省略 ${omitted} 字符）…\n\n${tail}`
  // 截断提示必须说清「被截了」，否则模型会把中间缺失当成命令的真实输出
  return code === 0
    ? text
    : `退出码 ${code}（输出已截断，完整内容 ${body.length} 字符）\n${text}`
}
