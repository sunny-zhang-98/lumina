/**
 * 插件面板的会话级服务端状态：插件列表 + 本会话的实例绑定。
 *
 * 从 `ChatView` 抽出来的一块（原来那段还留着 `TODO 考虑抽离`）。
 *
 * ## 谁写什么
 *
 * - 这里写：`plugins` / `pluginsLoading` / `sessionBindings`。
 * - 外面写：`sessionBindings` 在换会话时由 `useChatSession` 的 `onPluginBindings`
 *   回调覆盖（会话详情里带了绑定），面板里选完实例又由 `PluginModal` emit 回写 ——
 *   写请求归面板自己发（它才拿得到失败详情，失败回滚也在那一处）。
 *
 * 写法同 `useChatSession`：一个 `reactive` 对象持全部状态与动作，
 * 调用方只写 `plugins.xxx`。
 */
import { reactive, watch } from 'vue'
import { fetchPlugins, type PluginInfo } from '@/api/chat'

export interface UsePluginsDeps {
  /** 当前会话 id（`null` = 还没建会话，此时只拉全局插件表）。 */
  sessionId: () => string | null
  /** 插件面板开着吗 —— 打开时刷一次。 */
  isOpen: () => boolean
}

export function usePlugins(deps: UsePluginsDeps) {
  interface S {
    plugins: PluginInfo[]
    pluginsLoading: boolean
    /** 本会话**明确写过**的实例绑定（不含系统自动解析出来的） */
    sessionBindings: Record<string, string>

    refreshPlugins(): Promise<void>
  }

  const s = reactive({
    plugins: [],
    pluginsLoading: false,
    sessionBindings: {},
  } as unknown as S)

  s.refreshPlugins = async function (): Promise<void> {
    // 只在第一次加载时显示「刷新中…」。轮询也会闪这个标签的话，
    // 面板会一直在闪，反而看不出什么时候是真的在加载。
    if (s.plugins.length === 0) s.pluginsLoading = true
    try {
      const sid = deps.sessionId()
      // 顺路把本会话的实例绑定一起拉回来：后端可能在**用户没操作时**自己改绑定
      // （`resolve` 规则 3：只剩一个在线实例就自动绑上它并写表），只靠面板打开时
      // 拷的那份快照会显示成过期值 —— 下拉里写着 A、实际执行的是 B。
      const res = await fetchPlugins(sid)
      s.plugins = res.plugins
      if (sid) s.sessionBindings = res.bindings
    } catch (e) {
      console.error('Failed to fetch plugins:', e)
    } finally {
      s.pluginsLoading = false
    }
  }

  // 面板打开时刷一次就够 —— 上下线现在走 WS 的连接级帧（`ServerFrame::PluginStatus`），
  // 是真推送。以前靠 3 秒轮询是因为那个事件只能搭某次对话的 SSE 顺风车，
  // 没对话在跑就收不到。
  watch(deps.isOpen, open => {
    if (open) void s.refreshPlugins()
  })

  return s
}
