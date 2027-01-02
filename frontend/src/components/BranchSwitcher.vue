<script setup lang="ts">
import type { Branch } from '@/api/chat'

/**
 * 分支切换器：列出会话的分支（根 + 各子分支），点击切换。
 * 分叉动作在消息上发起（见 `MessageItem` 的「⤴ 分叉」），这里只管切换。
 */
defineProps<{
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

function pick(id: string | null): void {
  emit('switch', id)
}

</script>

<template>
  <el-dropdown trigger="click" @command="pick">
    <el-button link size="small" title="切换对话分支">
      ⑂ {{ activeBranchId ? (branchLabels[activeBranchId] ?? '分支') : '主分支' }}
    </el-button>
    <template #dropdown>
      <el-dropdown-menu>
        <el-dropdown-item
          :command="null"
          :disabled="activeBranchId === null"
        >主分支</el-dropdown-item>
        <el-dropdown-item
          v-for="b in branches"
          :key="b.id"
          :command="b.id"
          :disabled="activeBranchId === b.id"
        >{{ branchLabels[b.id] ?? b.id.slice(0, 8) }}</el-dropdown-item>
        <el-dropdown-item v-if="branches.length === 0" disabled>
          还没有分叉。在任意消息上点「⤴ 分叉」开一条新线。
        </el-dropdown-item>
      </el-dropdown-menu>
    </template>
  </el-dropdown>
</template>
