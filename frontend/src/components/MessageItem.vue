<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import type { ContentBlock, Message, MessageAction, ToolRender, ToolUseBlock } from '@/api/chat'
import { useChatSession } from '@/stores/session'
import { renderToolTemplate, renderToolText, getToolTemplate, getToolArgsLabel, getToolPreviewTpl, isSandboxedTool, findToolName } from '@/utils/toolTemplate'
import { muteSound } from '@/utils/sound'
import { assetUrl } from '@/api/chat'
import PluginSandbox from '@/components/PluginSandbox.vue'

/**
 * 单条消息。拆出来**只为性能**：父组件 `ChatView` 的 render 只读 `msg.id / msg.role`，
 * 不再读 `msg.content` 里的 `block.html` 等 —— 那些读取现在归本组件。于是流式时
 * 原地改当前那条 `msg`，只有这一个实例重渲，父组件与其他历史条目的组件树不参与 diff。
 *
 * **刻意不用 `v-memo`**：流式是原地改 `msg.content`（数组引用不变、元素属性在变），
 * `v-memo` 浅比较引用会判「没变」而跳过重渲，正在增长的文字会被冻住。隔离靠上面
 * 那层「读在哪」，不靠记忆化。
 */
const props = defineProps<{
  msg: Message
  /**
   * 当前 SOP 的模式表（`mode_id` → 定义）。`mode` 记录只存 id，
   * 模式名要按它现查 —— 模式改名后老记录显示的名字跟着变才是对的。
   */
  sopModes?: Record<string, { name: string }>
}>()

const emit = defineEmits<{
  /** 批准一次工具调用 */
  approve: [toolUseId: string]
  /** 拒绝一次工具调用，理由可选 */
  deny: [toolUseId: string, reason?: string]
  /** 打开全屏预览 */
  preview: [block: ToolUseBlock]
  /** 点「继续」接着跑被中断的一轮 */
  continue: []
}>()

// 拒绝理由输入框的开合状态收敛在**本条消息**内部：一张卡在拒绝时，别的卡不必知道。
const denyingToolId = ref<string | null>(null)
const denyReason = ref('')

/**
 * 点图看原图：直接开新标签。
 *
 * 不做自定义灯箱 —— 浏览器自带的看图界面就能缩放、另存、在新标签里并排对比，
 * 为这点需求维护一套遮罩层不划算。
 */
function openImage(assetId: string): void {
  window.open(assetUrl(assetId), '_blank', 'noopener')
}

/**
 * 本条消息是否含工具卡。含工具的消息气泡放宽到整行 —— 工具预览是 iframe
 * （`width:100%`），不参与 max-content 计算，气泡若照着文字收缩，宽 diff
 * 就只能在窄气泡里横向滚。见 `<style>` 里 `.message.wide`。
 */
const hasTool = computed(() =>
  props.msg.content.some(b => b.type === 'tool_use' || b.type === 'tool_result'),
)

/** 本消息的根节点，用来把审批按钮滚回视野。 */
const rootEl = ref<HTMLElement | null>(null)

/**
 * 预览 iframe 长高后，**仅当本条有 pending 审批**时，把那张卡的审批按钮滚进视野。
 *
 * 根因：预览是分两拍到的（先 `tool_call` 出矮卡片，再 `tool_approval_required` 带预览），
 * iframe 挂上后异步长高，卡片变长会把按钮顶到可视区外，而此刻没人再滚。
 * `block:'nearest'` 只做最小滚动 —— 按钮已在视野里就不动，不会打断阅读。
 */
function scrollApprovalIntoView(): void {
  nextTick(() => {
    rootEl.value?.querySelector('.approval-actions')?.scrollIntoView({ block: 'nearest' })
  })
}

/** 补滚的尾巴定时器，见 `onPreviewResize`。 */
let previewScrollTimer: number | null = null

function onPreviewResize(): void {
  const pending = props.msg.content.some(
    b => b.type === 'tool_use' && b.approvalStatus === 'pending',
  )
  if (!pending) return
  scrollApprovalIntoView()
  // iframe 高度是 `transition: height .15s` 长出来的：上面这一滚落到的是「长到一半」
  // 的位置，过渡走完按钮又被推出去，而 transitionend 不会再冒一次 resize —— 按钮就
  // 停在被遮住的地方。所以过渡结束后补最后一次滚动。
  if (previewScrollTimer !== null) clearTimeout(previewScrollTimer)
  previewScrollTimer = window.setTimeout(scrollApprovalIntoView, 220)
}

/** 预览数据转成模板上下文：不是对象就包一层空对象（模板里 `{{ x }}` 会取到 undefined）。 */
function asData(v: unknown): Record<string, unknown> {
  return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {}
}

/**
 * 待审批卡上的预览 HTML：工具声明的 `tpl.preview` + 预览数据。
 *
 * 空串 = 没有模板或没有数据，调用方回落到 JSON 展示。
 * 产物不可信 → 必须经 `PluginSandbox`（沙箱 iframe）渲染。
 */
function previewHtmlOf(block: ToolUseBlock): string {
  const tpl = getToolPreviewTpl(session.allTools, renderNameOf(block))
  if (!tpl || block.previewData === undefined) return ''
  return renderToolTemplate(tpl, asData(block.previewData))
}

/** 预览数据里带的一行摘要（约定字段 `summary`）；没有就空串。 */
function previewSummaryOf(block: ToolUseBlock): string {
  const s = asData(block.previewData)['summary']
  return typeof s === 'string' ? s : ''
}

/**
 * 工具结果的渲染 HTML：`view` 直接给现成的、`tpl` 现场渲染；都没有则空串
 * （调用方回落到 `tpl.result` / 纯文本）。
 */
function resultHtmlOf(render: ToolRender | undefined, content: string): string {
  if (!render) return ''
  if (render.kind === 'view') return render.html
  return renderToolTemplate(render.template, { ...asData(render.data), result: content })
}

function startDeny(id: string): void {
  // 点「拒绝」本身就是人在跟前的信号 —— 那 9 秒的提醒到此为止，
  // 不必等填完理由点「确认拒绝」。
  muteSound('alert')
  denyingToolId.value = id
  denyReason.value = ''
}

function cancelDeny(): void {
  denyingToolId.value = null
  denyReason.value = ''
}

