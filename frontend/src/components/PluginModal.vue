<script setup lang="ts">
/**
 * 插件面板：看谁在线、给本会话选实例、勾选要注入的状态、按需现取一次值。
 *
 * # 所有权
 *
 * [`ChatView`] 持有**会话级的服务端状态**（`state_selection` / `plugin_bindings`）
 * 与轮询定时器；本组件持有**本地编辑缓冲**，并自己发写请求（拿得到失败详情，
 * 失败回滚也在这一处），成功后 emit 回去。这个划分是有意的：写请求的对手方是
 * 这个面板上的控件，把错误处理放到父组件会让回滚逻辑离它要回滚的东西太远。
 *
 * # 只读模式
 *
 * 没有会话（`sessionId === null`）时**只读**：实例与勾选按角色默认显示成
 * 「本来会注入什么」，写操作全部禁用 —— 绑定表的键就是会话 id，空 id 写不进去
 * （`binding.rs::set` 直接早退）。但「现在取一次」**照常可用**，它是读操作，
 * 且端点本来就不需要会话，正是为这个场景设计的。
 *
 * # 最容易做错的地方：`null` 与 `[]`
 *
 * * `null` = 还没覆盖，**跟随角色默认**
 * * `[]` = 明确一个都不要
 *
 * 两者在界面上必须长得不一样，否则用户取消光所有勾选后，看到的和「角色默认本来
 * 就是空」一模一样，无从判断为什么没注入。所以：
 * **勾选框只产生数组，`null` 只能由「恢复跟随角色默认」那个按钮产生** ——
 * 从「跟随默认」取消一个勾选，得到的是「默认减去这一个」的显式数组，
 * 而不是 `null`（后者会把那个取消动作吃掉）。
 */
import { computed, ref, watch } from 'vue'
import {
  probeStates,
  setPluginBinding,
  setStateSelection,
  HttpError,
  type PluginInfo,
  type PluginInstance,
  type StateProbeResult,
  type PluginStateDef,
} from '@/api/chat'
import PluginSandbox from '@/components/PluginSandbox.vue'

const props = defineProps<{
  visible: boolean
  /** `null` = 还没有会话 —— 面板进入只读模式 */
  sessionId: string | null
  plugins: PluginInfo[]
  pluginsLoading: boolean
  /** 会话级覆盖；`null` = 跟随角色默认（与 `[]` 不同） */
  stateSelection: string[] | null
  /** 本会话**明确写过**的绑定，不含系统自动解析出来的 */
  bindings: Record<string, string>
  /** 当前所选角色的默认勾选，只读模式下用它显示「本来会注入什么」 */
  roleStateSelection: string[]
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  /** 请父组件重取插件列表（刷新按钮、或写入撞上 409 之后） */
  refresh: []
  'update:stateSelection': [states: string[] | null]
  'update:bindings': [bindings: Record<string, string>]
}>()

// ── 本地编辑缓冲 ─────────────────────────────────────────────────────────────

const localSelection = ref<string[] | null>(null)
const localBindings = ref<Record<string, string>>({})
/** 只读模式下用来挑「取哪一个实例的值」的纯本地选择（不写库，也不写绑定表） */
const localProbeInstance = ref<Record<string, string>>({})
const error = ref('')
/** 正在进行的**写**操作；`null` = 空闲。写期间禁用全部控件，避免并发写互相覆盖 */
const busy = ref<string | null>(null)
/**
 * 正在取值的插件 id。
 *
 * 与 `busy` 分开：探测最长要等 500ms（后端 `state.get` 超时），把它算进 `busy`
 * 会让整面板的勾选框在那半秒里全部变灰 —— 而用户此刻想做的可能正是改个勾选。
 */
const probing = ref<string | null>(null)

/**
 * 只在**打开时**和**换会话时**把 props 拷进本地，之后不再 watch。
 *
 * 这是为了避免重置循环：本地改动 → emit → 父组件更新 prop → watcher 又拷回来 →
 * 把用户刚点的那个勾吃掉。拷贝的时机必须是「一次交互的开始」，不能是「prop 变了」。
 */
