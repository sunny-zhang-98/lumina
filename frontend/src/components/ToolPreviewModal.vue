<script setup lang="ts">
/**
 * 工具预览的全屏视图。
 *
 * 存在的理由：内联卡片那块地方太窄，而预览最典型的用法是看 diff —— 一个被
 * 挤成两列的 diff 等于没看。所以卡片上给一个入口，真正的阅读在这里。
 *
 * 审批按钮**也放在这儿**，不是故意的重复：用户看完 diff 正要下判断的那一刻，
 * 让他先关掉弹窗再去找卡片上的按钮，是白跑一趟。
 *
 * 安全边界与内联卡片**完全一致** —— 同一个 `PluginSandbox`，同一套 CSP 与
 * `sandbox` 属性。放大不改变它的可信级别。
 */
import { computed, ref } from 'vue'
import PluginSandbox from '@/components/PluginSandbox.vue'
import type { ToolUseBlock } from '@/api/chat'
import { useChatSession } from '@/stores/session'
import { getToolPreviewTpl, renderToolTemplate } from '@/utils/toolTemplate'

const props = defineProps<{
  block: ToolUseBlock
}>()

/** 工具表（预览模板 `tpl.preview` 在它里面）—— 归 store。 */
const session = useChatSession()

const emit = defineEmits<{
  close: []
  approve: []
  deny: [reason: string | undefined]
}>()

const denying = ref(false)
const reason = ref('')

/** 预览 HTML：`tpl.preview` + 预览数据渲染出来；没有模板 / 没数据就是空串。 */
const html = computed(() => {
  const data = props.block.previewData
  if (data === undefined) return ''
  const tpl = getToolPreviewTpl(session.allTools, props.block.name)
  if (!tpl) return ''
  const ctx =
    data && typeof data === 'object' && !Array.isArray(data)
      ? (data as Record<string, unknown>)
      : {}
  return renderToolTemplate(tpl, ctx)
})

/** 预览数据里带的一行摘要（约定字段 `summary`）。 */
const summary = computed(() => {
  const d = props.block.previewData
  if (!d || typeof d !== 'object' || Array.isArray(d)) return ''
  const s = (d as Record<string, unknown>)['summary']
  return typeof s === 'string' ? s : ''
})
/** 只有还没下判断时才给按钮；点了之后就地变成状态徽章。 */
const pending = computed(() => props.block.approvalStatus === 'pending')

function submitDeny(): void {
  emit('deny', reason.value.trim() || undefined)
  denying.value = false
  reason.value = ''
}

function onKeydown(e: KeyboardEvent): void {
  // Esc 先退掉理由输入，再退弹窗 —— 一步一层，不要一次关到底
  if (e.key !== 'Escape') return
  if (denying.value) {
    denying.value = false
    reason.value = ''
  } else {
    emit('close')
  }
}

/*
 * `onKeydown` 不在这里自己挂监听：它是 `modal` 作用域的 `Escape` 命令，
 * 由 `ChatView` 注册进 `useCommands`。自己再挂一个 window 监听会和注册表
 * 各算各的 —— 两套规则各自决定「这一下归谁」，早晚对不上。
 */
defineExpose({ onKeydown })
</script>

<template>
  <Teleport to="body">
    <div class="preview-overlay" @click.self="emit('close')">
      <div class="preview-card">
        <div class="preview-header">
          <div class="preview-title">
            <span v-if="pending" class="status-badge pending"><Icon name="lock" :size="12" /> 需要确认</span>
            <span v-else-if="block.approvalStatus === 'approved'" class="status-badge approved"><Icon name="checkCircle" :size="12" /> 已确认</span>
            <span v-else-if="block.approvalStatus === 'denied'" class="status-badge denied"><Icon name="closeCircle" :size="12" /> 已拒绝</span>
            <code class="preview-tool-name">{{ block.name }}</code>
            <span v-if="summary" class="preview-summary">
              {{ summary }}
            </span>
          </div>
          <button class="btn-close" title="关闭（Esc）" @click="emit('close')"><Icon name="close" :size="14" /></button>
        </div>

        <div class="preview-body">
          <!--
            高度**不**沿用 `render.height`：那是给内联卡片算的高度，在这个整屏
            容器里只会留下一大片空白。这里给一个填满的视口，让 iframe 自己滚。
          -->
          <PluginSandbox
            v-if="html"
            :html="html"
            :data="block.previewData"
            :height="300"
          />
          <div v-else class="preview-empty">
            预览不可用 —— 工具没提供预览，或插件此刻不在线。审批不受影响。
          </div>
        </div>

        <div class="preview-footer">
          <details class="preview-params">
            <summary>原始参数</summary>
            <pre>{{ JSON.stringify(block.input, null, 2) }}</pre>
          </details>

          <div v-if="pending" class="preview-actions">
            <template v-if="denying">
              <input
                v-model="reason"
                class="deny-reason-input"
                placeholder="拒绝理由（可选）..."
                @keydown.enter="submitDeny"
              />
              <button class="ds-btn ds-btn--danger" @click="submitDeny">确认拒绝</button>
              <button class="ds-btn" @click="denying = false; reason = ''">取消</button>
            </template>
            <template v-else>
              <button class="ds-btn ds-btn--success" @click="emit('approve')"><Icon name="checkCircle" :size="13" /> 确认执行</button>
              <button class="ds-btn ds-btn--warning" @click="denying = true"><Icon name="closeCircle" :size="13" /> 拒绝</button>
            </template>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.preview-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
  padding: 2rem;
}

.preview-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 100%;
  max-width: 1200px;
  /* 用视口高度而不是内容高度：预览是个 iframe，撑不高也不该撑 */
  height: 90vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: var(--ds-shadow-modal);
}

.preview-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  padding: 0.75rem 1rem;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.preview-title {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
}

.preview-tool-name {
  font-size: 0.8rem;
  color: var(--ds-text-soft);
  background: var(--ds-surface-2);
  padding: 0.15rem 0.4rem;
  border-radius: var(--ds-r-sm);
}

.preview-summary {
  color: var(--ds-text-soft);
  font-size: 0.85rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.preview-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 0.75rem 1rem;
}

.preview-empty {
  color: var(--ds-text-dim);
  font-size: 0.9rem;
  padding: 2rem 0;
  text-align: center;
}

.preview-footer {
  border-top: 1px solid var(--ds-border);
  padding: 0.6rem 1rem;
  flex-shrink: 0;
  max-height: 30vh;
  overflow: auto;
}

.preview-params summary {
  cursor: pointer;
  color: var(--ds-text-soft);
  font-size: 0.85rem;
}

.preview-params pre {
  margin: 0.5rem 0 0;
  padding: 0.6rem;
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-sm);
  font-size: 0.78rem;
  overflow: auto;
  max-height: 20vh;
}

.preview-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-top: 0.6rem;
}

.status-badge {
  font-size: 0.78rem;
}
.status-badge.pending { color: var(--ds-warning); }
.status-badge.approved { color: var(--ds-success); }
.status-badge.denied { color: var(--ds-danger); }

.btn-close {
  border: none;
  background: transparent;
  font-size: 1.1rem;
  cursor: pointer;
  color: var(--ds-text-soft);
  padding: 0.2rem 0.5rem;
}
.btn-close:hover { color: var(--ds-text-strong); }

.btn-approve,
.btn-deny,
.btn-deny-confirm,

.deny-reason-input {
  flex: 1;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  padding: 0.35rem 0.6rem;
  font-size: 0.85rem;
}
</style>