function confirmDeny(): void {
  if (!denyingToolId.value) return
  emit('deny', denyingToolId.value, denyReason.value.trim() || undefined)
  cancelDeny()
}

/**
 * 这条消息自己的时间。
 *
 * 必须读 `msg.timestamp` —— 以前是无参的 `new Date()`，渲染时刻取当下，
 * 于是所有历史消息都显示「刚才」。`timestamp` 为 0 的是还没落库的流式消息
 * （见 `runStateToMessage`），那种才退回当前时间。
 */
function formatTime(): string {
  const t = props.msg.timestamp > 0 ? new Date(props.msg.timestamp) : new Date()
  return t.toLocaleTimeString('zh-CN', {
    hour: '2-digit',
    minute: '2-digit',
  })
}

const session = useChatSession()

function trustLabel(level: number): string {
  return session.trustLevels.find(t => t.level === level)?.label ?? `${level} 档`
}

/**
 * 本条 assistant 消息这一次调用的上下文大小。
 *
 * 只算输入侧三项：`input_tokens` 与 `cache_read_input_tokens` 互斥（见
 * `TokenUsage` 注释），缓存写入也要算 —— 它们都会真实进入本次请求。
 * `output_tokens` 是这次调用的产出，不是喂进去的内容，不能算在内。
 *
 * 0 / 非 assistant = provider 没报 usage，调用方据此不渲染。
 */
const contextTokens = computed<number>(() => {
  const u = props.msg.usage
  if (!u) return 0
  return u.input_tokens + u.cache_read_input_tokens + u.cache_creation_input_tokens
})

/**
 * 本次调用的缓存命中率：cache_read ÷ 输入侧三项之和。
 * 口径与 `UsageMeter` / `SessionPanel` 一致。分母 0 返回 null —— 不显示，
 * 因为「0%」会被读成「命中率差」，而实际是「没发生过输入」。
 */
const hitRate = computed<string | null>(() => {
  const u = props.msg.usage
  if (!u) return null
  const total = u.input_tokens + u.cache_read_input_tokens + u.cache_creation_input_tokens
  if (total <= 0) return null
  return `${((u.cache_read_input_tokens / total) * 100).toFixed(1)}%`
})

/**
 * 悬停提示：带上**具体数字**，不只是口径说明。
 * 缩写成 `12.3k` 之后看不出原始值，看同一会话里两条差多少细节全靠它。
 */
const contextTitle = computed<string>(() => {
  const u = props.msg.usage
  if (!u) return ''
  const lines = [
    `本次请求喂给模型的上下文：${contextTokens.value.toLocaleString()} token`,
    `输入（未命中缓存）：${u.input_tokens.toLocaleString()}`,
    `缓存命中：${u.cache_read_input_tokens.toLocaleString()}`,
    `缓存写入：${u.cache_creation_input_tokens.toLocaleString()}`,
  ]
  if (hitRate.value) lines.push(`缓存命中率：${hitRate.value}`)
  lines.push('', '上下文 = 输入 + 缓存命中 + 缓存写入（不含输出）')
  return lines.join('\n')
})