watch(
  [() => props.visible, () => props.sessionId],
  ([visible]) => {
    if (!visible) return
    localSelection.value = props.stateSelection === null ? null : [...props.stateSelection]
    localBindings.value = { ...props.bindings }
    localProbeInstance.value = {}
    error.value = ''
  },
)

/**
 * 绑定由父组件轮询回来（`/api/plugins?session_id=`），这里跟着对齐。
 *
 * 为什么绑定**可以**跟 prop 走、而勾选不行：绑定有「后端在用户没操作时自己改」这
 * 种情况（`resolve` 规则 3 的自动绑定），不跟就会显示成过期值；勾选则只有用户在
 * 这个面板里改，跟 prop 反而会把刚点的那个勾吃掉。
 *
 * `busy` 期间不同步：那一刻 `localBindings` 里有一个**乐观更新**（用户刚选的、
 * 请求还没回来的值），此时用服务端的旧值覆盖它，下拉就会自己弹回去。
 * 等写请求回来，`selectInstance` 本就会用服务端回写的真相覆盖一次。
 */
watch(
  () => props.bindings,
  next => {
    if (!props.visible || busy.value !== null) return
    localBindings.value = { ...next }
  },
)

const readOnly = computed(() => props.sessionId === null)

/**
 * 实际会被注入的勾选：会话覆盖 > 角色默认。
 *
 * 界面显示的就是这个 —— 面板的意义是「让你看到模型看到的东西」，
 * 所以勾选框反映的是**效**，而横幅解释的是**为什么**。
 */
const effectiveSelection = computed<string[]>(
  () => localSelection.value ?? props.roleStateSelection ?? [],
)

const selectedSet = computed(() => new Set(effectiveSelection.value))

const banner = computed<{ text: string; tone: 'follow' | 'override' | 'none' }>(() => {
  if (readOnly.value) {
    const n = props.roleStateSelection.length
    return {
      text: n
        ? `还没有会话 —— 下面按角色默认显示（${n} 项）。开始对话后可以在这里改。`
        : '还没有会话 —— 角色默认没有勾选任何状态。开始对话后可以在这里改。',
      tone: 'none',
    }
  }
  if (localSelection.value === null) {
    return {
      text: `跟随角色默认（${props.roleStateSelection.length} 项）`,
      tone: 'follow',
    }
  }
  if (localSelection.value.length === 0) {
    return { text: '本会话已覆盖 —— 一个都不要', tone: 'override' }
  }
  return { text: `本会话已覆盖（${localSelection.value.length} 项）`, tone: 'override' }
})

// ── 实例解析 ─────────────────────────────────────────────────────────────────

/**
 * 本会话此刻会操作哪个实例 —— 与后端 [`plugins::binding::resolve`] 的规则一致。
 *
 * 关键在于**不要声称用户选了自动解析出来的那个**：`plugin_bindings` 里只含
 * 真正写过的绑定，所以这里按「绑定的还在线吗」再退化为「只有一个在线就用它」，
 * 并且把这个结果只当作**预览目标**，不写进 `localBindings`。
 */
function effectiveInstance(p: PluginInfo): string | null {
  const bound = localBindings.value[p.plugin_id]
  if (bound && p.instances.some(i => i.instance_id === bound)) return bound
  if (p.instances.length === 1) return p.instances[0]!.instance_id
  return null
}

/** 「现在取一次」打哪个实例：只读模式允许纯本地指定，否则就是上面那个。 */
function probeTarget(p: PluginInfo): string | null {
  if (readOnly.value) {
    const local = probeInstanceValue(p)
    if (local) return local
  }
  return effectiveInstance(p)
}

