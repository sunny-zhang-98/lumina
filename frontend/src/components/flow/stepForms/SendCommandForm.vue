<script setup lang="ts">
/**
 * 「发指令」节点的 config 表单。
 *
 * 对应后端 `SendCommandConfig`：content / thinking / trust_level / model_id /
 * max_loops / keep_turn / attach_input / input_hint。
 */
import { computed } from 'vue'
import ModelSelector from '@/components/ModelSelector.vue'
import { useChatSession } from '@/stores/session'

export interface SendCommandForm {
  content: string
  thinking: boolean
  trust: number
  modelId: string
  maxLoops: number
  keepTurn: boolean
  attachInput: boolean
  inputHint: string
}

const form = defineModel<SendCommandForm>({ required: true })

const session = useChatSession()

/** 没选模型时的占位：跟随 SOP 默认模型，并带上它的显示名。 */
const sopModelHint = computed(() => {
  const id = session.sopDefaultModel
  if (!id) return '跟随 SOP 默认'
  for (const p of session.providers) {
    for (const m of p.models) {
      if (m.id === id) return `跟随 SOP 默认（${m.label}）`
    }
  }
  return `跟随 SOP 默认（${id}）`
})

const hint = computed(() => '以用户身份发一条消息，自动推进流程。')
</script>

<template>
  <div class="scf-root">
    <div class="scf-row">
      <label class="scf-label">指令</label>
      <textarea
        v-model="form.content"
        class="scf-textarea"
        rows="3"
        placeholder="这条节点要发出去的指令内容"
      />
    </div>

    <div class="scf-checks">
      <el-checkbox v-model="form.thinking">深度思考</el-checkbox>
      <el-checkbox v-model="form.keepTurn">保留轮次</el-checkbox>
    </div>

    <div class="scf-row">
      <label class="scf-label">信任级别</label>
      <el-input-number v-model="form.trust" :min="0" :max="9" size="small" controls-position="right" />
    </div>
    <div class="scf-row">
      <label class="scf-label">最大轮次</label>
      <el-input-number v-model="form.maxLoops" :min="0" :max="99" size="small" controls-position="right" />
    </div>
    <div class="scf-row">
      <label class="scf-label">模型</label>
      <ModelSelector
        class="scf-model"
        :providers="session.providers"
        :model-id="form.modelId"
        :placeholder="sopModelHint"
        @update:model-id="form.modelId = $event"
      />
      <button
        v-if="form.modelId"
        class="scf-model-clear"
        type="button"
        title="清空，跟随 SOP 默认模型"
        @click="form.modelId = ''"
      >
        清空
      </button>
    </div>

    <!-- 附带用户输入 + 输入提示：同一个开关的开关和补充 -->
    <div class="scf-row scf-row--inline">
      <el-checkbox v-model="form.attachInput" class="scf-attach">附带用户输入</el-checkbox>
      <input
        v-model="form.inputHint"
        class="scf-input"
        placeholder="等待用户输入时的提示语"
      />
    </div>

    <p class="scf-hint">{{ hint }}</p>
  </div>
</template>

<style scoped>
.scf-root {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.scf-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.scf-label {
  flex: 0 0 64px;
  padding-top: 5px;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}

.scf-model {
  flex: 1;
  min-width: 0;
}

.scf-model-clear {
  flex: 0 0 auto;
  padding: 4px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-soft);
  font-size: 0.75rem;
  cursor: pointer;
}

.scf-model-clear:hover {
  border-color: var(--ds-border-strong);
  color: var(--ds-text);
}

/* 行内并排：勾选框与输入框同一基线 */
.scf-row--inline {
  align-items: center;
}

.scf-row--inline .scf-attach {
  flex: 0 0 auto;
  height: auto;
  font-size: 0.8rem;
  color: var(--ds-text-soft);
}

.scf-input,
.scf-textarea {
  flex: 1;
  min-width: 0;
  padding: 5px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.82rem;
}

.scf-textarea {
  resize: vertical;
  font-family: inherit;
  line-height: 1.5;
}

.scf-checks {
  display: flex;
  gap: 12px;
  align-items: center;
  font-size: 0.78rem;
}

.scf-hint {
  margin: 0;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}
</style>