/** 10480 → "10.5k"。与 `UsageMeter` 同口径（那边是组件内私有实现）。 */
function formatTokens(n: number): string {
  if (n < 1000) return String(n)
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

/**
 * 从同一条消息里捞出某次调用的返回块。
 *
 * tool_result 按 API 约束跟在 user turn 里，但 `messageShape` 早就把它并回属主
 * assistant 气泡（见该文件注释），所以这里往 `msg.content` 里找就够了。
 */
function resultOf(toolUseId: string): Extract<ContentBlock, { type: 'tool_result' }> | null {
  const block = props.msg.content.find(
    b => b.type === 'tool_result' && b.tool_use_id === toolUseId,
  )
  return block && block.type === 'tool_result' ? block : null
}

/**
 * 卡片标题上显示的**工具名**。
 *
 * 元工具（`tool.invoke`）的卡片名字永远是自己，真正干活的是内层工具 ——
 * 后端把内层名字放在结果的 `display_name` 里，并加了 `↳ ` 前缀标记「间接
 * 调用」，否则它和内层工具直接调用长得一模一样，排查时分不清走了哪条路。
 *
 * 没有 `display_name`（普通工具 / 老数据 / 审批还没出结果）就用 `block.name`。
 */
function displayNameOf(block: ToolUseBlock): string {
  return resultOf(block.id)?.display_name ?? block.name
}

/**
 * 查模板 / 插件视图时该用哪个工具名。
 *
 * 和 [`displayNameOf`] 的唯一差别是**剥掉 `↳ ` 前缀**：查表是按工具名精确
 * 匹配的，带着装饰前缀必然查不到。只剥开头，工具名本身允许出现别的符号。
 */
function renderNameOf(block: ToolUseBlock): string {
  return displayNameOf(block).replace(/^↳\s*/, '')
}

/**
 * 参数面板 / 插件视图该拿到的**真正参数**。
 *
 * 后端已在入口把 `tool.invoke` 展开成内层工具的普通调用，落库的 `input` 就是
 * 内层参数，不需要再解包。这里保留一个直接返回，是为了让调用点稳定 ——
 * 老数据里可能还躺着 `{ name, params }` 整包（展开逻辑上线前落的库），
 * 那种仍然按 `params` 解出来。
 *
 * 判定用 `block.name === 'tool.invoke'` 而非看 `display_name`：审批还没出结果时
 * 没有 `display_name`，但参数面板照样得按内层工具显示。
 */
function inputOf(block: ToolUseBlock): Record<string, unknown> {
  const raw = block.input
  if (block.name === 'tool.invoke' && raw && typeof raw === 'object') {
    const params = (raw as Record<string, unknown>).params
    return params && typeof params === 'object' ? (params as Record<string, unknown>) : {}
  }
  return (raw ?? {}) as Record<string, unknown>
}

/**
 * 工具卡**收起**时那一行短描述。
 *
 * 模板为空、或者模板渲染出来是空串 → 返回空串，界面不显示这一行 ——
 * 没写 `tpl.args_label` 的工具，样子和以前一模一样。
 */
function collapseTextOf(block: ToolUseBlock): string {
  const tpl = getToolArgsLabel(session.allTools, renderNameOf(block))
  if (!tpl) return ''
  return renderToolText(tpl, inputOf(block)).trim()
}

/**
 * 这次调用的返回是否已经并进了「已审核」工具卡的 tab 里。
 *
 * 并进去了就不要再单独出一张结果卡 —— 同一份内容出现两次，
 * 而且一次在卡里一次在卡外，读起来像两次不同的调用。
 */
function resultShownInTab(toolUseId: string): boolean {
  const use = props.msg.content.find(b => b.type === 'tool_use' && b.id === toolUseId)
  return !!use && use.type === 'tool_use' && isSettled(use)
}

// ── 消息标记 ────────────────────────────────────────────────────────────────
// 只有 user / assistant 能标记。tool_result 是合成行，不参与。

/**
 * 已处理工具卡里当前展开的 tab，键是 tool_use 的 id。
 *
 * 只对已处理（批准 / 拒绝）的卡生效：待审批时预览必须摊开给人看（那就是审批依据），
 * 藏进 tab 等于让人闭眼点「确认」。
 */
const openTab = ref<Record<string, 'preview' | 'result'>>({})

function tabOf(id: string): 'preview' | 'result' {
  return openTab.value[id] ?? 'preview'
}

function switchTab(id: string, tab: 'preview' | 'result'): void {
  openTab.value = { ...openTab.value, [id]: tab }
}

/**
 * 已审核工具卡的展开/收起。收起时**整张卡**都是点击目标（不必对那么准），
 * 展开后只有状态行能收起 —— 避免点 tab / iframe 时误关。
 */
const expandedTools = ref<Record<string, boolean>>({})

function isToolExpanded(id: string): boolean {
  return expandedTools.value[id] === true
}

function expandTool(id: string): void {
  if (!expandedTools.value[id]) {
    expandedTools.value = { ...expandedTools.value, [id]: true }
  }
}

function toggleTool(id: string): void {
  expandedTools.value = { ...expandedTools.value, [id]: !expandedTools.value[id] }
}

/**
 * 已处理的工具卡（批准 / 拒绝）—— 都折叠。
 * 待审批的不能折叠：预览就是审批依据，得摊开。
 */
function isSettled(block: ToolUseBlock): boolean {
  return block.approvalStatus === 'approved' || block.approvalStatus === 'denied'
}

/** 当前标记（null = 没标记）。 */
const currentAction = computed<MessageAction | null>(
  () => (props.msg.action as MessageAction | null) ?? null,
)

/** 可用动作：已标记的项再点一次 = 清除。`chip` 是激活时的配色类。 */
const actionOptions: { key: MessageAction; label: string; chip: string }[] = [
  { key: 'keep', label: '保留', chip: 'chip-keep' },
  { key: 'exclude', label: '过滤', chip: 'chip-danger' },
  { key: 'summarize', label: '简写', chip: 'chip-warn' },
]

/** 场景消息多一个「裁剪」：只保留 keep/summarize 的轮，其余丢。 */
const sceneActionOptions: { key: MessageAction; label: string; chip: string }[] = [
  ...actionOptions,
  { key: 'prune', label: '清理', chip: 'chip-muted' },
]

/**
 * 这条消息所属的流程节点名。
 *
 * `scene` / `mode` 记录自己就带着 `step_name`；其余消息按 `step_id` 去
 * 当前 SOP 的节点表里查。查不到（节点被删、或消息本来就不来自流程）就不显示。
 */
const stepName = computed(() => {
  // content 是自由 JSON，展示型块不在 `ContentBlock` 的窄化联合里，读出来是宽类型。
  // 显式收窄，而不是指望 TS 放行。
  const marker = props.msg.content.find(
    b => b.type === 'scene' || b.type === 'mode',
  ) as { step_name?: string } | undefined
  return marker?.step_name ?? ''
})

/**
 * 模式切换记录上显示的模式名。
 *
 * 后端**只存 `mode_id`、不存名字** —— 模式可以被事后改名，存下来的名字会过期。
 * 所以这里按 id 去当前 SOP 的 `modes` 里现查；查不到（SOP 被删 / 模式被删）
 * 就退回 id 前 8 位，至少还能对回 `sop.yaml`。
 */
const modeLabel = computed(() => {
  const block = props.msg.content.find(b => b.type === 'mode') as
    | { mode_id?: string }
    | undefined
  const id = block?.mode_id
  if (!id) return ''
  const name = props.sopModes?.[id]?.name?.trim()
  return name || id.slice(0, 8)
})

function toggleAction(key: MessageAction): void {
  void session.setAction(props.msg.id, currentAction.value === key ? null : key)
}
</script>

<template>
  <!-- 场景记录：流程走到 scene 节点时插的一条分隔线。只做展示，不进 LLM 对话。
       它同时是 prune 的分段边界 —— 一段 = 最后一条 scene 之后的全部消息。 -->
  <div
    v-if="msg.role === 'scene'"
    class="scene-divider"
    :data-message-id="msg.id"
  >
    <span class="scene-line"></span>
    <span class="scene-label">场景 · {{ stepName || '未知节点' }}</span>
    <span class="scene-time">{{ formatTime() }}</span>
    <span class="scene-line"></span>
    <span class="action-bar">
      <button
        v-for="opt in sceneActionOptions"
        :key="opt.key"
        :class="['action-chip', opt.chip, { active: currentAction === opt.key }]"
        :title="currentAction === opt.key ? '再点一次清除' : `标记为「${opt.label}」`"
        :disabled="session.isStreaming"
        @click="toggleAction(opt.key)"
      >{{ opt.label }}</button>
    </span>
  </div>

  <!-- 模式切换记录：**不是**分隔线 —— 换权限不该改变 prune 的分段范围。
       样式上刻意做得比 scene 轻，视觉上不切断对话。 -->
  <div
    v-else-if="msg.role === 'mode'"
    class="mode-switch-divider"
    :data-message-id="msg.id"
  >
    <span class="mode-switch-label">
      <Icon name="mode" :size="13" /> 工作模式 → {{ modeLabel || '未知模式' }}
      <span class="mode-switch-step">{{ stepName }}</span>
    </span>
    <span class="scene-time">{{ formatTime() }}</span>
  </div>

  <div
    v-else
    ref="rootEl"
    :class="['message', msg.role, { wide: hasTool }]"
    :data-message-id="msg.id"
  >
    <div class="role-label">
      <template v-if="msg.role === 'user'"><Icon name="user" :size="13" /> 你</template>
      <template v-else><Icon name="agent" :size="13" /> {{ stepName || 'Agent' }}</template>
      <span class="time">{{ formatTime() }}</span>

      <!-- 本条 assistant 消息这一次调用的上下文：总量 + 缓存命中率。
           一条 assistant 消息就是一次 LLM 调用，所以这个数逐条递增 —— 它画的
           正是「上下文随轮次涨到哪」这条曲线。0 = provider 没报 usage，不显示。 -->
      <span
        v-if="contextTokens > 0"
        class="context-chip"
        :title="contextTitle"
      >{{ formatTokens(contextTokens) }} · {{ hitRate ?? '—' }}</span>

      <!-- 消息标记：决定这条消息怎么进上下文（见 plan/多视图融合进消息轮.md）。
           tool_result 行不标；已标记的项再点一次 = 清除。 -->
      <span
        v-if="msg.role === 'user' || msg.role === 'assistant'"
        class="action-bar"
      >
        <button
          v-for="opt in actionOptions"
          :key="opt.key"
          :class="['action-chip', opt.chip, { active: currentAction === opt.key }]"
          :title="currentAction === opt.key ? '再点一次清除' : `标记为「${opt.label}」`"
          :disabled="session.isStreaming"
          @click="toggleAction(opt.key)"
        >{{ opt.label }}</button>
        <button
          v-if="msg.role === 'user'"
          class="action-chip fork-chip"
          title="从这条消息分叉出一条新对话线"
          :disabled="session.isStreaming"
          @click="void session.fork(msg.id)"
        >⤴ 分叉</button>
      </span>
    </div>
    <div class="message-body">
      <template v-for="(block, i) in msg.content" :key="i">
        <details
          v-if="block.type === 'thinking'"
          class="thinking-block"
          :open="session.isStreaming"
        >
          <summary>思考中...</summary>
          <div class="thinking-content">{{ block.thinking }}</div>
        </details>

        <div
          v-if="block.type === 'text'"
          :class="['text-block', msg.role === 'user' ? 'plain-text' : 'markdown-body']"
          v-html="block.html"
        ></div>
        <!--
          用户发来的图片。懒加载 + 固定尺寸上限 —— 图存在服务端文件里，
          点开才按原尺寸看（`/api/assets/:id` 返回原图）。
        -->
        <div v-else-if="block.type === 'image'" class="image-block">
          <img
            :src="assetUrl(block.asset_id)"
            :alt="'图片'"
            loading="lazy"
            @click="openImage(block.asset_id)"
          />
        </div>
        <span
          v-if="block.type === 'text' && msg.role === 'assistant' && session.isStreaming && i === msg.content.length - 1"
          class="cursor"
        >▊</span>

        <div
          v-else-if="block.type === 'tool_use'"
          :class="['tool-call-card', { 'approved-foldable': isSettled(block) && !isToolExpanded(block.id), 'approval-danger': block.danger && block.approvalStatus === 'pending' }]"
          @click="isSettled(block) && expandTool(block.id)"
        >
          <div
            class="tool-call-status"
            :class="{ clickable: isSettled(block) }"
            @click.stop="isSettled(block) && toggleTool(block.id)"
          >
            <span v-if="block.approvalStatus === 'pending'" class="status-badge pending">需要确认</span>
            <span v-else-if="block.approvalStatus === 'running'" class="status-badge executing">执行中…</span>
            <span v-else-if="block.approvalStatus === 'approved'" class="status-badge approved">已确认</span>
            <span v-else-if="block.approvalStatus === 'denied'" class="status-badge denied">已拒绝</span>
            <span v-else class="status-badge running">工具调用</span>
            <span v-if="block.danger && block.approvalStatus === 'pending'" class="danger-banner"><Icon name="warnFilled" :size="12" /> 危险操作</span>
            <code class="tool-name-inline">{{ displayNameOf(block) }}</code>
            <!-- 收起态的一句话摘要：与工具名同行，不展开也知道这次干了什么 -->
            <span
              v-if="isSettled(block) && !isToolExpanded(block.id) && collapseTextOf(block)"
              class="tool-collapse-text"
            >{{ collapseTextOf(block) }}</span>
          </div>
          <p v-if="block.policyNote && block.approvalStatus === 'pending'" class="policy-note">
            {{ block.policyNote }}
          </p>
          <template v-if="isSettled(block)">
            <template v-if="isToolExpanded(block.id)">
              <div class="tool-tabs">
                <button
                  :class="['tool-tab', { active: tabOf(block.id) === 'preview' }]"
                  @click="switchTab(block.id, 'preview')"
                >预览</button>
                <button
                  :class="['tool-tab', { active: tabOf(block.id) === 'result' }]"
                  @click="switchTab(block.id, 'result')"
                >结果</button>
              </div>
              <div v-if="tabOf(block.id) === 'preview'" class="tool-call-body">
                <PluginSandbox
                  v-if="block.previewData !== undefined && previewHtmlOf(block)"
                  :html="previewHtmlOf(block)"
                  :data="block.previewData"
                  @resize="onPreviewResize"
                />
                <pre v-else-if="block.previewData !== undefined">{{ JSON.stringify(block.previewData, null, 2) }}</pre>
                <pre v-else>{{ JSON.stringify(inputOf(block), null, 2) }}</pre>
              </div>
              <div v-else class="tool-call-body">
                <template v-if="resultOf(block.id)">
                  <PluginSandbox
                    v-if="resultHtmlOf(resultOf(block.id)!.render, resultOf(block.id)!.content)"
                    :html="resultHtmlOf(resultOf(block.id)!.render, resultOf(block.id)!.content)"
                    :data="resultOf(block.id)!.render?.data"
                    @resize="onPreviewResize"
                  />
                  <PluginSandbox
                    v-else-if="getToolTemplate(session.allTools, renderNameOf(block), 'result') && isSandboxedTool(session.allTools, renderNameOf(block))"
                    :html="renderToolTemplate(getToolTemplate(session.allTools, renderNameOf(block), 'result'), { result: resultOf(block.id)!.content })"
                    @resize="onPreviewResize"
                  />
                  <div
                    v-else-if="getToolTemplate(session.allTools, renderNameOf(block), 'result')"
                    v-html="renderToolTemplate(getToolTemplate(session.allTools, renderNameOf(block), 'result'), { result: resultOf(block.id)!.content })"
                  ></div>
                  <pre v-else>{{ resultOf(block.id)!.content }}</pre>
                </template>
                <div v-else class="tool-tab-empty">尚无返回</div>
              </div>
            </template>
          </template>

          <!-- 待审批等：预览摊开（审批依据），没有预览才回退参数视图/模板/JSON -->
          <template v-else>
            <template v-if="block.previewData !== undefined">
              <div class="tool-preview-head">
                <span v-if="previewSummaryOf(block)" class="tool-preview-summary">
                  {{ previewSummaryOf(block) }}
                </span>
                <button
                  class="btn-preview-fullscreen"
                  title="全屏查看预览"
                  @click="emit('preview', block)"
                >全屏</button>
              </div>
              <div class="tool-call-body">
                <PluginSandbox
                  v-if="previewHtmlOf(block)"
                  :html="previewHtmlOf(block)"
                  :data="block.previewData"
                  @resize="onPreviewResize"
                />
                <pre v-else>{{ JSON.stringify(block.previewData, null, 2) }}</pre>
              </div>
              <details class="tool-preview-params">
                <summary>原始参数</summary>
                <pre>{{ JSON.stringify(inputOf(block), null, 2) }}</pre>
              </details>
            </template>
            <div
              v-else-if="getToolTemplate(session.allTools, renderNameOf(block), 'params')"
              class="tool-call-body"
            >
              <PluginSandbox
                v-if="isSandboxedTool(session.allTools, renderNameOf(block))"
                :html="renderToolTemplate(getToolTemplate(session.allTools, renderNameOf(block), 'params'), inputOf(block))"
                :data="inputOf(block)"
                @resize="onPreviewResize"
              />
              <div
                v-else
                v-html="renderToolTemplate(getToolTemplate(session.allTools, renderNameOf(block), 'params'), inputOf(block))"
              ></div>
            </div>
            <div v-else class="tool-call-body tool-call-fallback">
              <code class="tool-name-label">{{ displayNameOf(block) }}</code>
              <pre>{{ JSON.stringify(inputOf(block), null, 2) }}</pre>
            </div>
          </template>
          <!-- 点按钮不该冒泡到卡的展开逻辑：否则「确认」一按就把卡设成展开了 -->
          <div v-if="block.approvalStatus === 'pending'" class="approval-actions" @click.stop>
            <button class="ds-btn ds-btn--success" @click="emit('approve', block.id)">确认执行</button>
            <template v-if="denyingToolId === block.id">
              <input
                v-model="denyReason"
                class="deny-reason-input"
                placeholder="拒绝理由（可选）..."
                @keydown.enter="confirmDeny"
                @keydown.escape="cancelDeny"
              />
              <button class="ds-btn ds-btn--danger" @click="confirmDeny">确认拒绝</button>
              <button class="ds-btn" @click="cancelDeny">取消</button>
            </template>
            <button v-else class="ds-btn ds-btn--warning" @click="startDeny(block.id)">拒绝</button>
          </div>
        </div>

        <div
          v-else-if="block.type === 'tool_result' && !resultShownInTab(block.tool_use_id)"
          class="tool-result-card"
        >
          <div class="tool-result-status">
            <span class="status-badge running">工具返回</span>
            <code class="tool-name-inline">{{ findToolName(msg, block.tool_use_id) ?? 'unknown' }}</code>
          </div>
          <div v-if="resultHtmlOf(block.render, block.content)" class="tool-result-body">
            <PluginSandbox
              :html="resultHtmlOf(block.render, block.content)"
              :data="block.render?.data"
              @resize="onPreviewResize"
            />
          </div>
          <!--
            工具返回的图片（`fs.read_image`）。**排在模板之前**：
            模板是给文本结果用的，带图时那串文字只是图的说明，
            图片才是模型看到的主要内容 —— 让人先看到图。
          -->
          <div v-else-if="block.images?.length" class="tool-result-body tool-result-images">
            <a
              v-for="(img, i) in block.images"
              :key="img.asset_id"
              :href="assetUrl(img.asset_id)"
              target="_blank"
              rel="noopener"
              class="tool-result-image-link"
            >
              <img :src="assetUrl(img.asset_id)" :alt="`工具返回的图片 ${i + 1}`" loading="lazy" />
            </a>
            <div v-if="block.content" class="tool-result-caption">{{ block.content }}</div>
          </div>
          <template
            v-else-if="getToolTemplate(session.allTools, findToolName(msg, block.tool_use_id) ?? '', 'result')"
          >
            <div class="tool-result-body">
              <PluginSandbox
                v-if="isSandboxedTool(session.allTools, findToolName(msg, block.tool_use_id) ?? '')"
                :html="renderToolTemplate(getToolTemplate(session.allTools, findToolName(msg, block.tool_use_id) ?? '', 'result'), { result: block.content })"
                @resize="onPreviewResize"
              />
              <div
                v-else
                v-html="renderToolTemplate(getToolTemplate(session.allTools, findToolName(msg, block.tool_use_id) ?? '', 'result'), { result: block.content })"
              ></div>
            </div>
          </template>
          <details v-else class="tool-result-fallback">
            <summary>工具返回</summary>
            <div class="tool-detail">
              <pre>{{ block.content }}</pre>
            </div>
          </details>
        </div>

        <!--
          被中断的标记。这是**唯一**能区分「模型说完了」和「模型被砍断了」的信号 ——
          没有它，两者在界面上长得一模一样。块由后端随消息落库，所以刷新后仍在。
        -->
        <div v-else-if="block.type === 'truncated'" class="truncated-card">
          <span class="truncated-badge">
            {{ block.reason === 'max_tokens' ? '已到信任度上限' : '回复意外中断' }}
          </span>
          <span class="truncated-text">
            {{
              block.reason === 'max_tokens'
                ? `本轮思考与回答已达「${trustLabel(block.level)}」上限（${block.maxTokens} tokens），已停下。`
                : '本轮回复在没有任何结束标记的情况下中断了，已停下。'
            }}
          </span>
          <button class="ds-btn ds-btn--accent" :disabled="session.isStreaming" @click="emit('continue')">
            继续
          </button>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
/* 这些样式原本在 ChatView 的 <style scoped> 里。scoped 不会作用到子组件内部
   DOM，所以随模板一起搬过来。`messages` 的 flex 布局仍由父组件的 `.messages`
   提供 —— 本组件根节点仍是它的直接 flex item，`align-self` 照常生效。 */
.message {
  display: flex;
  flex-direction: column;
  max-width: 85%;
}

.message.user {
  align-self: flex-end;
}

.message.assistant {
  align-self: flex-start;
}

/* 含工具卡的消息放宽到整行（见脚本里的 `hasTool`）。85% 的收缩宽留给纯文本气泡，
   那里收缩才好看；工具预览需要真正的横向空间。 */
.message.wide {
  max-width: 100%;
  width: 100%;
}

.role-label {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  margin-bottom: 4px;
  display: flex;
  align-items: center;
  gap: 8px;
}

.time {
  font-size: 0.7rem;
  color: var(--ds-text-dim);
}

/* 上下文：样式同 `.time` —— 一行普通文字，不做成 chip。 */
.context-chip {
  font-size: 0.7rem;
  color: var(--ds-text-dim);
  white-space: nowrap;
}

/* 场景记录：一条横贯整行的分隔线，标出「模式在这里换了」。
   它不是气泡 —— 没有头像、没有内容、不可交互，只在视觉上切开前后两段。 */
.scene-divider {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  align-self: stretch;
  margin: 12px 0;
}

/* 两侧的细线。用 flex:1 把中间的标签推到正中。 */
.scene-line {
  flex: 1;
  height: 1px;
  background: var(--ds-border, rgba(127, 127, 127, 0.25));
}

.scene-label {
  flex: none;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  white-space: nowrap;
  padding: 2px 10px;
  border: 1px solid var(--ds-border, rgba(127, 127, 127, 0.25));
  border-radius: 999px;
}

.scene-time {
  flex: none;
  font-size: 0.7rem;
  color: var(--ds-text-dim);
}

/* 场景行的标记按钮：常态半透明，hover / 激活才显形 —— 分隔线不该被按钮抢戏 */
.scene-divider .action-bar {
  opacity: 0.55;
  transition: opacity 0.12s;
}

.scene-divider:hover .action-bar {
  opacity: 1;
}

/* 模式切换记录：一行小字，不画分隔线。
   它不是分段边界（那是 scene 的事），视觉上就不该把对话切开 ——
   用一条淡淡的底把「这里换过权限」标出来即可。 */
.mode-switch-divider {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  width: 100%;
  align-self: stretch;
  margin: 6px 0;
  font-size: 0.72rem;
  color: var(--ds-text-dim);
}

.mode-switch-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--ds-overlay-soft);
  white-space: nowrap;
}