/**
 * 只读模式下那个取数选择器该显示什么。
 *
 * 挑过的实例离线后，选中的值就不在选项里了 —— `v-model` 遇到这种情况会显示**空白**，
 * 看起来像「坏了」。退回空串，让它显示成「（未选择）」。
 */
function probeInstanceValue(p: PluginInfo): string {
  const local = localProbeInstance.value[p.plugin_id]
  return local && p.instances.some(i => i.instance_id === local) ? local : ''
}

/* ── 取值：探测优先，其次插件推来的快照 ─────────────────────────────────────
 *
 * 探测结果存在**独立的** ref 里，绝不塞进 `plugins` 对象：列表每 3 秒被整个替换，
 * 任何挂在行上的可变状态每 tick 都会被抹掉。刷新时也不清缓存，只让它自然过期
 * （时间戳显示给用户看，由用户决定要不要重取）。 */

interface ProbeEntry {
  result: StateProbeResult
  at: number
}

const probeCache = ref<Record<string, ProbeEntry>>({})

function probeKey(pluginId: string, instanceId: string): string {
  return `${pluginId}.${instanceId}`
}

type ValueSource = 'none' | 'live' | 'snapshot' | 'pushed' | 'truncated' | 'missing'

interface StateRow {
  key: string
  /** 完整名 `<plugin_id>.<key>`，勾选与注入用的都是它 */
  full: string
  chinese_name: string
  description: string
  view_html: string | null
  checked: boolean
  /** 角色默认里也有它 —— 让用户看得出这个勾不是本会话加的 */
  isRoleDefault: boolean
  source: ValueSource
  value?: unknown
}

const SOURCE_LABEL: Record<ValueSource, string> = {
  none: '未取到',
  live: '实时',
  snapshot: '快照',
  pushed: '插件推送',
  truncated: '已截断',
  missing: '未取到',
}

function resolveValue(p: PluginInfo, s: PluginStateDef): { source: ValueSource; value?: unknown } {
  const inst = probeTarget(p)
  if (!inst) return { source: 'none' }

  const entry = probeCache.value[probeKey(p.plugin_id, inst)]
  if (entry) {
    const r = entry.result
    if (Object.prototype.hasOwnProperty.call(r.values, s.key)) {
      if (r.truncated.includes(s.key)) return { source: 'truncated', value: r.values[s.key] }
      return {
        source: r.snapshot_keys.includes(s.key) ? 'snapshot' : 'live',
        value: r.values[s.key],
      }
    }
    if (r.missing.includes(s.key)) return { source: 'missing' }
  }

  // 还没探测过（或这次没取到）：退回插件主动推来的快照。它可能更旧，
  // 但总比空白强 —— 而且会标出来源，不会冒充权威值。
  const row: PluginInstance | undefined = p.instances.find(i => i.instance_id === inst)
  if (row && Object.prototype.hasOwnProperty.call(row.state_values, s.key)) {
    const v = row.state_values[s.key]
    if (v !== null && v !== undefined) return { source: 'pushed', value: v }
  }
  return { source: 'none' }
}

/**
 * 一次算出整张卡片的行 —— 模板里对每个状态调好几次函数的话，一是重复算，
 * 二是类型收窄在模板表达式之间不成立（`kind === 'none'` 的判断管不到另一处调用）。
 */
function stateRows(p: PluginInfo): StateRow[] {
  return p.states.map(s => {
    const full = `${p.plugin_id}.${s.key}`
    const { source, value } = resolveValue(p, s)
    return {
      key: s.key,
      full,
      chinese_name: s.chinese_name || s.key,
      description: s.description,
      view_html: s.view_html,
      checked: selectedSet.value.has(full),
      isRoleDefault: props.roleStateSelection.includes(full),
      source,
      value,
    }
  })
}

function probeAge(pluginId: string): string {
  const inst = probeTargetOf(pluginId)
  if (!inst) return ''
  const entry = probeCache.value[probeKey(pluginId, inst)]
  if (!entry) return ''
  const secs = Math.max(0, Math.round((Date.now() - entry.at) / 1000))
  return secs < 5 ? '刚刚' : `${secs} 秒前`
}

