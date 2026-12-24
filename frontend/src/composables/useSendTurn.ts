/**
 * 「发送一轮」的整套动作：发消息、启动 run、继续、补流、中断。
 *
 * 从 ControlPanel 抽出来的原因只有一个：它占了 135 行，和它的大小成正比的是
 * 注释而不是逻辑。触发点（按钮 / Enter / Ctrl+Enter）在 ControlPanel，状态
 * （`sessionId` / `messages` / `isStreaming`）在 `useChatCore()`，这里只做一个
 * 中转站。
 */
import { plainBlock } from '@/utils/markdown'
import { postMessage, setTrustLevel as persistTrustLevel, startRun } from '@/api/chat'
import { abortRun } from '@/api/chat'
import type { ContentBlock } from '@/api/chat'
import type { PendingImage } from '@/composables/usePendingImages'

type Core = ReturnType<typeof import('@/composables/useChatCore').useChatCore>

function uid(): string {
  return Math.random().toString(36).slice(2, 10)
}

export function useSendTurn(core: Core) {
  async function sendMessage(payload: { text: string; images: PendingImage[] }): Promise<void> {
    const text = payload.text.trim()
    const pending = payload.images
    // 有图没字也是合法的一轮（只发图问「这是什么」）。
    if ((!text && pending.length === 0) || core.isStreaming) return
    const attached = pending.map(p => p.assetId)

    const content: ContentBlock[] = []
    // 顺序与后端一致：图在前、文字在后。
    for (const p of pending) {
      content.push({ type: 'image', asset_id: p.assetId, media_type: p.mediaType, w: p.width, h: p.height })
    }
    if (text) content.push(plainBlock(text))

    core.pushMessage({
      id: uid(),
      role: 'user',
      content,
      timestamp: Date.now(),
    })

    // 自己发的消息一定要看见 → 强制吸底，同时把开关打开
    core.scrollToBottom(true)

    // 第一步：消息走 POST body 落库，换回 session_id。
    // 消息不能再进 URL —— 长消息会被 HTTP 层 431/414 拒掉（见 postMessage）。
    let sid: string
    let inFlow = false
    try {
      const res = await postMessage(
        core.sessionId,
        text,
        core.sessionId ? undefined : core.sessionBindings,
        attached,
      )
      sid = res.session_id
      inFlow = Boolean((res as { flow?: boolean }).flow)
    } catch (e) {
      core.pushMessage({
        id: uid(),
        role: 'assistant',
        content: [plainBlock(`执行失败：${e instanceof Error ? e.message : String(e)}`)],
        timestamp: Date.now(),
      })
      return
    }

    if (!core.sessionId) {
      core.setSessionId(sid)
      // 刚建出来的会话：绑定保留本地已选的，后端也写了同一份
      // 档位是在会话存在**之前**选的，那时没地方可写。会话刚落库，补一次。
      // fire-and-forget：写失败不影响本轮（query 里已经带着档位了），
      // 只是下次刷新会退回默认档。
      persistTrustLevel(sid, core.trustLevel).catch(e =>
        console.error('Failed to persist trust level:', e),
      )
    }

    // 第二步：先启动，再订阅。
    //
    // 顺序不能反 —— 反了后端还没有 run，订阅只会回一句「该会话没有进行中的对话」，
    // 而且它**不会自动重试**，整轮都收不到事件，只能刷新页面才看得见。
    //
    // `startRun` 返回的 promise 在后端建好 run 之后才兑现，所以 `await` 之后订阅
    // 一定成功。晚订阅也不会丢 `message_start`：事件存在 run 的缓冲区里，
    // 订阅时从 `persisted` 之后补发。
    //
    // 流程通道例外：消息已被流程执行器接手，它自己起 run，前端不再开流。
    if (inFlow) {
      core.onFlowChanged(sid)
      return
    }

    await startRunSafely(sid)
  }

  /**
   * 发起一轮，并把失败**显示出来**。
   *
   * 以前这里是 `.catch(e => console.error(...))` —— 后端返回 400（比如当前模型
   * 不支持图片输入）时，错误只进了浏览器控制台，界面上什么都不发生。用户看到的
   * 就是「消息发出去了，然后没了」，完全无从判断该改什么。
   */
  async function startRunSafely(sid: string): Promise<void> {
    core.setLocalRunError(null)
    try {
      await startRun(sid, {
        thinkingEnabled: core.showThinking,
        modelId: core.selectedModelId,
        trustLevel: core.trustLevel,
      })
    } catch (e) {
      core.setLocalRunError(e instanceof Error ? e.message : String(e))
      console.error('Failed to start run:', e)
    }
  }

  /**
   * 从上一次的断点接着跑。
   *
   * 走的是**发一条 user 消息**这条路，而不是「原会话重开流、不发消息」：
   * 后者会让历史以 assistant 结尾，那是 prefill 语义，**开着 extended thinking
   * 时会被 API 拒**，而这个功能整个就是管思考预算的。
   *
   * 代价是界面上会多一个「继续」气泡 —— 那正是用户今天手打的内容，只是省了打字。
   */
  function continueTurn(): void {
    if (core.isStreaming || !core.sessionId) return
    void sendMessage({ text: '继续', images: [] })
  }

  /** 补一个 run（审批通过后后端没起流时、控件栏「继续」也走这条）。 */
  async function resume(): Promise<void> {
    if (!core.sessionId || core.isStreaming) return
    await startRunSafely(core.sessionId)
  }

  /** 中断本轮。关流不再等于中断 —— loop 在后端跑，必须显式发一个 abort。 */
  function stop(): void {
    if (core.sessionId) {
      abortRun(core.sessionId).catch(e => console.error('Failed to abort:', e))
    }
  }

  return { sendMessage, startRunSafely, continueTurn, resume, stop }
}