.mode-switch-step { opacity: 0.7; }

.message-body {
  padding: 10px 14px;
  border-radius: var(--ds-r-md);
  line-height: 1.6;
}

.message.user .message-body {
  background: var(--ds-primary);
  color: var(--ds-primary-ink);
}

.message.assistant .message-body {
  background: none;
  color: var(--ds-text);
}

.text-block {
  white-space: normal;
  word-break: break-word;
}

/* 用户消息原样显示：保留他敲的换行和空格，不做 markdown */
.plain-text {
  white-space: pre-wrap;
}

/* 消息里的图片。限高 + 自适应宽，避免一张超宽截图把气泡撑到整屏 */
.image-block {
  margin: 4px 0;
}

.image-block img {
  display: block;
  max-width: min(100%, 480px);
  max-height: 360px;
  width: auto;
  height: auto;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border);
  cursor: zoom-in;
  object-fit: contain;
}

.cursor {
  animation: blink 1s infinite;
  font-weight: bold;
}

@keyframes blink {
  0%, 50% { opacity: 1; }
  51%, 100% { opacity: 0; }
}

/* Markdown */
.markdown-body :deep(h1),
.markdown-body :deep(h2),
.markdown-body :deep(h3) {
  margin: 0.5em 0 0.3em;
  font-weight: 600;
}