function probeTargetOf(pluginId: string): string | null {
  const p = props.plugins.find(x => x.plugin_id === pluginId)
  return p ? probeTarget(p) : null
}

// ── 写：实例绑定 ─────────────────────────────────────────────────────────────

const AUTO = '__auto__'

/** 单选组的当前值。绑定指向一个已离线的实例时，那个 id 仍然要原样显示出来。 */
function bindingValue(p: PluginInfo): string {
  return localBindings.value[p.plugin_id] ?? AUTO
}

/** 绑定指向的实例已不在线 —— 需要给 `v-model` 补一个选项，否则下拉会显示空白。 */
function staleBinding(p: PluginInfo): string | null {
  const bound = localBindings.value[p.plugin_id]
  if (!bound) return null
  return p.instances.some(i => i.instance_id === bound) ? null : bound
}

async function selectInstance(p: PluginInfo, raw: string): Promise<void> {
  if (busy.value) return
  const next = raw === AUTO ? null : raw
  const prev = localBindings.value[p.plugin_id] ?? null

  // 乐观更新：先动界面，失败再回滚
  const optimistic = { ...localBindings.value }
  if (next === null) delete optimistic[p.plugin_id]
  else optimistic[p.plugin_id] = next
  localBindings.value = optimistic
  error.value = ''

  // 还没有会话：不能写绑定表（没有 session_id）。把选择往上抛，由父组件
  // 暂存成 pendingBindings，随第一条消息一起 POST。这里不发请求。
  if (!props.sessionId) {
    emit('update:bindings', { ...optimistic })
    return
  }

  busy.value = `bind:${p.plugin_id}`

  try {
    const res = await setPluginBinding(props.sessionId, p.plugin_id, next)
    // 用服务端回写的真相覆盖，而不是假设我们猜对了
    localBindings.value = { ...res.bindings }
    emit('update:bindings', { ...res.bindings })
  } catch (e) {
    // 回滚：不回滚的话，单选组会显示一个下一轮不会生效的实例
    const rolled = { ...localBindings.value }
    if (prev === null) delete rolled[p.plugin_id]
    else rolled[p.plugin_id] = prev
    localBindings.value = rolled
    error.value = e instanceof Error ? e.message : String(e)
    // 409 = 那个实例已经掉线了 —— 本地的插件列表已经过期，请父组件重取
    if (e instanceof HttpError && e.status === 409) emit('refresh')
  } finally {
    busy.value = null
  }
}

// ── 写：状态勾选 ─────────────────────────────────────────────────────────────

/**
 * 勾选框**只产生数组**（见文件头）。从「跟随角色默认」出发取消一个勾选，
 * 得到的是「默认减去这一个」，这正是用户按下那个勾时想要的结果。
 */
async function toggleState(full: string, on: boolean): Promise<void> {
  if (readOnly.value || busy.value) return
  const prev = localSelection.value
  const base = prev ?? [...props.roleStateSelection]
  const next = on
    ? base.includes(full)
      ? [...base]
      : [...base, full]
    : base.filter(s => s !== full)

  localSelection.value = next
  await writeSelection(next, prev)
}

/** 「恢复跟随角色默认」—— **唯一**产生 `null` 的入口。 */
async function followRoleDefault(): Promise<void> {
  if (readOnly.value || busy.value) return
  const prev = localSelection.value
  localSelection.value = null
  await writeSelection(null, prev)
}

async function writeSelection(
  next: string[] | null,
  prev: string[] | null,
): Promise<void> {
  busy.value = 'selection'
  error.value = ''
  try {
    const res = await setStateSelection(props.sessionId!, next)
    // 服务端回写的 `state_selection` 才是真相（比如 null 会原样回 null）
    localSelection.value = res.state_selection
    emit('update:stateSelection', res.state_selection)
  } catch (e) {
    localSelection.value = prev
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    busy.value = null
  }
}

