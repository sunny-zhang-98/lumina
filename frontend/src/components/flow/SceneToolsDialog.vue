<script setup lang="ts">
/**
 * 场景栈合并后的工具 / 资源规则清单 —— 挂在按钮旁的弹出面板，只读展示。
 *
 * 数据来自 `flow_state.scene_tools` / `flow_state.scene_resources`：后端已按
 * 「栈底 → 栈顶」叠好，同名工具上层覆盖。这里不重新合并，只按来源场景的栈顺序排行。
 *
 * 触发器（按钮）由父组件通过 `#reference` 插槽给；本组件只管气泡里的内容。
 */
import { computed, ref } from 'vue'
import { ElPopover, ElSegmented, ElTable, ElTableColumn } from 'element-plus'
import type { SceneResource, SceneTool } from '@/api/flow'

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  /** 栈数组（底 → 顶），只用来排行的先后。 */
  stack?: string[]
  tools?: SceneTool[]
  resources?: SceneResource[]
  /** 资源规则都没命中时的默认档位。 */
  resourceDefault?: SceneResource['mode']
}>()

/** 当前 tab：tools / resources。 */
const tab = ref<'tools' | 'resources'>('tools')

/** 分段控件选项（带计数）。 */
const tabOptions = computed(() => [
  { label: `工具（${props.tools?.length ?? 0}）`, value: 'tools' as const },
  { label: `资源规则（${props.resources?.length ?? 0}）`, value: 'resources' as const },
])

/** access 简写：r/c/u/d，空 = 全部。 */
function accessLabel(a: SceneResource['access']): string {
  if (!a || !a.length) return '全部'
  return a.map((x) => x[0]).join('')
}

/** mode 的中文名 + 颜色类。 */
function modeLabel(m: SceneResource['mode']): string {
  switch (m) {
    case 'allow':
      return '放行'
    case 'ask':
      return '询问'
    case 'risky':
      return '危险询问'
    case 'deny':
      return '拒绝'
  }
}

/** 栈顺序（底 → 顶）用来排行的先后，没有来源的放最后。 */
const orderOf = computed(() => {
  const order = props.stack?.length ? [...props.stack] : []
  for (const t of props.tools ?? []) {
    const s = t.scene ?? ''
    if (s && !order.includes(s)) order.push(s)
  }
  return order
})

/** 按来源场景的栈顺序排好的行。 */
const rows = computed(() => {
  const order = orderOf.value
  const rank = (s?: string | null): number => {
    const i = s ? order.indexOf(s) : -1
    return i < 0 ? Number.MAX_SAFE_INTEGER : i
  }
  return [...(props.tools ?? [])]
    .map((t, i) => ({ t, i }))
    .sort((a, b) => rank(a.t.scene) - rank(b.t.scene) || a.i - b.i)
    .map((x) => x.t)
})
</script>