.markdown-body :deep(h1) { font-size: 1.2em; }
.markdown-body :deep(h2) {
  font-size: 1.1em;
  border-bottom: 1px solid var(--ds-border);
  padding-bottom: 0.2em;
}
.markdown-body :deep(h3) { font-size: 1em; }
.markdown-body :deep(p) { margin: 0.3em 0; }
.markdown-body :deep(ul),
.markdown-body :deep(ol) {
  margin: 0.3em 0;
  padding-left: 1.5em;
}
.markdown-body :deep(a) { color: var(--ds-primary); }
.markdown-body :deep(code) {
  background: var(--ds-surface-2);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
  font-family: var(--ds-font-mono);
  font-size: 0.88em;
}
.markdown-body :deep(pre) {
  background: var(--ds-bg);
  color: var(--ds-text);
  padding: 10px 14px;
  border-radius: var(--ds-r-md);
  overflow-x: auto;
  margin: 0.5em 0;
}
.markdown-body :deep(pre code) {
  background: transparent;
  padding: 0;
  font-size: 0.82em;
  color: inherit;
}
.markdown-body :deep(blockquote) {
  margin: 0.5em 0;
  padding: 4px 12px;
  border-left: 3px solid var(--ds-border-strong);
  color: var(--ds-text-soft);
  background: var(--ds-surface-muted);
  border-radius: 0 var(--ds-r-sm) var(--ds-r-sm) 0;
}
.markdown-body :deep(table) {
  border-collapse: collapse;
  margin: 0.5em 0;
  width: 100%;
  font-size: 0.85em;
}
.markdown-body :deep(th),
.markdown-body :deep(td) {
  border: 1px solid var(--ds-border);
  padding: 6px 10px;
  text-align: left;
}
.markdown-body :deep(th) {
  background: var(--ds-surface-2);
  font-weight: 600;
}
.markdown-body :deep(hr) {
  border: none;
  border-top: 1px solid var(--ds-border);
  margin: 0.8em 0;
}
.markdown-body :deep(strong) {
  font-weight: 600;
}