// ── 写：无法识别的勾选 ───────────────────────────────────────────────────────

const knownStates = computed(() => {
  const out = new Set<string>()
  for (const p of props.plugins) {
    for (const s of p.states) out.add(`${p.plugin_id}.${s.key}`)
  }
  return out
})

/**
 * 指向已卸载 / 已不再声明 / 插件记录被删掉的状态的勾选。
 *
 * 它必须**可见可删**：后端遇到这种勾选只会跳过（不该让整轮对话失败），
 * 于是它会永远留在 `state_selection` 里。看不见的话，用户会被一个
 * 不存在的勾选卡住 —— 明明取消了所有看得见的，注入块里却还有东西。
 */
const unknownSelections = computed(() =>
  (localSelection.value ?? []).filter(s => !knownStates.value.has(s)),
)

async function dropUnknown(full: string): Promise<void> {
  if (readOnly.value || busy.value || localSelection.value === null) return
  const prev = localSelection.value
  const next = localSelection.value.filter(s => s !== full)
  localSelection.value = next
  await writeSelection(next, prev)
}

// ── 读：现在取一次 ───────────────────────────────────────────────────────────

async function probe(p: PluginInfo): Promise<void> {
  const inst = probeTarget(p)
  if (!inst) {
    error.value = p.instances.length > 1
      ? `插件 \`${p.plugin_id}\` 有多个实例在线，先选一个再取值。`
      : `插件 \`${p.plugin_id}\` 当前没有实例在线。`
    return
  }
  probing.value = p.plugin_id
  error.value = ''
  try {
    const keys = p.states.map(s => s.key)
    const result = await probeStates(p.plugin_id, inst, keys)
    probeCache.value = {
      ...probeCache.value,
      [probeKey(p.plugin_id, inst)]: { result, at: Date.now() },
    }
    // 插件在线但这次没取到（超时 / 报 ok:false）：把原因原样摆出来，
    // 而不是显示成「值是空的」——那两件事完全不同。
    // 实例**离线**的情况不报成错误：卡片上已经有「离线」徽标了，而这是查看一个
    // 刚变陈旧的面板时的正常现象，不是故障；红条只会让正常情况看起来像坏了。
    if (result.error && result.online) error.value = `${p.plugin_id}：${result.error}`
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    probing.value = null
  }
}

function close(): void {
  emit('update:visible', false)
}
</script>

