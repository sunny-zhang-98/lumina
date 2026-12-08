<script setup lang="ts">
import type { ContextEntry } from '@/api/chat'

/**
 * 上下文里的一条**合成**消息（简写 / 压缩）。只读、不可交互。
 *
 * 「只看未排除」模式下用它替代整轮原消息 —— 显示的即实际喂给模型的那一行，
 * 所以不会有「用户消息留着、助手消息不见了」的错觉。样式刻意与普通气泡不同
 * （虚线框、灰调），一眼能看出这不是用户或模型真正说过的话。
 */
defineProps<{ entry: ContextEntry }>()
</script>

<template>
  <div class="digest-message" :data-message-id="entry.id">
    <div class="digest-card">
      <span class="digest-badge">
        <template v-if="entry.kind === 'compress'"><Icon name="compress" :size="12" /> 已压缩</template>
        <template v-else><Icon name="shorten" :size="12" /> 已简写</template>
      </span>
      <div class="digest-text">{{ entry.text }}</div>
    </div>
  </div>
</template>

<style scoped>
.digest-message {
  display: flex;
  flex-direction: column;
  max-width: 100%;
  width: 100%;
  align-self: flex-start;
}

.digest-card {
  border: 1px dashed var(--ds-border-strong);
  background: var(--ds-surface);
  border-radius: var(--ds-r-md);
  padding: 8px 12px;
  display: flex;
  gap: 10px;
  align-items: flex-start;
}

.digest-badge {
  flex-shrink: 0;
  font-size: 0.72rem;
  color: var(--ds-text-soft);
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-sm);
  padding: 1px 7px;
  white-space: nowrap;
}

.digest-text {
  font-size: 0.82rem;
  color: var(--ds-text-soft);
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
