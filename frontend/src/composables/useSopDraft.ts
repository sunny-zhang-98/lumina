/**
 * SOP 编辑草稿 —— 画布只在内存里改，点保存才落盘。
 *
 * 为什么必须这样：`PUT /api/sops/{name}` 要的是**完整** `SopSpec`。
 * 后端没有「加一个节点」「改一条连线」这种细粒度接口了（那些都随角色体系删掉了）。
 * 所以画布的每次拖拽、每次改标题，只能改本地副本；保存时整份送上去。
 *
 * 副作用：`modes` / `policies` / `scripts` / `prompt` 也在这份草稿里。
 * 模式弹窗、策略弹窗改的其实是同一个对象 —— 它们不再直接发请求。
 */
import { computed, onScopeDispose, ref, shallowRef } from 'vue'
import * as api from '@/api/flow'
import { bus } from '@/api/bus'
import type { SopChangedNotice } from '@/api/socket/frames'
import type { SopSpec, StepNode, StepType } from '@/api/flow'

/** 新建节点时给的默认标题，和画布上的按钮文字对齐。 */
const DEFAULT_TITLE: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  switch_mode: '切模式',
  scene: '新场景段',
  prune: '清理过程消息',
  tool_call: '调用工具',
}

export function useSopDraft() {
  /** 当前编辑的 SOP 名。null = 没打开。 */
  const sopName = ref<string | null>(null)
  /** 草稿本体。整份替换，不需要深层响应式。 */
  const draft = shallowRef<SopSpec | null>(null)
  /** 打开时拿到的指纹，保存时回传。 */
  const baseHash = ref<string | null>(null)
  /** 有没有未保存的改动。 */
  const dirty = ref(false)
  const loading = ref(false)
  const saving = ref(false)
  const error = ref('')
  /** 加载失败时后端的逐条原因。 */
  const loadErrors = ref<string[]>([])

  /**
   * 外部改了磁盘、而本地正有未保存改动 —— 待用户裁决。
   *
   * 非 `null` 时由组件弹三选一（保留我的 / 加载新的 / 稍后再说）。
   * **绝不替用户选**：两边都是他的东西，自动选哪边都是丢数据。
   */
  const externalChange = ref<SopChangedNotice | null>(null)

  /**
   * 用户选了「稍后再说」的那份 SOP 名。
   *
   * 之后它的变更事件不再弹窗 —— 否则用户每改一行代码、编辑器保存一次，
   * 就往他脸上糊一个弹窗。用户下次动草稿（`mutate`）时解除。
   */
  let mutedFor = ''

  /** 节点 id → 节点，供画布事件回调查。 */
  const nodeMap = computed(() => {
    const m = new Map<string, StepNode>()
    draft.value?.nodes.forEach(n => m.set(n.id, n))
    return m
  })

  /**
   * 改草稿的统一入口。
   *
   * 每次改都整份替换 `draft`（`shallowRef` 靠引用变化触发更新），
   * 同时置脏。调用方只关心「怎么改」，不关心「怎么通知」。
   */
  function mutate(fn: (s: SopSpec) => void): void {
    const cur = draft.value
    if (!cur) return
    // 用户又动手了 —— 之前「稍后再说」压下去的通知可以重新提醒了。
    mutedFor = ''
    // 深拷贝一层再改，避免直接把画布上的对象改掉（vue-flow 还引用着它）
    const next: SopSpec = JSON.parse(JSON.stringify(cur))
    fn(next)
    draft.value = next
    dirty.value = true
  }

  /** 读一份 SOP 进来。 */
  async function load(name: string): Promise<boolean> {
    loading.value = true
    error.value = ''
    loadErrors.value = []
    try {
      const d = await api.getSop(name)
      if (!d.ok || !d.spec) {
        // 加载失败：把后端给的逐条原因原样留下来，别糊成一句「失败了」。
        loadErrors.value = d.errors
        error.value = d.errors.length ? d.errors.join('；') : 'SOP 加载失败'
        draft.value = null
        return false
      }
      sopName.value = name
      draft.value = d.spec
      baseHash.value = d.fingerprint
      dirty.value = false
      return true
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
      draft.value = null
      return false
    } finally {
      loading.value = false
    }
  }

  /**
   * 保存。成功后用服务端回读的指纹刷新 `baseHash`，`dirty` 归零。
   *
   * 409 单独处理：说明磁盘被外部改过，不能强行覆盖。调用方据此提示用户刷新。
   */
  async function save(): Promise<{ ok: true } | { ok: false; stale: boolean; message: string }> {
    const s = draft.value
    const name = sopName.value
    if (!s || !name) return { ok: false, stale: false, message: '没有打开的 SOP' }
    saving.value = true
    error.value = ''
    try {
      await api.saveSop(name, s, baseHash.value)
      // 保存后重新读一份：后端会做校验 + 规范化，以它为准，
      // 免得本地草稿和磁盘上的内容悄悄不一致。
      await load(name)
      return { ok: true }
    } catch (e) {
      const stale = (e as { status?: number }).status === 409
      const message = e instanceof Error ? e.message : String(e)
      error.value = stale ? '磁盘上的 SOP 被外部改动过，请重新打开后再改' : message
      return { ok: false, stale, message }
    } finally {
      saving.value = false
    }
  }

  // ── 节点操作 ──────────────────────────────────────────────���─────────

  /** 加节点：id 用 `crypto.randomUUID()`，与后端 `Uuid` 兼容。 */
  function addNode(type: StepType, position?: { x: number; y: number }): string | null {
    const s = draft.value
    if (!s) return null
    const id = crypto.randomUUID()
    mutate(d => {
      d.nodes.push({ id, type, title: DEFAULT_TITLE[type], config: {}, next: [], position })
    })
    return id
  }

  /** 删节点：同时清掉所有指向它的 `next`，否则会留下悬空连线（校验会拒）。 */
  function removeNode(id: string): void {
    mutate(d => {
      d.nodes = d.nodes.filter(n => n.id !== id)
      for (const n of d.nodes) n.next = n.next.filter(e => e !== id)
      // 删掉的正好是起点 → 必须换一个，否则整份 spec 不合法。
      // 这里退到第一个剩下的节点；没有节点了就留空，保存时会被校验拦下。
      if (d.entry === id) d.entry = d.nodes[0]?.id ?? ''
    })
  }

  /** 改节点标题 / 配置。 */
  function updateNode(id: string, patch: { title?: string; config?: Record<string, unknown> }): void {
    mutate(d => {
      const n = d.nodes.find(x => x.id === id)
      if (!n) return
      if (patch.title !== undefined) n.title = patch.title
      if (patch.config !== undefined) n.config = patch.config
    })
  }

  /** 设起点。 */
  function setEntry(id: string): void {
    mutate(d => {
      d.entry = id
    })
  }

  /** 只改草稿里的坐标。走 `mutate`，所以会置脏 —— 坐标随整份保存一起落盘。 */
  function setPositions(list: Array<{ id: string; x: number; y: number }>): void {
    mutate(d => {
      for (const p of list) {
        const n = d.nodes.find(x => x.id === p.id)
        if (n) n.position = { x: p.x, y: p.y }
      }
    })
  }

  // ── 连线操作 ────────────────────────────────────────────────────────
  //
  // 连线不是独立实体，它挂在源节点的 `next` 里，没有自己的 id。
  // 画布那边用 `${source}->${target}` 当 edge id，这里按同样的约定拆。

  function addEdge(source: string, target: string): void {
    if (source === target) return
    mutate(d => {
      const n = d.nodes.find(x => x.id === source)
      if (!n) return
      // 已经���过就不重复加，否则会出现两条一模一样的出口。
      if (n.next.includes(target)) return
      n.next.push(target)
    })
  }

  function removeEdge(source: string, target: string): void {
    mutate(d => {
      const n = d.nodes.find(x => x.id === source)
      if (!n) return
      n.next = n.next.filter(e => e !== target)
    })
  }

  /** 某节点的所有出口。 */
  function edgesOf(id: string): string[] {
    return nodeMap.value.get(id)?.next ?? []
  }

  // ── 模式操作 ────────────────────────────────────────────────────────
  //
  // `modes` 的 key 是 UUID。新建时生成一个，之后不再变 ——
  // `switch_mode` 节点的 `config.mode_id` 和 `default_mode` 都指向它。

  function addMode(name: string): string | null {
    if (!draft.value) return null
    const id = crypto.randomUUID()
    mutate(d => {
      d.modes[id] = { name, auto_run: {}, policies: {} }
    })
    return id
  }

  function updateMode(id: string, patch: Partial<SopSpec['modes'][string]>): void {
    mutate(d => {
      const m = d.modes[id]
      if (!m) return
      d.modes[id] = { ...m, ...patch }
    })
  }

  /** 删模式：顺带清掉引用它的节点配置和 `default_mode`，避免留下悬空引用。 */
  function removeMode(id: string): void {
    mutate(d => {
      delete d.modes[id]
      for (const n of d.nodes) {
        if (n.config && (n.config as { mode_id?: string }).mode_id === id) {
          const cfg = { ...(n.config as Record<string, unknown>) }
          delete cfg.mode_id
          n.config = cfg
        }
      }
      if (d.default_mode === id) d.default_mode = null
    })
  }

  // ── 策略操作 ────────────────────────────────────────────────────────
  //
  // 顶层 `policies` 是定义库，`modes.*.policies` 只存名字。

  function upsertPolicy(name: string, def: SopSpec['policies'][string]): void {
    mutate(d => {
      d.policies[name] = def
    })
  }

  function removePolicy(name: string): void {
    mutate(d => {
      delete d.policies[name]
      // 引用它的模式要一起清掉，否则保存时校验会报「未定义的策略」。
      for (const m of Object.values(d.modes)) {
        if (!m.policies) continue
        for (const [tool, names] of Object.entries(m.policies)) {
          const kept = names.filter(n => n !== name)
          if (kept.length) m.policies[tool] = kept
          else delete m.policies[tool]
        }
      }
    })
  }

  /** 有没有未保存的改动。切走前拿它问一句。 */
  function confirmDiscard(): boolean {
    return !dirty.value || window.confirm('这份 SOP 有未保存的改动，确定放弃吗？')
  }

  // ── 外部改动（磁盘是共享的，别人随时能改）────────────────────────────

  /**
   * `~/.lumina/sops/` 被人从外面改了。
   *
   * 三种情况必须分开处理，混成一种就会出人命：
   *
   * 1. 没打开这份 / 指纹没变 → 什么都不做；
   * 2. 打开了、**没有**未保存改动 → 直接换成新内容，不打扰用户；
   * 3. 打开了、**有**未保存改动 → 交给用户选（`externalChange`）。
   *
   * 第 3 种是重点：自动选哪边都是在丢用户的东西，必须他自己决定。
   */
  function onSopChangedNotice(n: SopChangedNotice): void {
    if (n.name !== sopName.value) return
    // 指纹相同 = 这就是手上这份（也挡掉自己保存触发的回声）。
    if (n.ok && n.fingerprint && n.fingerprint === baseHash.value) return
    if (mutedFor === n.name) return

    if (dirty.value) {
      externalChange.value = n
      return
    }

    if (!n.ok) {
      // 没在改，磁盘却坏了 / 被删了。记下来但不弹窗 —— 用户没准备处理它。
      error.value = n.deleted
        ? `${n.name} 已被删除`
        : `${n.name} 的磁盘内容暂时不可用：${n.errors.join('；')}`
      return
    }

    // 没改动 + 内容有效 → 直接同步，不需要用户点任何东西。
    void load(n.name)
  }
  bus.on('sop_changed', onSopChangedNotice)

  // 组件作用域结束就退订，否则热更新会把事件投给已经销毁的草稿。
  onScopeDispose(() => bus.off('sop_changed', onSopChangedNotice))

  /** 用户对「磁盘变了我这边也有改动」的裁决。 */
  async function resolveExternalChange(choice: 'keep-mine' | 'reload' | 'later'): Promise<void> {
    const n = externalChange.value
    if (!n) return
    externalChange.value = null

    if (choice === 'later') {
      // 先压住，别再弹。下次用户动草稿时自动解除（见 `mutate`）。
      mutedFor = n.name
      return
    }
    if (choice === 'reload') {
      await load(n.name)
      return
    }

    // 保留我的：用当前草稿覆盖磁盘。
    //
    // `expect_hash` 传 `null` 是**有意跳过指纹比对** —— 用户已经明说「我知道
    // 磁盘上有别人的改动，还是要我这份」。这时候再比一次指纹只会又撞 409。
    const s = draft.value
    if (!s) return
    saving.value = true
    error.value = ''
    try {
      await api.saveSop(n.name, s, null)
      await load(n.name)
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      saving.value = false
    }
  }

  return {
    sopName,
    draft,
    baseHash,
    dirty,
    loading,
    saving,
    error,
    loadErrors,
    externalChange,
    nodeMap,
    load,
    save,
    mutate,
    resolveExternalChange,
    addNode,
    removeNode,
    updateNode,
    setEntry,
    setPositions,
    addEdge,
    removeEdge,
    edgesOf,
    addMode,
    updateMode,
    removeMode,
    upsertPolicy,
    removePolicy,
    confirmDiscard,
  }
}

export type SopDraft = ReturnType<typeof useSopDraft>
