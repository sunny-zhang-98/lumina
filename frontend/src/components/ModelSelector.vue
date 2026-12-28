<script setup lang="ts">
import { ref, computed } from 'vue'
import type { Provider } from '@/api/chat'

const props = defineProps<{
  providers: Provider[]
  modelId: string
  /** 没有值时按钮上显示的文字（缺省 = 空字符串）。 */
  placeholder?: string
}>()

const emit = defineEmits<{
  'update:modelId': [id: string]
}>()

const open = ref(false)

const currentModel = computed(() => {
  for (const p of props.providers) {
    for (const m of p.models) {
      if (m.id === props.modelId) return { model: m.label }
    }
  }
  return { model: props.modelId || props.placeholder || '' }
})

function select(modelId: string) {
  emit('update:modelId', modelId)
  open.value = false
}

function toggle() {
  open.value = !open.value
}
</script>

<template>
  <div class="model-selector">
    <button class="selector-btn" @click="toggle" title="切换模型">
      <span class="model-icon"><Icon name="agent" :size="14" /></span>
      <span class="model-label">{{ currentModel.model }}</span>
      <span class="arrow" :class="{ up: open }">▾</span>
    </button>
    <div v-if="open" class="dropdown">
      <div v-for="provider in providers" :key="provider.id" class="provider-group">
        <div class="provider-name">{{ provider.label }}</div>
        <div
          v-for="model in provider.models"
          :key="model.id"
          :class="['model-item', { active: model.id === modelId }]"
          @click="select(model.id)"
        >
          <span class="check">{{ model.id === modelId ? '●' : '○' }}</span>
          {{ model.label }}
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.model-selector {
  position: relative;
  font-size: 0.82rem;
}

.selector-btn {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  background: var(--ds-surface-2);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  color: var(--ds-text);
  font-size: inherit;
  white-space: nowrap;
}

.selector-btn:hover {
  background: var(--ds-border);
}

.model-icon {
  font-size: 0.9rem;
}

.model-label {
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.arrow {
  font-size: 0.7rem;
  transition: transform 0.15s;
}

.arrow.up {
  transform: rotate(180deg);
}

.dropdown {
  position: absolute;
  bottom: 100%;
  left: 0;
  margin-bottom: 4px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
  min-width: 240px;
  max-height: 300px;
  overflow-y: auto;
  z-index: 100;
}

.provider-group {
  padding: 6px 0;
}

.provider-group + .provider-group {
  border-top: 1px solid var(--ds-border);
}

.provider-name {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  padding: 4px 12px;
  font-weight: 600;
}

.model-item {
  padding: 5px 12px 5px 28px;
  cursor: pointer;
  color: var(--ds-text);
  font-size: 0.85rem;
  display: flex;
  align-items: center;
  gap: 6px;
}

.model-item:hover {
  background: var(--ds-surface-2);
}

.model-item.active {
  color: var(--ds-primary);
  font-weight: 600;
}

.check {
  font-size: 0.7rem;
  width: 12px;
}
</style>
