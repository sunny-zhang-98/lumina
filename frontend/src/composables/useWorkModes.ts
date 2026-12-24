/**
 * 工作模式：SOP 的 `modes` 表 + 当前生效模式 + 模式编辑弹窗。
 *
 * 模式住在 `sop.yaml` 的 `modes` 里，没有独立的 `/api/work-modes`。
 * 没绑 SOP 就没有模式，控件不显示，不影响对话。
 *
 * 拉取跟着「当前会话绑定的 SOP」走，所以由调用方传 getter 进来 —— 挂载那一刻
 * `sessionSopName` 还没被 `handleSelectSession` 填上（那是异步的）。
 */
import { computed, reactive, watch } from 'vue'
import { getSop } from '@/api/flow'
import type { SopSpec, ModeDef } from '@/api/flow'
import type { ToolDef } from '@/api/chat'

export interface WorkModeOption {
  id: string
  name: string
  /** 放行表：算出「这个模式用到哪些工具」用。 */
  tool_auto_run?: Record<string, boolean>
}

export function useWorkModes(opts: {
  /** 当前会话绑定的 SOP 名。 */
  sessionSopName: () => string | null
  /** 会话覆盖的模式 id；空 = 跟随 SOP 默认。 */
  modeId: () => string | null
  /** 在线工具表，用来判「模式里有、工具表里没有」= 插件掉了。 */
  allTools: () => ToolDef[]
}) {
  interface S {
    /** 全部工作模式（切换下拉的候选项）。 */
    workModes: WorkModeOption[]
    /**
     * 当前 SOP 的完整原件。
     *
     * 模式编辑器要的是一整个 `ModeDef`（含 `auto_run` / `policies`），
     * `workModes` 里只留了下拉用的那几项，不够。所以整份留着。
     *
     * 只读：这里是**会话那一侧**的视图，改模式走 `PATCH .../modes/{id}`，
     * 由后端决定写哪儿；前端不留草稿，也就不存在「谁来保存」的问题。
     */
    sopSpec: SopSpec | null
    /**
     * 当前生效的模式。
     *
     * `modeId` 为空 = 会话没覆盖，**不是「没有模式」** —— 后端 `load_mode`
     * 这时会回退到 SOP 的 `default_mode`，实际跑的就是那个模式。所以也照
     * 同样的顺序取：会话覆盖 → SOP 默认。
     */
    currentModeId: string | null
    currentMode: WorkModeOption | null
    /**
     * 当前模式里、此刻不在线的工具名。
     *
     * `/api/tools` 只返回**在线**工具 —— 插件下线时后端会把它的工具从注册表
     * 摘掉。于是「模式里有、工具表里没有」就等于「这个工具所属的插件掉了」。
     */
    offlineModeTools: string[]
    /** 模式编辑弹窗。 */
    showModeEditor: boolean
    editingModeId: string | null
    /** 正在编辑的那个模式的完整定义（给模式编辑器用，`workModes` 里只有名字）。 */
    editingMode: ModeDef | null

    openModeEditor(id: string): void
    /** 拉当前 SOP 的模式表。 */
    loadWorkModes(): Promise<void>
  }

  // 只给「真状态」字段初值；三个 computed 随后挂上，故先 as unknown as S
  const s = reactive({
    workModes: [],
    sopSpec: null,
    showModeEditor: false,
    editingModeId: null,
  } as unknown as S)

  s.currentModeId = computed(
    () => opts.modeId() ?? s.sopSpec?.default_mode ?? null,
  ) as unknown as string | null

  s.currentMode = computed(() => {
    const id = s.currentModeId
    if (!id) return null
    return s.workModes.find(m => m.id === id) ?? null
  }) as unknown as WorkModeOption | null

  s.offlineModeTools = computed<string[]>(() => {
    const auto = s.currentMode?.tool_auto_run
    if (!auto) return []
    const online = new Set(opts.allTools().map(t => t.name))
    return Object.keys(auto).filter(n => !online.has(n)).sort()
  }) as unknown as string[]

  s.editingMode = computed<ModeDef | null>(() => {
    const id = s.editingModeId
    if (!id) return null
    return s.sopSpec?.modes?.[id] ?? null
  }) as unknown as ModeDef | null

  s.openModeEditor = function (id: string): void {
    s.editingModeId = id
    s.showModeEditor = true
  }

  s.loadWorkModes = async function (): Promise<void> {
    const name = opts.sessionSopName()
    if (!name) {
      s.workModes = []
      s.sopSpec = null
      return
    }
    try {
      const d = await getSop(name)
      // 期间可能已经切走了，别把结果写到新会话头上。
      if (opts.sessionSopName() !== name) return
      s.sopSpec = d.spec ?? null
      const modes = d.spec?.modes ?? {}
      s.workModes = Object.entries(modes).map(([id, m]) => ({
        id,
        name: m.name,
        tool_auto_run: m.auto_run,
      }))
    } catch (e) {
      // 拉不到就只是没有下拉，不影响对话
      console.warn('加载 SOP 模式失败:', e)
    }
  }

  /**
   * 模式表跟着 SOP 走。
   *
   * 必须是 watch 而不是挂载时调一次：那一刻 `sessionSopName` 还没被
   * `handleSelectSession` 填上（那是异步的），提前调必然拿到空表，之后又不会
   * 重来 —— 结果就是 SOP 明明配了一堆模式，界面上一个都不显示。
   *
   * `immediate: true` 兜住「URL 里已经带着 session」的刷新场景。
   */
  watch(opts.sessionSopName, () => { void s.loadWorkModes() }, { immediate: true })

  return s
}