<template>
  <Teleport to="body">
    <div v-if="visible" class="modal-overlay" @click.self="close">
      <div class="modal-card">
        <div class="modal-header">
          <h2><Icon name="plugin" :size="16" /> 外部插件</h2>
          <div class="modal-header-actions">
            <button class="btn" :disabled="pluginsLoading" @click="emit('refresh')">
              {{ pluginsLoading ? '刷新中…' : '刷新' }}
            </button>
            <button class="btn-close" @click="close"><Icon name="close" :size="14" /></button>
          </div>
        </div>

        <div v-if="readOnly" class="banner none">{{ banner.text }}</div>
        <div v-else :class="['banner', banner.tone]">
          <span>{{ banner.text }}</span>
          <button
            v-if="localSelection !== null"
            class="btn"
            :disabled="busy !== null"
            @click="followRoleDefault"
          >恢复跟随角色默认</button>
        </div>

        <div class="modal-body" v-if="pluginsLoading && plugins.length === 0">
          <div class="modal-empty">加载中...</div>
        </div>

        <div class="modal-body" v-else-if="plugins.length === 0">
          <div class="plugin-empty">
            <p>还没有插件注册进来。</p>
            <p class="plugin-empty-hint">
              插件通过 WebSocket 长连接接入：连上 <code>/api/plugin-ws</code> 后
              报备自己的工具与状态。握手需要 <code>PLUGIN_REGISTER_TOKEN</code>，
              服务端未配置时该端点返回 503。
            </p>
            <p class="plugin-empty-hint">
              想先试一个，见 <code>plugin/tests/smoke_ws.py</code>。
            </p>
          </div>
        </div>

        <div class="modal-body" v-else>
          <div v-if="error" class="error-banner">{{ error }}</div>

          <div v-for="p in plugins" :key="p.plugin_id" class="plugin-item">
            <div class="plugin-head">
              <span class="plugin-id">{{ p.plugin_id }}</span>
              <span :class="['plugin-status', p.online ? 'ok' : 'error']">
                {{ p.online ? '在线' : '离线' }}
              </span>
              <span class="plugin-version" v-if="p.version">v{{ p.version }}</span>
              <button
                class="btn btn-warning"
                :disabled="probing !== null"
                @click="probe(p)"
              >{{ probing === p.plugin_id ? '取值中…' : '现在取一次' }}</button>
            </div>

            <!-- 实例：会话中可改（写绑定）；无会话时也允许预选，随第一条消息一起带出 -->
            <div class="plugin-meta">
              <span class="meta-key">实例</span>
              <select
                class="instance-select"
                :value="bindingValue(p)"
                :disabled="busy !== null"
                @change="selectInstance(p, ($event.target as HTMLSelectElement).value)"
              >
                <option :value="AUTO">自动（由系统决定）</option>
                <option v-if="staleBinding(p)" :value="staleBinding(p)">
                  {{ staleBinding(p) }}（已离线）
                </option>
                <option v-for="i in p.instances" :key="i.instance_id" :value="i.instance_id">
                  {{ i.instance_id }}{{ i.label ? ` · ${i.label}` : '' }}
                </option>
              </select>
            </div>

            <div class="plugin-meta" v-if="p.instances.length === 0 && p.last_seen_at">
              <span class="meta-key">上次在线</span>
              <code class="meta-value">{{ new Date(p.last_seen_at).toLocaleString() }}</code>
            </div>

            <div class="plugin-tools">
              <span class="meta-key">工具</span>
              <span class="tool-chips" v-if="p.tools.length">
                <code v-for="n in p.tools" :key="n" class="tool-chip">{{ n }}</code>
              </span>
              <span v-else class="tool-chips muted">（无）</span>
              <span class="meta-note">需在「角色」面板中勾选后 LLM 才能调用</span>
            </div>

            <div class="states-block" v-if="p.states.length">
              <div class="states-head">
                <span class="meta-key">状态</span>
                <span class="meta-note">
                  勾选后每轮把值注入系统提示词（不进消息历史）
                  <template v-if="probeAge(p.plugin_id)"> · 取值于 {{ probeAge(p.plugin_id) }}</template>
                </span>
              </div>

              <div v-for="row in stateRows(p)" :key="row.key" class="state-row">
                <label class="state-check">
                  <input
                    type="checkbox"
                    :checked="row.checked"
                    :disabled="readOnly || busy !== null"
                    @change="toggleState(row.full, ($event.target as HTMLInputElement).checked)"
                  />
                  <span class="state-labels">
                    <span class="state-cn">{{ row.chinese_name }}</span>
                    <code class="state-key">{{ row.key }}</code>
                    <span
                      v-if="row.isRoleDefault"
                      class="state-badge role"
                      title="角色默认里勾了它"
                    >角色默认</span>
                  </span>
                </label>

                <div class="state-value">
                  <span v-if="row.source === 'none'" class="value-none">未取到</span>
                  <template v-else>
                    <span :class="['value-src', row.source]">{{ SOURCE_LABEL[row.source] }}</span>
                    <PluginSandbox
                      v-if="row.view_html"
                      :html="row.view_html"
                      :data="row.value"
                    />
                    <pre v-else class="value-pre">{{ JSON.stringify(row.value, null, 2) }}</pre>
                  </template>
                  <div class="state-desc" v-if="row.description">{{ row.description }}</div>
                </div>
              </div>
            </div>
            <div class="plugin-meta" v-else>
              <span class="meta-key">状态</span>
              <span class="tool-chips muted">（无）</span>
            </div>
          </div>

          <!-- 无法识别的勾选：可见可删，见脚本里的说明 -->
          <div v-if="unknownSelections.length" class="unknown-block">
            <div class="unknown-head">
              <Icon name="warnFilled" :size="12" /> 有 {{ unknownSelections.length }} 项勾选指向已不存在的状态
              <span class="meta-note">插件离线或已不再声明它们；注入时会被跳过</span>
            </div>
            <div class="tool-chips">
              <button
                v-for="u in unknownSelections"
                :key="u"
                class="unknown-chip"
                :disabled="readOnly || busy !== null"
                title="点击移除"
                @click="dropUnknown(u)"
              >{{ u }} <Icon name="close" :size="11" /></button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 680px;
  max-width: 92vw;
  max-height: 78vh;
  display: flex;
  flex-direction: column;
  box-shadow: var(--ds-shadow-modal);
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.modal-header h2 {
  font-size: 1.1rem;
  margin: 0;
}

