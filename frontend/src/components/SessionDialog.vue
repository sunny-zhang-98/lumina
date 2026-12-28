<script setup lang="ts">
/**
 * 会话列表弹窗（快捷键 `s`）。
 *
 * 外壳（`el-dialog`）与内容（`SessionPanel`）都在这里 —— 打开 / 关闭、每次打开
 * 重拉列表、以及「新建」按钮都在本文件内闭环，`ChatView` 只需要
 * `<SessionDialog v-model:visible="showSessions" />`。
 *
 * 用 el-dialog 而不是自己抽外壳：它自带遮罩、Esc（焦点在弹窗内时）、点遮罩
 * 关闭，且走 useModal 的 modal 作用域。
 */
import { ref, watch } from 'vue'
import { ElDialog } from 'element-plus'
import SessionPanel from './SessionPanel.vue'

const props = defineProps<{
  currentSessionId: string | null
}>()

const emit = defineEmits<{
  select: [sessionId: string]
  create: []
  deleted: [sessionId: string]
}>()

const visible = defineModel<boolean>('visible', { default: false })

/** 每次打开都让面板重拉一次 —— 关着的那段时间可能有增删。 */
const sessionPanelRef = ref<{ reload: () => void } | null>(null)
watch(visible, open => {
  if (open) void sessionPanelRef.value?.reload()
})
</script>

<template>
  <ElDialog
    v-model="visible"
    width="min(900px, 96vw)"
    top="8vh"
    append-to-body
    class="session-dialog"
  >
    <!-- 新建按钮放标题栏：它是这个弹窗的主操作，占列表第一行只会白吃一条高度 -->
    <template #header="{ titleId, titleClass }">
      <div class="session-dialog__head">
        <span :id="titleId" :class="titleClass">会话</span>
        <button class="ds-btn ds-btn--primary" @click="visible = false; emit('create')">＋ 新建</button>
      </div>
    </template>

    <SessionPanel
      ref="sessionPanelRef"
      :currentSessionId="props.currentSessionId"
      @select="sid => { visible = false; emit('select', sid) }"
      @deleted="sid => emit('deleted', sid)"
    />
  </ElDialog>
</template>

<style scoped>
.session-dialog__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
</style>
