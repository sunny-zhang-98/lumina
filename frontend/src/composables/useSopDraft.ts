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
import { computed, ref, shallowRef } from 'vue'
import * as api from '@/api/flow'
import type { NextEdge, SopSpec, StepNode, StepType } from '@/api/flow'

/** 新建节点时给的默认标题，和画布上的按钮文字对齐。 */
const DEFAULT_TITLE: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  switch_mode: '切模式',
  prune: '清理过程消息',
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
  function addNode(type: StepType): string | null {
    const s = draft.value
    if (!s) return null
    const id = crypto.randomUUID()
    mutate(d => {
      d.nodes.push({ id, type, title: DEFAULT_TITLE[type], config: {}, next: [] })
    })
    return id
  }

  /** 删节点：同时清掉所有指向它的 `next`，否则会留下悬空连线（校验会拒）。 */
  function removeNode(id: string): void {
    mutate(d => {
      d.nodes = d.nodes.filter(n => n.id !== id)
      for (const n of d.nodes) n.next = n.next.filter(e => e.target !== id)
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
      if (n.next.some(e => e.target === target)) return
      n.next.push({ target, label: null })
    })
  }

  function removeEdge(source: string, target: string): void {
    mutate(d => {
      const n = d.nodes.find(x => x.id === source)
      if (!n) return
      n.next = n.next.filter(e => e.target !== target)
    })
  }

  function setEdgeLabel(source: string, target: string, label: string): void {
    mutate(d => {
      const n = d.nodes.find(x => x.id === source)
      if (!n) return
      const e = n.next.find(x => x.target === target)
      if (e) e.label = label.trim() || null
    })
  }

  /** 某节点的所有出口。 */
  function edgesOf(id: string): NextEdge[] {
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
      d.modes[id] = { name, trust_level: 3, allow: [], deny: [], auto_run: {}, policies: {} }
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

  return {
    sopName,
    draft,
    baseHash,
    dirty,
    loading,
    saving,
    error,
    loadErrors,
    nodeMap,
    load,
    save,
    mutate,
    addNode,
    removeNode,
    updateNode,
    setEntry,
    addEdge,
    removeEdge,
    setEdgeLabel,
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