.modal-header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}


.btn-refresh:hover:not(:disabled) { background: var(--ds-border); }

.btn-close {
  background: none;
  border: none;
  font-size: 1.1rem;
  cursor: pointer;
  color: var(--ds-text-soft);
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
}

.btn-close:hover { background: var(--ds-surface-2); color: var(--ds-text-strong); }

/* ── 勾选来源横幅：null 与 [] 必须长得不一样 ─────────────────────────────── */
.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 20px;
  font-size: 0.8rem;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.banner.follow { background: var(--ds-primary-bg); color: var(--ds-primary-hover); }
.banner.override { background: var(--ds-warning-bg); color: var(--ds-warning); }
.banner.none { background: var(--ds-surface); color: var(--ds-text-soft); }


.btn-follow:hover:not(:disabled) { background: var(--ds-surface-3); }

.modal-body {
  overflow-y: auto;
  padding: 8px 16px 16px;
  flex: 1;
}

.modal-empty {
  text-align: center;
  color: var(--ds-text-dim);
  padding: 32px 0;
  font-size: 0.9rem;
}

.error-banner {
  margin-top: 8px;
  padding: 8px 12px;
  background: var(--ds-danger-bg);
  border: 1px solid var(--ds-danger-border-soft);
  border-radius: var(--ds-r-sm);
  color: var(--ds-danger);
  font-size: 0.8rem;
  line-height: 1.5;
  word-break: break-word;
}

.plugin-empty {
  padding: 24px 8px;
  color: var(--ds-text-soft);
  font-size: 0.88rem;
  line-height: 1.7;
}

.plugin-empty p { margin: 0 0 8px; }

.plugin-empty-hint { color: var(--ds-text-dim); font-size: 0.82rem; }

.plugin-empty code {
  font-family: var(--ds-font-mono);
  background: var(--ds-surface-2);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
  font-size: 0.78rem;
}

.plugin-item {
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  padding: 12px 14px;
  margin-top: 8px;
}

.plugin-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 10px;
}

.plugin-id {
  font-family: var(--ds-font-mono);
  font-weight: 600;
  font-size: 0.95rem;
}

.plugin-status {
  font-size: 0.72rem;
  padding: 1px 8px;
  border-radius: var(--ds-r-md);
  flex-shrink: 0;
}

.plugin-status.ok { background: var(--ds-success-bg); color: var(--ds-success); }
.plugin-status.error { background: var(--ds-danger-bg); color: var(--ds-danger); }

.plugin-version { font-size: 0.75rem; color: var(--ds-text-dim); }


.btn-probe:hover:not(:disabled) { background: var(--ds-accent-bg); }

.plugin-meta,
.plugin-tools {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 0.8rem;
  margin-top: 5px;
  flex-wrap: wrap;
}