<template>
  <ElPopover
    v-model:visible="visible"
    placement="top-start"
    trigger="hover"
    :width="820"
    :show-arrow="false"
    :enterable="true"
    :show-timeout="150"
    :hide-timeout="200"
  >
    <template #reference>
      <slot name="reference" />
    </template>

    <div class="st-root">
      <div class="st-body">
        <template v-if="tab === 'tools'">
          <div v-if="!tools?.length" class="st-empty">当前场景栈没有工具。</div>
          <ElTable v-else :data="rows" class="st-table" max-height="50vh">
            <ElTableColumn prop="scene" label="场景" width="110">
              <template #default="{ row }">
                <span class="st-scene">{{ row.scene || '未归属' }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="name" label="名称" width="190">
              <template #default="{ row }">
                <code class="st-name">{{ row.name }}</code>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="chinese_name" label="中文名" width="150" show-overflow-tooltip />
            <ElTableColumn label="授权" width="80">
              <template #default="{ row }">
                <span class="st-mode" :class="{ on: row.auto_run }">{{
                  row.auto_run ? '免确认' : '需确认'
                }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="description" label="说明" min-width="240" show-overflow-tooltip />
          </ElTable>
        </template>

        <template v-else>
          <div v-if="!resources?.length" class="st-empty">当前场景栈没有资源规则。</div>
          <ElTable v-else :data="resources" class="st-table" max-height="50vh">
            <ElTableColumn label="#" width="46">
              <template #default="{ row, $index }">
                <span class="st-idx">{{ (row.index ?? $index) + 1 }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn label="场景" width="110">
              <template #default="{ row }">
                <span class="st-scene">{{ row.scene || '未归属' }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn label="匹配" min-width="240">
              <template #default="{ row }">
                <code class="st-name">{{ row.match?.length ? row.match.join(', ') : '*' }}</code>
              </template>
            </ElTableColumn>
            <ElTableColumn label="操作" width="80">
              <template #default="{ row }">
                <span class="st-mode">{{ accessLabel(row.access) }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn label="档位" width="100">
              <template #default="{ row }">
                <span class="st-mode" :class="`m-${row.mode}`">{{ modeLabel(row.mode) }}</span>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="reason" label="原因" min-width="180" show-overflow-tooltip />
          </ElTable>
          <div v-if="resources?.length" class="st-default">
            自上而下，第一条命中生效；都不命中 → {{ modeLabel(resourceDefault ?? 'ask') }}
          </div>
        </template>
      </div>

      <div class="st-foot">
        <ElSegmented v-model="tab" :options="tabOptions" size="small" />
      </div>
    </div>
  </ElPopover>
</template>

<style scoped>
.st-root {
  min-height: 100px;
}

.st-empty {
  font-size: 13px;
  color: var(--ds-text-dim);
}
.st-idx {
  font-family: var(--ds-font-mono, monospace);
  color: var(--ds-text-dim);
}
.st-default {
  margin-top: 6px;
  font-size: 12px;
  color: var(--ds-text-dim);
}

.st-body {
  min-height: 100px;
}

.st-foot {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--ds-border);
}

/* el-table 只做容器，细节分给各个单元 */
.st-table {
  --el-table-border-color: var(--ds-border);
  --el-table-bg-color: transparent;
  --el-table-tr-bg-color: transparent;
  --el-table-row-hover-bg-color: var(--ds-surface-2);
  --el-table-header-bg-color: transparent;
  --el-table-header-text-color: var(--ds-text-dim);
  --el-table-text-color: var(--ds-text);
  font-size: 0.9rem;
}

/* 行高放大一档，读得松一点 */
.st-table :deep(.el-table__cell) {
  padding: 12px 0;
}

/* 列宽都按内容给，不折行 */
.st-table :deep(.cell) {
  white-space: nowrap;
}

.st-table :deep(.el-table__header .el-table__cell) {
  padding: 10px 0;
  font-weight: 600;
}

.st-scene {
  color: var(--ds-primary);
  font-weight: 500;
}

.st-name {
  font-family: var(--ds-font-mono);
  font-size: 0.84rem;
  padding: 3px 8px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}

.st-mode {
  display: inline-block;
  padding: 2px 8px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text-dim);
  font-size: 0.8rem;
}

.st-mode.m-allow {
  color: var(--ds-success);
  background: color-mix(in srgb, var(--ds-success) 12%, var(--ds-surface-2));
}

.st-mode.m-ask {
  color: var(--ds-primary);
  background: color-mix(in srgb, var(--ds-primary) 12%, var(--ds-surface-2));
}

.st-mode.m-risky {
  color: var(--ds-warning, #d97706);
  background: color-mix(in srgb, var(--ds-warning, #d97706) 12%, var(--ds-surface-2));
}

.st-mode.m-deny {
  color: var(--ds-danger, #dc2626);
  background: color-mix(in srgb, var(--ds-danger, #dc2626) 12%, var(--ds-surface-2));
}

.st-mode.on {
  color: var(--ds-success);
  background: color-mix(in srgb, var(--ds-success) 12%, var(--ds-surface-2));
}
</style>