/* Thinking —— 灰色系：思考是「过程」，不是结论，压低权重别抢正文的视觉焦点 */
.thinking-block {
  margin-top: 8px;
  border-radius: var(--ds-r-md);
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  overflow: hidden;
}

.thinking-block summary {
  padding: 6px 10px;
  cursor: pointer;
  font-size: 0.85rem;
  color: var(--ds-text-dim);
}

.thinking-content {
  padding: 8px 10px;
  font-size: 0.82rem;
  color: var(--ds-text-dim);
  white-space: pre-wrap;
  border-top: 1px solid var(--ds-border);
  max-height: 200px;
  overflow-y: auto;
  font-style: italic;
}

/* Tool call card —— 统一浅色、去边框。工具块只是容器，别用色相抢正文焦点；
   在 assistant 的浅灰气泡上给白底即可区分，不必再加框。 */
.tool-call-card {
  margin-top: 8px;
  border-radius: var(--ds-r-md);
  overflow: hidden;
  background: var(--ds-surface-2);
}

.tool-call-status {
  padding: 5px 10px;
  font-size: 0.78rem;
  /* 摘要要和工具名同一行：靠 flex 排，且允许摘要被压缩出省略号 */
  display: flex;
  align-items: baseline;
  gap: 0;
  min-width: 0;
  /* 三段的宽度分配在这里定死：徽章和工具名不缩（`flex-shrink: 0`），
     摘要吃剩余空间（`flex: 1 1 0`）。容器本身也要能缩，否则整卡会被
     长摘要撑宽、横向溢出。 */
  overflow: hidden;
}

