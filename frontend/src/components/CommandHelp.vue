<script setup lang="ts">
/**
 * 键位速查表。
 *
 * 内容直接吃 `useCommands` 的 `available` —— 和 `dispatch` 是同一份判定，
 * 所以不可能出现「表上写着能按、按了没反应」。这也是它唯一的用处：裸字母
 * 快捷键的代价就是**看不见**，不给一张表，用户永远不知道 `y` 存在。
 */
import { computed } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import type { Command } from '@/composables/useCommands'

const props = defineProps<{
  visible: boolean
  commands: Command[]
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
}>()

/** ElDialog 的双向绑定，桥接到 `visible` prop / `update:visible` 事件。 */
const dialogVisible = computed({
  get: () => props.visible,
  set: v => emit('update:visible', v),
})

// 作用域 / 注销由 App.vue 的 useModal(showHelp) 统一处理；
// Esc 与点遮罩交给 ElDialog，最终都收敛到同一个 `update:visible`。
</script>

<template>
  <ElDialog
    v-model="dialogVisible"
    title="快捷键"
    width="380px"
    align-center
    append-to-body
    destroy-on-close
    class="command-help-dialog"
  >
    <div v-if="commands.length === 0" class="help-empty">此刻没有可用的快捷键</div>
    <div v-else class="help-body">
      <div v-for="cmd in commands" :key="cmd.id" class="help-row">
        <kbd>{{ cmd.keys[0] }}</kbd>
        <span class="help-desc">{{ cmd.desc }}</span>
      </div>
    </div>
    <template #footer>
      <div class="help-hint">按 <kbd>Esc</kbd> 关闭</div>
    </template>
  </ElDialog>
</template>

<style scoped>
.help-body {
  max-height: 52vh;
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
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  text-align: left;
}
</style>
