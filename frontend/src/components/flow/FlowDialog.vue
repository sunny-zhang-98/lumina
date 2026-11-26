<script setup lang="ts">
/**
 * 流程编辑弹窗 —— 编辑**当前角色**的流。
 *
 * 没有「流程列表」了：角色即流。左边那列选流程的侧栏随之删除，弹窗就是
 * 一张画布，画的是 `roleId` 这张图的节点和连线。
 */
import { defineAsyncComponent } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'

const FlowEditor = defineAsyncComponent(
  () => import('@/components/flow/FlowEditor.vue'),
)

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  /** 要编辑哪个角色的流。角色即流，所以这里既是角色 id 也是「流程 id」。 */
  roleId?: string | null
  /** 会话当前停在的节点 id（来自运行态）—— 透传给编辑器高亮。 */
  currentStepId?: string | null
  /** 当前会话的实时开关：send_command 编辑时用作未填项的默认值。 */
  sessionDefaults?: {
    thinking: boolean
    model_id: string | null
    role_id: string | null
    trust_level: number | null
  }
  providers?: import('@/api/chat').Provider[]
  /** 全量工具定义 —— 右侧「模式」栏编辑放行策略时要用。 */
  allTools?: import('@/api/chat').ToolDef[]
}>()
</script>

<template>
  <ElDialog
    v-model="visible"
    title="角色流程"
    width="90%"
    top="4vh"
    class="flow-dialog"
    append-to-body
    destroy-on-close
  >
    <div class="flow-dialog-body">
      <FlowEditor
        v-if="props.roleId"
        :key="props.roleId"
        :role-id="props.roleId"
        :current-step-id="props.currentStepId"
        :session-defaults="props.sessionDefaults"
        :providers="props.providers"
        :all-tools="props.allTools ?? []"
        @close="visible = false"
      />
      <p v-else class="fd-hint">先进入一个会话 —— 流程属于角色，没有角色就没有图。</p>
    </div>
  </ElDialog>
</template>

<style scoped>
.flow-dialog-body {
  display: flex;
  height: calc(100vh - 200px);
  min-height: 0;
}
.fd-hint {
  margin: 8px 4px;
  font-size: 12px;
  color: var(--ds-text-dim);
}
</style>