.status-badge {
  display: inline-block;
  font-weight: 500;
  /* 状态词（已确认 / 已拒绝 / 需要确认）必须始终单行、完整可见。
     不写这条的话，后面那段长摘要会把它压成两行 —— flex 项默认
     `flex-shrink: 1`，空间不够就先缩小件。 */
  flex-shrink: 0;
  white-space: nowrap;
}

.status-badge.pending { color: var(--ds-warning); }
.status-badge.approved { color: var(--ds-success); }
.status-badge.denied { color: var(--ds-danger); }
.status-badge.running { color: var(--ds-warning); }
.status-badge.executing { color: var(--ds-accent); }

.tool-name-inline {
  /* 工具名不该被摘要挤到换行，但**可以**被截断（长工具名本身就该省略） */
  flex-shrink: 0;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 0.75rem;
  font-family: var(--ds-font-mono);
  color: var(--ds-text-soft);
  /* 淡标签底：`--ds-overlay-soft` 是弹窗遮罩色，用在这里会变成一块深灰 */
  background: var(--ds-surface-2);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  margin-left: 8px;
}

.tool-result-status {
  padding: 5px 10px;
  font-size: 0.78rem;
}

.tool-call-body {
  padding: 8px 10px;
  font-size: 0.85rem;
}

.tool-call-fallback pre {
  margin: 4px 0 0;
  white-space: pre-wrap;
  word-break: break-all;
  font-family: var(--ds-font-mono);
  font-size: 0.78rem;
  max-height: 150px;
  overflow-y: auto;
}

.tool-name-label {
  font-size: 0.82rem;
  font-weight: 600;
  color: var(--ds-text);
}

/* ── 预览（工具说「假如执行会怎样」）─────────────────────────── */

.tool-preview-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 6px 10px;
}

