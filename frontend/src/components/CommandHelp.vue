<script setup lang="ts">
/**
 * 键位速查表。
 *
 * 内容直接吃 `useCommands` 的 `available` —— 和 `dispatch` 是同一份判定，
 * 所以不可能出现「表上写着能按、按了没反应」。这也是它唯一的用处：裸字母
 * 快捷键的代价就是**看不见**，不给一张表，用户永远不知道 `y` 存在。
 */
import type { Command } from '@/composables/useCommands'

defineProps<{
  visible: boolean
  commands: Command[]
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
}>()

// Esc / 作用域 / 注销由 App.vue 的 useModal(showHelp) 统一处理，这里只管展示
</script>

<template>
  <Teleport to="body">
    <div v-if="visible" class="help-overlay" @click.self="emit('update:visible', false)">
      <div class="help-card">
        <div class="help-header">
          <h2>快捷键</h2>
          <button class="btn-close" @click="emit('update:visible', false)"><Icon name="close" :size="14" /></button>
        </div>
        <div v-if="commands.length === 0" class="help-empty">此刻没有可用的快捷键</div>
        <div v-else class="help-body">
          <div v-for="cmd in commands" :key="cmd.id" class="help-row">
            <kbd>{{ cmd.keys[0] }}</kbd>
            <span class="help-desc">{{ cmd.desc }}</span>
          </div>
        </div>
        <div class="help-hint">按 <kbd>Esc</kbd> 关闭</div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.help-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1100;
}

.help-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 380px;
  max-width: 90vw;
  max-height: 70vh;
  display: flex;
  flex-direction: column;
  box-shadow: var(--ds-shadow-modal);
}

.help-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 14px 18px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.help-header h2 {
  font-size: 1rem;
  margin: 0;
}

.btn-close {
  background: none;
  border: none;
  font-size: 1rem;
  cursor: pointer;
  color: var(--ds-text-soft);
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
}

.btn-close:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}

.help-body {
  padding: 8px 18px;
  overflow-y: auto;
}

.help-row {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 0;
  border-bottom: 1px solid var(--ds-border);
}

.help-row:last-child {
  border-bottom: none;
}

.help-row kbd,
.help-hint kbd {
  font-family: var(--ds-font-mono);
  font-size: 0.75rem;
  line-height: 1;
  padding: 3px 7px;
  border: 1px solid var(--ds-border-strong);
  border-bottom-width: 2px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
  flex-shrink: 0;
}

.help-desc {
  font-size: 0.85rem;
  color: var(--ds-text);
}

.help-empty {
  padding: 24px 0;
  text-align: center;
  color: var(--ds-text-dim);
  font-size: 0.85rem;
}

.help-hint {
  padding: 10px 18px;
  border-top: 1px solid var(--ds-border);
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  flex-shrink: 0;
}
</style>
