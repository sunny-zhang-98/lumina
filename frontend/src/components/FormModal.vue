<script setup lang="ts">
/**
 * 通用表单弹窗外壳 —— 遮罩 + 卡片 + 标题栏 + 内容 slot + 底部按钮。
 *
 * 只管「长什么样」，不含任何业务字段/API；各实体弹窗把表单塞进默认 slot，
 * 通过 footer slot 或默认按钮触发保存。
 */
defineProps<{
  visible: boolean
  title: string
  error?: string
  saving?: boolean
  /** 宽度档位，默认 md。 */
  size?: 'md' | 'lg'
}>()

const emit = defineEmits<{
  close: []
  submit: []
}>()

function onOverlayClick(): void {
  emit('close')
}
</script>

<template>
  <div v-if="visible" class="modal-overlay" @click.self="onOverlayClick">
    <div class="modal-card" :class="`size-${size ?? 'md'}`">
      <div class="modal-header">
        <h2>{{ title }}</h2>
        <button class="btn-close" @click="emit('close')"><Icon name="close" :size="14" /></button>
      </div>

      <div class="modal-body">
        <div v-if="error" class="alert alert-error">{{ error }}</div>
        <slot />
      </div>

      <div class="modal-footer">
        <slot name="footer-left" />
        <button type="button" class="btn btn-ghost" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="saving" @click="emit('submit')">
          {{ saving ? '保存中…' : '保存' }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  backdrop-filter: blur(3px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 560px;
  max-width: 94vw;
  max-height: 88vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: var(--ds-shadow-modal);
}

.modal-card.size-lg {
  width: 920px;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 18px 24px 14px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.modal-header h2 {
  font-size: 1.15rem;
  margin: 0;
  color: var(--ds-text-strong);
}

.btn-close {
  background: none;
  border: none;
  font-size: 1rem;
  cursor: pointer;
  color: var(--ds-text-dim);
}
.btn-close:hover {
  color: var(--ds-text-strong);
}

.modal-body {
  padding: 18px 24px;
  overflow-y: auto;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 14px 24px;
  border-top: 1px solid var(--ds-border);
  flex-shrink: 0;
}
</style>