.tool-preview-summary {
  font-size: 0.8rem;
  color: var(--ds-text-soft);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.btn-preview-fullscreen {
  flex-shrink: 0;
  border: 1px solid var(--ds-border);
  background: var(--ds-surface);
  color: var(--ds-text);
  border-radius: var(--ds-r-sm);
  padding: 1px 8px;
  font-size: 0.75rem;
  cursor: pointer;
}
.btn-preview-fullscreen:hover { background: var(--ds-surface-3); }

/* 已审核工具卡：收起时整卡可点，hover 给提示 */
.tool-call-card.approved-foldable { cursor: pointer; }
.tool-call-card.approved-foldable:hover { background: var(--ds-surface-3); }
/* 收起态那一行短描述：和工具名同一行，太长就省略，不撑高卡片 */
.tool-collapse-text {
  flex: 1 1 0;
  min-width: 0;
  margin-left: 8px;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tool-call-card.approval-danger {
  border-color: var(--ds-danger);
  background: color-mix(in srgb, var(--ds-danger) 7%, transparent);
}
.danger-banner {
  color: var(--ds-danger);
  font-weight: 600;
  font-size: 0.78rem;
  margin-left: 8px;
}
.policy-note {
  margin: 0;
  padding: 4px 10px 0;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
  white-space: pre-wrap;
}
.tool-call-status.clickable { cursor: pointer; }

/* 已审核工具卡的 tab：预览 / 结果 二选一，一张卡只留一个 */
.tool-tabs {
  display: flex;
  gap: 4px;
  padding: 6px 10px 0;
  border-bottom: 1px solid var(--ds-border);
}
.tool-tab {
  padding: 4px 12px;
  border: none;
  border-bottom: 2px solid transparent;
  background: none;
  color: var(--ds-text-muted);
  font-size: 0.82rem;
  cursor: pointer;
}
.tool-tab.active {
  color: var(--ds-text);
  border-bottom-color: var(--ds-accent);
}
.tool-tab-empty {
  padding: 12px;
  color: var(--ds-text-muted);
  font-size: 0.82rem;
}

.tool-preview-params {
  padding: 4px 10px 8px;
}
.tool-preview-params summary {
  cursor: pointer;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}
.tool-preview-params pre {
  margin: 4px 0 0;
  white-space: pre-wrap;
  word-break: break-all;
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  max-height: 140px;
  overflow-y: auto;
  color: var(--ds-text-soft);
}

/* Tool params (from backend templates) */
:deep(.tool-params) {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

:deep(.tool-params .tool-icon) { font-size: 1rem; }

:deep(.tool-params code) {
  font-family: var(--ds-font-mono);
  font-size: 0.82rem;
  background: var(--ds-overlay-soft);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  color: var(--ds-warning);
  white-space: normal;
  word-break: break-all;
}

:deep(.tool-params .tool-cwd) {
  font-size: 0.75rem;
  color: var(--ds-text-soft);
}

:deep(.tool-params .tool-line-range) {
  font-size: 0.75rem;
  font-family: var(--ds-font-mono);
  background: var(--ds-primary-bg);
  color: var(--ds-primary);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
}

:deep(.tool-params .tool-new-content) {
  margin: 6px 0 0;
  padding: 6px 10px;
  background: var(--ds-surface);
  border-radius: var(--ds-r-md);
  border-left: 3px solid var(--ds-primary);
  max-height: 150px;
  overflow-y: auto;
}

:deep(.tool-params .tool-new-content code) {
  font-family: var(--ds-font-mono);
  font-size: 0.78rem;
  color: var(--ds-text);
  background: transparent;
  padding: 0;
  white-space: pre-wrap;
  word-break: break-all;
}

:deep(.tool-params .tool-flag) {
  font-size: 0.7rem;
  color: var(--ds-accent);
  background: var(--ds-accent-bg);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
}

:deep(.tool-result .tool-result-label) {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  margin-bottom: 4px;
  padding: 0 2px;
}

:deep(.tool-result code) {
  font-family: var(--ds-font-mono);
  font-size: 0.8rem;
  background: transparent;
  color: var(--ds-text);
  padding: 0;
}

:deep(.tool-create-file-result) {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 14px;
  background: var(--ds-bg);
  border-radius: var(--ds-r-md);
}

:deep(.tool-create-file-result .tool-icon) { font-size: 1rem; }

:deep(.tool-create-file-result code) {
  font-family: var(--ds-font-mono);
  font-size: 0.82rem;
  color: var(--ds-success);
}

:deep(.tool-write-file-result),
:deep(.tool-delete-file-result) {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 14px;
  background: var(--ds-bg);
  border-radius: var(--ds-r-md);
}

:deep(.tool-write-file-result code),
:deep(.tool-delete-file-result code) {
  font-family: var(--ds-font-mono);
  font-size: 0.82rem;
  color: var(--ds-success);
  background: transparent;
  padding: 0;
}

:deep(.tool-read-many .tool-path-list) {
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  margin-top: 4px;
}

:deep(.tool-grep .tool-flag) {
  font-size: 0.7rem;
  color: var(--ds-accent);
  background: var(--ds-accent-bg);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
}

/* Tool result card */
.tool-result-card {
  margin-top: 8px;
  border-radius: var(--ds-r-md);
  overflow: hidden;
  background: var(--ds-surface);
}

.tool-result-body {
  padding: 0;
  font-size: 0.82rem;
}

/* 工具返回的图片。限高是为了让一张 1568px 的图不至于把整个会话挤出屏幕 ——
   想看全图点开（`<a>` 指向 `/api/assets/:id`，与用户发的图同一条路）。 */
.tool-result-images {
  padding: 10px 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.tool-result-image-link {
  display: block;
  line-height: 0;
}

.tool-result-images img {
  max-width: 100%;
  max-height: 360px;
  width: auto;
  height: auto;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border);
  object-fit: contain;
  background: var(--ds-bg);
}

.tool-result-caption {
  font-size: 0.78rem;
  color: var(--ds-text-dim);
  line-height: 1.5;
  white-space: pre-wrap;
  word-break: break-word;
}

:deep(.tool-result-body pre) {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-all;
  font-family: var(--ds-font-mono);
  font-size: 0.8rem;
  max-height: 300px;
  overflow-y: auto;
  background: var(--ds-bg);
  color: var(--ds-text);
  padding: 10px 14px;
  border-radius: 0;
}

:deep(.tool-result-body code) {
  font-family: var(--ds-font-mono);
  font-size: 0.8rem;
  background: transparent;
  color: var(--ds-text);
  padding: 0;
}

/* Tool result fallback */
.tool-result-fallback summary {
  padding: 6px 10px;
  cursor: pointer;
  font-size: 0.85rem;
}

.tool-result-fallback .tool-detail {
  padding: 8px 10px;
  font-size: 0.8rem;
  border-top: 1px solid var(--ds-border);
}

.tool-result-fallback .tool-detail pre {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-all;
  font-family: var(--ds-font-mono);
  font-size: 0.78rem;
  max-height: 200px;
  overflow-y: auto;
}

/* Approval actions */
.approval-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  flex-wrap: wrap;
}









.deny-reason-input {
  padding: 4px 8px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  font-size: 0.82rem;
  font-family: inherit;
  outline: none;
  min-width: 180px;
  background: var(--ds-surface);
  color: var(--ds-text-strong);
}

.deny-reason-input:focus { border-color: var(--ds-danger); }

/* ── 截断标记 ───────────────────────────────────────────────────────────── */

.truncated-card {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 8px;
  padding: 8px 12px;
  background: var(--ds-warning-bg);
  border: 1px solid var(--ds-warning-border);
  border-radius: var(--ds-r-md);
  font-size: 0.85rem;
  color: var(--ds-warning);
}

.truncated-badge { font-weight: 600; white-space: nowrap; }

.truncated-text { flex: 1; min-width: 12em; }

/* ── 消息标记条（跟在 role-label 的时间后面）───────────────────────── */

.action-bar {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
  opacity: 0;
  transition: opacity 0.15s;
}

/* 悬停显示；有标记时常显 —— 否则鼠标一移开就看不出这条被标过，容易忘。 */
.message:hover .action-bar,
.action-bar:has(.action-chip.active) {
  opacity: 1;
}

.action-chip {
  border: 1px solid var(--ds-border);
  background: var(--ds-surface-2);
  color: var(--ds-text-soft);
  border-radius: var(--ds-r-sm);
  padding: 1px 8px;
  font-size: 0.7rem;
  cursor: pointer;
  transition: background 0.15s, border-color 0.15s;
}
.action-chip:disabled { opacity: 0.45; cursor: not-allowed; }
.action-chip:hover:not(:disabled) { background: var(--ds-surface-3); border-color: var(--ds-border-strong); color: var(--ds-text); }
.action-chip.active {
  background: var(--ds-primary);
  border-color: var(--ds-primary);
  color: var(--ds-primary-ink);
}

/* 各标记激活态配色：保留绿 / 简写黄 / 排除红 */
.action-chip.chip-keep.active {
  background: var(--ds-success-bg);
  border-color: var(--ds-success);
  color: var(--ds-success);
}
.action-chip.chip-warn.active {
  background: var(--ds-warning-bg);
  border-color: var(--ds-warning);
  color: var(--ds-warning);
}
.action-chip.chip-accent.active {
  background: var(--ds-primary-bg);
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}
.action-chip.chip-danger.active {
  background: var(--ds-danger-bg);
  border-color: var(--ds-danger);
  color: var(--ds-danger);
}
.action-chip.chip-muted.active {
  background: rgba(139, 92, 246, 0.14);
  border-color: rgb(139, 92, 246);
  color: rgb(139, 92, 246);
}

.action-pending { font-size: 0.7rem; color: var(--ds-warning); }
</style>
