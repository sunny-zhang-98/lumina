<script setup lang="ts">
/**
 * 场景的节点链 —— 展示当前场景 `steps` 的横向一条链，点节点开 `StepEditPopover`
 * 改标题 / 类型 / 配置 / 出口（保存 / 删除都直接落库）。
 *
 * `SceneDialog` 和 `SopSceneEditor` 共用。
 */
import { computed, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { getScene, putScene, deleteStep, type SceneSpec, type SceneMeta } from '@/api/sop'
import type { FlowChainNode } from '@/api/flow'
import FlowChain from '@/components/flow/FlowChain.vue'
import StepEditPopover from '@/components/flow/StepEditPopover.vue'
import type { StepDraft } from '@/components/flow/StepEditPopover.vue'

const props = defineProps<{
  sopName: string
  sceneName: string
  /** 当前场景的 steps（完整上下文，写回时要用）。 */
  steps: SceneSpec['steps']
  /** 全部场景（出口候选：场景名 + 该场景的节点）。 */
  scenes?: SceneMeta[]
}>()

const emit = defineEmits<{ changed: [] }>()

const nodes = computed<FlowChainNode[]>(() =>
  props.steps.map((n) => ({
    step_id: n.id,
    title: n.title,
    type: n.type as FlowChainNode['type'],
  })),
)

const sceneNames = computed(() => props.scenes?.map((s) => s.name) ?? [])
const nodesByScene = computed<Record<string, { id: string; title: string }[]>>(() => {
  const out: Record<string, { id: string; title: string }[]> = {}
  for (const s of props.scenes ?? []) {
    out[s.name] = s.chain.map((c) => ({ id: c.id, title: c.title }))
  }
  return out
})

const editStep = ref<StepDraft | null>(null)
const showPopover = ref(false)
const anchor = ref<{ x: number; y: number } | null>(null)

function onPick(n: FlowChainNode, e?: MouseEvent): void {
  const r = (e?.target as HTMLElement | null)?.getBoundingClientRect()
  anchor.value = r ? { x: r.left + r.width / 2, y: r.top } : null
  const s = props.steps.find((x) => x.id === n.step_id)
  if (!s) return
  editStep.value = {
    id: s.id,
    type: s.type,
    title: s.title,
    config: s.config ?? {},
    next: s.next ?? [],
  }
  showPopover.value = true
}

async function onSave(d: StepDraft): Promise<void> {
  if (!props.sopName || !props.sceneName) return
  try {
    const cur = await getScene(props.sopName, props.sceneName)
    await putScene(
      props.sopName,
      props.sceneName,
      {
        ...cur,
        steps: cur.steps.map((s) =>
          s.id === d.id
            ? {
                ...s,
                type: d.type,
                title: d.title,
                config: d.config,
                next: d.next.map((n) => ({ scene: n.scene ?? null, node: n.node ?? null })),
              }
            : s,
        ),
      },
      null,
    )
    ElMessage.success('已保存节点')
    showPopover.value = false
    editStep.value = null
    emit('changed')
  } catch (e) {
    ElMessage.error(`保存节点失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function onDelete(id: string, mode: 'self' | 'cascade'): Promise<void> {
  if (!props.sopName || !props.sceneName) return
  try {
    await ElMessageBox.confirm(
      mode === 'self'
        ? '只删除这个节点，前后的连线会自动接上。'
        : '删除这个节点会连同它下游的所有分支一起删除，且无法恢复。',
      mode === 'self' ? '删除自己' : '删除下游',
      { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' },
    )
  } catch {
    return
  }
  try {
    await deleteStep(props.sopName, id, mode)
  } catch (e) {
    ElMessage.error(`删除节点失败：${e instanceof Error ? e.message : String(e)}`)
    return
  }
  ElMessage.success('已删除')
  showPopover.value = false
  editStep.value = null
  emit('changed')
}
</script>

<template>
  <div class="snc">
    <div class="snc-title">节点（{{ nodes.length }}）</div>
    <FlowChain v-if="nodes.length" :nodes="nodes" clickable @pick="onPick" />
    <span v-else class="snc-empty">这个场景还没有节点。</span>

    <StepEditPopover
      v-model="showPopover"
      :step="editStep"
      :scene="sceneName"
      :scenes="sceneNames"
      :nodes-by-scene="nodesByScene"
      :anchor="anchor"
      @save="onSave"
      @delete="onDelete"
    />
  </div>
</template>

<style scoped>
.snc {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--ds-border);
}
.snc-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--ds-text-dim);
}
.snc-empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 4px 0;
}
</style>
