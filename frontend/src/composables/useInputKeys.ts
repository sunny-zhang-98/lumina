// 输入框按键的拦截层。
//
// 输入框有三种「这个键不该走发送」的状态：
//
//   1. 流程在等一句话 —— Enter 交给流程节点；
//   2. 补全面板在显示 —— Esc / Ctrl+j/k / Enter 由补全状态机消费；
//   3. 已进入某种模式（instruction / tool）—— Esc 返回输入模式，Enter 发送 / 执行。
//
// 统一成 `interceptKey(e): boolean`，返回 true 表示「这个键归我管，调用方别
// 再走发送逻辑」—— 包括「消费掉」和「防住它」两种，调用方不用分辨。

import type { useCompletion } from './useCompletion'
import type { useInputMode } from './useInputMode'

interface Deps {
  inputMode: ReturnType<typeof useInputMode>
  /** 流程是否在等一句话 */
  awaitingInput: () => boolean
  /** 等输入时，Enter 提交给流程节点 */
  sendFlowInput: () => void
  /** 指令模式：Enter 发送 */
  confirmInstruction: () => void
  /** 工具模式：Enter 执行（Ctrl/Cmd+Enter = 执行并存节点） */
  confirmTool: (withNode: boolean) => void
}

export function useInputKeys(deps: Deps) {
  /**
   * 输入框的按键拦截。返回 true = 已处理（调用方直接 return，不再发送）。
   * 返回 false = 不归这里管，调用方接着走发送 / 指令逻辑。
   */
  function interceptKey(e: KeyboardEvent): boolean {
    // ① 流程在等一句话：整块输入交给流程，所有键都不走发送
    if (deps.awaitingInput()) {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault()
        deps.sendFlowInput()
      }
      return true
    }

    // ② 补全面板：Esc / Ctrl+j/k / Enter 由 `InputBox` 里的 completion 自己消费，
    //    不会冒到这一层 —— 走到这里说明补全没接管这个键。

    // ③ 模式：instruction / tool
    const mode = deps.inputMode.mode.value
    if (mode === 'instruction') {
      if (e.key === 'Escape') {
        e.preventDefault()
        deps.inputMode.backToInput()
      } else if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault()
        deps.confirmInstruction()
      }
      return true
    }
    if (mode === 'tool') {
      if (e.key === 'Escape') {
        e.preventDefault()
        deps.inputMode.backToInput()
      } else if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault()
        deps.confirmTool(e.ctrlKey || e.metaKey)
      }
      return true
    }

    return false
  }

  return { interceptKey }
}
