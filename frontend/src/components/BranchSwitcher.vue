<script setup lang="ts">
import { ref } from 'vue'
import type { Branch } from '@/api/chat'

/**
 * 分支切换器：列出会话的分支（根 + 各子分支），点击切换。
 * 分叉动作在消息上发起（见 `MessageItem` 的「⤴ 分叉」），这里只管切换。
 */
const props = defineProps<{
  /** 当前分支 id；null = 根分支。 */
  activeBranchId: string | null
  /** 该会话全部分支（根分支不在其中）。 */
  branches: Branch[]
  /** 每条分支的简短标签：branch_id → 分叉点预览文字。 */
  branchLabels: Record<string, string>
}>()

const emit = defineEmits<{
  /** 切换分支；null = 回到根分支。 */
  switch: [branchId: string | null]
}>()

const open = ref(false)

function pick(id: string | null): void {
  emit('switch', id)
  open.value = false
}
</script>

<template>
  <div class="branch-switcher">
    <button
      class="branch-chip"
      :class="{ active: open }"
      title="切换对话分支"
      @click="open = !open"
    >
      ⑂ {{ activeBranchId ? (branchLabels[activeBranchId] ?? '分支') : '主分支' }}
      <span v-if="branches.length" class="branch-count">{{ branches.length + 1 }}</span>
    </button>

    <div v-if="open" class="branch-panel">
      <button
        class="branch-item"
        :class="{ active: activeBranchId === null }"
        @click="pick(null)"
      >主分支</button>
      <button
        v-for="b in branches"
        :key="b.id"
        class="branch-item"
        :class="{ active: activeBranchId === b.id }"
        @click="pick(b.id)"
      >{{ branchLabels[b.id] ?? b.id.slice(0, 8) }}</button>
      <div v-if="branches.length === 0" class="branch-empty">
        还没有分叉。在任意消息上点「⤴ 分叉」开一条新线。
      </div>
    </div>
  </div>
</template>

<style scoped>
.branch-switcher { position: relative; }

.branch-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  background: var(--ds-surface-2);
  border: 1px solid var(--ds-border);
  color: var(--ds-text);
  padding: 4px 11px;
  border-radius: var(--ds-r-sm);
  font-size: 0.8rem;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.15s, border-color 0.15s;
}
.branch-chip:hover, .branch-chip.active {
  background: var(--ds-surface-3);
  border-color: var(--ds-border-strong);
}

.branch-count {
  font-size: 0.68rem;
  background: var(--ds-primary);
  color: var(--ds-primary-ink);
  border-radius: 999px;
  padding: 0 5px;
}

.branch-panel {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  z-index: 50;
  min-width: 200px;
  max-width: 320px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-dropdown);
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.branch-item {
  text-align: left;
  background: transparent;
  border: none;
  color: var(--ds-text);
  border-radius: var(--ds-r-sm);
  padding: 6px 10px;
  font-size: 0.8rem;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.branch-item:hover { background: var(--ds-surface-3); }
.branch-item.active { background: var(--ds-primary); color: var(--ds-primary-ink); }

.branch-empty {
  padding: 8px 10px;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  line-height: 1.5;
}
</style>
