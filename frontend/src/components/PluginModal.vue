<script setup lang="ts">
/**
 * 插件面板：看谁在线、给本会话选实例。
 *
 * # 所有权
 *
 * [`ChatView`] 持有**会话级的服务端状态**（`plugin_bindings`）与轮询定时器；
 * 本组件持有**本地编辑缓冲**，并自己发写请求（拿得到失败详情，失败回滚也在
 * 这一处），成功后 emit 回去。这个划分是有意的：写请求的对手方是这个面板上的
 * 控件，把错误处理放到父组件会让回滚逻辑离它要回滚的东西太远。
 *
 * # 只读模式
 *
 * 没有会话（`sessionId === null`）时**只读**：实例按角色默认显示成「本来会用
 * 哪个」，写操作全部禁用 —— 绑定表的键就是会话 id，空 id 写不进去
 * （`binding.rs::set` 直接早退）。
 */
import { computed, ref, watch } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import {
  setPluginBinding,
  HttpError,
  type PluginInfo,
} from '@/api/chat'

const props = defineProps<{
  visible: boolean
  /** `null` = 还没有会话 —— 面板进入只读模式 */
  sessionId: string | null
  plugins: PluginInfo[]
  pluginsLoading: boolean
  /** 本会话**明确写过**的绑定，不含系统自动解析出来的 */
  bindings: Record<string, string>
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  /** 请父组件重取插件列表（刷新按钮、或写入撞上 409 之后） */
  refresh: []
  'update:bindings': [bindings: Record<string, string>]
}>()

// ── 本地编辑缓冲 ─────────────────────────────────────────────────────────────

const localBindings = ref<Record<string, string>>({})
const error = ref('')
/** 正在进行的**写**操作；`null` = 空闲。写期间禁用全部控件，避免并发写互相覆盖 */
const busy = ref<string | null>(null)

/**
 * 只在**打开时**和**换会话时**把 props 拷进本地，之后不再 watch。
 *
 * 这是为了避免重置循环：本地改动 → emit → 父组件更新 prop → watcher 又拷回来 →
 * 把用户刚选的那个实例吃掉。拷贝的时机必须是「一次交互的开始」。
 */
watch(
  [() => props.visible, () => props.sessionId],
  ([visible]) => {
    if (!visible) return
    localBindings.value = { ...props.bindings }
    error.value = ''
  },
)

/**
 * 绑定由父组件轮询回来（`/api/plugins?session_id=`），这里跟着对齐。
 *
 * 为什么绑定**可以**跟 prop 走：绑定有「后端在用户没操作时自己改」这种情况
 * （`resolve` 规则 3 的自动绑定），不跟就会显示成过期值。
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

function close(): void {
  emit('update:visible', false)
}

/** ElDialog 的双向绑定，桥接到 `visible` prop / `update:visible` 事件。 */
const dialogVisible = computed({
  get: () => props.visible,
  set: (v: boolean) => emit('update:visible', v),
})
</script>

<template>
  <ElDialog
    v-model="dialogVisible"
    width="680px"
    top="8vh"
    append-to-body
    destroy-on-close
    class="plugin-dialog"
  >
    <template #header>
      <div class="modal-header">
        <h2><Icon name="plugin" :size="16" /> 外部插件</h2>
        <div class="modal-header-actions">
          <button class="btn" :disabled="pluginsLoading" @click="emit('refresh')">
            {{ pluginsLoading ? '刷新中…' : '刷新' }}
          </button>
        </div>
      </div>
    </template>

    <div class="modal-card">
      <div class="modal-body" v-if="pluginsLoading && plugins.length === 0">
        <div class="modal-empty">加载中...</div>
      </div>

      <div class="modal-body" v-else-if="plugins.length === 0">
        <div class="plugin-empty">
          <p>还没有插件注册进来。</p>
          <p class="plugin-empty-hint">
            插件通过 WebSocket 长连接接入：连上 <code>/api/plugin-ws</code> 后
            报备自己的工具。握手需要 <code>PLUGIN_REGISTER_TOKEN</code>，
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
        </div>
      </div>
    </div>
  </ElDialog>
</template>

<style scoped>
.modal-card {
  display: flex;
  flex-direction: column;
  max-height: 66vh;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.modal-header h2 {
  font-size: 1.1rem;
  margin: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}

.modal-header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.modal-body {
  overflow-y: auto;
  padding: 0;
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

.plugin-empty-hint { font-size: 0.8rem; color: var(--ds-text-dim); }

.plugin-empty-hint code {
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  background: var(--ds-surface-2);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
}

.plugin-item {
  padding: 12px 16px;
  border-bottom: 1px solid var(--ds-border);
}

.plugin-item:last-child { border-bottom: none; }

.plugin-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}

.plugin-id {
  font-family: var(--ds-font-mono);
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--ds-text);
}

.plugin-status {
  font-size: 0.7rem;
  padding: 1px 6px;
  border-radius: var(--ds-r-md);
}

.plugin-status.ok { background: var(--ds-success-bg); color: var(--ds-success); }
.plugin-status.error { background: var(--ds-danger-bg); color: var(--ds-danger); }

.plugin-version {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  font-family: var(--ds-font-mono);
}

.plugin-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.meta-key {
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  min-width: 56px;
  flex-shrink: 0;
}

.meta-value {
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  color: var(--ds-text);
}

.meta-note {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
}

.instance-select {
  font-size: 0.8rem;
  padding: 2px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  font-family: inherit;
  background: var(--ds-surface);
  outline: none;
  max-width: 260px;
}

.instance-select:focus { border-color: var(--ds-primary); }
.instance-select:disabled { background: var(--ds-surface); color: var(--ds-text-dim); }

.plugin-tools {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 4px;
}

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
</style>
