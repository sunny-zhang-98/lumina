<script setup lang="ts">
/**
 * 流程编辑弹窗 —— 编辑一份 **SOP**。
 *
 * 没有「流程列表」了，也没有「角色」这一层：一张图就是一份 `sop.yaml`，
 * 身份是它的名字（目录名 = `spec.name`）。
 */
import { defineAsyncComponent } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'

const FlowEditor = defineAsyncComponent(
  () => import('@/components/flow/FlowEditor.vue'),
)

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  /** 要编辑哪份 SOP。名字即身份。 */
  sopName?: string | null
  /** 会话当前停在的节点 id（来自运行态）—— 透传给编辑器高亮。 */
  currentStepId?: string | null
  /** 当前会话的实时开关：send_command 编辑时用作未填项的默认值。 */
  sessionDefaults?: {
    thinking: boolean
    model_id: string | null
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
    title="SOP 流程"
    width="90%"
    top="4vh"
    class="flow-dialog"
    append-to-body
    destroy-on-close
  >
    <div class="flow-dialog-body">
      <FlowEditor
        v-if="props.sopName"
        :key="props.sopName"
        :sop-name="props.sopName"
        :current-step-id="props.currentStepId"
        :session-defaults="props.sessionDefaults"
        :providers="props.providers"
        :all-tools="props.allTools ?? []"
        @close="visible = false"
      />
      <p v-else class="fd-hint">这个会话没有绑定 SOP —— 没有 SOP 就没有图。</p>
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