.meta-key {
  color: var(--ds-text-dim);
  flex-shrink: 0;
  min-width: 56px;
  font-size: 0.75rem;
}

.meta-value {
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  color: var(--ds-text);
  word-break: break-all;
}

.meta-note {
  font-size: 0.7rem;
  color: var(--ds-text-dim);
}

.instance-select {
  padding: 3px 8px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  font-size: 0.78rem;
  font-family: inherit;
  background: var(--ds-surface);
  outline: none;
  max-width: 260px;
}

.instance-select:focus { border-color: var(--ds-primary); }
.instance-select:disabled { background: var(--ds-surface); color: var(--ds-text-dim); }

.tool-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  align-items: center;
}

.tool-chips.muted { color: var(--ds-text-dim); font-size: 0.75rem; }

.tool-chip {
  font-family: var(--ds-font-mono);
  font-size: 0.72rem;
  background: var(--ds-primary-bg);
  color: var(--ds-primary-hover);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
}

/* ── 状态行 ─────────────────────────────────────────────────────────────── */
.states-block {
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px dashed var(--ds-border);
}

.states-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 6px;
}

.state-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 6px 0;
  border-bottom: 1px solid var(--ds-surface-2);
}

.state-row:last-child { border-bottom: none; }

.state-check {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  cursor: pointer;
  flex: 0 0 auto;
  min-width: 180px;
}

.state-check input { margin-top: 2px; cursor: pointer; }
.state-check input:disabled { cursor: not-allowed; }

.state-labels {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.state-cn { font-size: 0.85rem; color: var(--ds-text); }

.state-key {
  font-family: var(--ds-font-mono);
  font-size: 0.72rem;
  background: var(--ds-surface-2);
  color: var(--ds-text);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
}

.state-badge.role {
  font-size: 0.66rem;
  background: var(--ds-primary-bg);
  color: var(--ds-primary-hover);
  padding: 1px 6px;
  border-radius: var(--ds-r-md);
}

.state-value {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.value-src {
  font-size: 0.66rem;
  padding: 1px 6px;
  border-radius: var(--ds-r-md);
  align-self: flex-start;
}

.value-src.live { background: var(--ds-success-bg); color: var(--ds-success); }
.value-src.snapshot { background: var(--ds-accent-bg); color: var(--ds-accent); }
.value-src.pushed { background: var(--ds-surface-2); color: var(--ds-text-soft); }
.value-src.truncated { background: var(--ds-warning-bg); color: var(--ds-warning); }
.value-src.missing { background: var(--ds-danger-bg); color: var(--ds-danger); }

.value-none { font-size: 0.75rem; color: var(--ds-text-dim); }

.value-pre {
  margin: 0;
  padding: 6px 8px;
  background: var(--ds-surface);
  border-radius: var(--ds-r-sm);
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  color: var(--ds-text);
  white-space: pre-wrap;
  word-break: break-all;
  max-height: 140px;
  overflow-y: auto;
}

.state-desc {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  line-height: 1.5;
}

/* ── 无法识别的勾选 ─────────────────────────────────────────────────────── */
.unknown-block {
  margin-top: 12px;
  padding: 10px 12px;
  background: var(--ds-warning-bg);
  border: 1px solid var(--ds-warning-border);
  border-radius: var(--ds-r-md);
}

.unknown-head {
  font-size: 0.78rem;
  color: var(--ds-warning);
  margin-bottom: 6px;
  display: flex;
  align-items: baseline;
  gap: 8px;
  flex-wrap: wrap;
}

.unknown-chip {
  font-family: var(--ds-font-mono);
  font-size: 0.72rem;
  background: var(--ds-surface);
  border: 1px solid var(--ds-warning-border);
  color: var(--ds-warning);
  padding: 2px 8px;
  border-radius: var(--ds-r-md);
  cursor: pointer;
}

.unknown-chip:hover:not(:disabled) { background: var(--ds-warning-bg); }
.unknown-chip:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
