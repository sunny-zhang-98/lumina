<script setup lang="ts">
/**
 * 状态选择弹窗 —— 角色默认勾选用。
 *
 * 与 [`ToolPickerModal`] 是近亲，但**故意不做泛化**：两者的条目模型不一样。
 * 工具是扁平的 `name`，状态要按插件分组、完整名得拼成 `<plugin_id>.<key>`、
 * 还得能标出「这个插件现在离线」。为两个调用点造一层抽象，换来的只是
 * 一个更难看懂的组件 —— 仓库的惯例本来就是自包含（这两个模态各带一份同样的 CSS）。
 *
 * 与插件面板里的勾选**不是**一套交互：那里要的是「勾选框挨着该状态的实时值」，
 * 这里要的是「跨插件的可搜索列表」。
 */
import { computed, ref, watch } from 'vue'
import type { PluginInfo } from '@/api/chat'

const props = defineProps<{
  visible: boolean
  plugins: PluginInfo[]
  /** 已选中的**完整名**（`<plugin_id>.<key>`），用来从候选里排除 */
  existing: string[]
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  pick: [fullName: string]
}>()

const keyword = ref('')

watch(
  () => props.visible,
  v => {
    if (v) keyword.value = ''
  },
)

interface Candidate {
  /** 完整名，勾选与注入用的都是它 */
  full: string
  plugin_id: string
  /** 插件此刻是否在线 —— 离线的也列出来（见下） */
  online: boolean
  key: string
  chinese_name: string
  description: string
}

const available = computed<Candidate[]>(() => {
  const taken = new Set(props.existing)
  const kw = keyword.value.trim().toLowerCase()

  const out: Candidate[] = []
  for (const p of props.plugins) {
    for (const s of p.states) {
      const full = `${p.plugin_id}.${s.key}`
      if (taken.has(full)) continue
      if (
        kw &&
        !full.toLowerCase().includes(kw) &&
        !s.chinese_name.toLowerCase().includes(kw) &&
        !(s.description ?? '').toLowerCase().includes(kw)
      ) {
        continue
      }
      out.push({
        full,
        plugin_id: p.plugin_id,
        online: p.online,
        key: s.key,
        chinese_name: s.chinese_name,
        description: s.description,
      })
    }
  }
  // 排序：先按插件，再按 key。稳定顺序让同一个状态每次都在同一个位置 ——
  // 列表在搜索时乱跳是没法用的。
  out.sort(
    (a, b) => a.plugin_id.localeCompare(b.plugin_id) || a.key.localeCompare(b.key),
  )
  return out
})

/**
 * 候选里出现了哪些插件。
 *
 * 离线的插件**照样列出来**：勾选是类型级的，与实例无关，所以给一个暂时下线的
 * 插件勾上是合理的（它回来就生效）。藏起来的话，用户会以为「这个状态没了」，
 * 而去把角色里那条正确的勾选删掉。
 */
const pluginCount = computed(() => new Set(available.value.map(c => c.plugin_id)).size)

function close(): void {
  emit('update:visible', false)
}

function pick(full: string): void {
  emit('pick', full)
}
</script>

<template>
  <Teleport to="body">
    <div v-if="visible" class="modal-overlay" @click.self="close">
      <div class="modal-card">
        <div class="modal-header">
          <h2>添加状态</h2>
          <button class="btn-close" @click="close"><Icon name="close" :size="14" /></button>
        </div>

        <div class="modal-search">
          <input
            v-model="keyword"
            class="search-input"
            placeholder="搜索状态名 / 中文名 / 描述..."
            autofocus
          />
        </div>

        <div class="modal-body">
          <div v-if="available.length === 0" class="modal-empty">
            {{ keyword.trim() ? '没有匹配的状态' : '所有状态都已添加' }}
          </div>

          <button
            v-for="c in available"
            :key="c.full"
            class="state-option"
            @click="pick(c.full)"
          >
            <div class="state-option-main">
              <div class="state-option-head">
                <code class="state-option-name">{{ c.full }}</code>
                <span class="state-option-cn">{{ c.chinese_name }}</span>
                <span v-if="!c.online" class="state-option-badge offline">离线</span>
              </div>
              <div class="state-option-desc" v-if="c.description">{{ c.description }}</div>
            </div>
            <span class="state-option-add">＋</span>
          </button>
        </div>

        <div class="modal-footer">
          <span class="footer-hint">
            点击状态即可加入，可连续添加
            <template v-if="pluginCount > 1">（来自 {{ pluginCount }} 个插件）</template>
          </span>
          <button class="btn btn-primary" @click="close">完成</button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 560px;
  max-width: 90vw;
  max-height: 70vh;
  display: flex;
  flex-direction: column;
  box-shadow: var(--ds-shadow-modal);
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.modal-header h2 {
  font-size: 1.1rem;
  margin: 0;
}

.btn-close {
  background: none;
  border: none;
  font-size: 1.1rem;
  cursor: pointer;
  color: var(--ds-text-soft);
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
}

.btn-close:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}

.modal-search {
  padding: 12px 16px 4px;
  flex-shrink: 0;
}

.search-input {
  width: 100%;
  padding: 8px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  font-size: 0.88rem;
  font-family: inherit;
  outline: none;
  box-sizing: border-box;
}

.search-input:focus {
  border-color: var(--ds-primary);
}

.modal-body {
  overflow-y: auto;
  padding: 8px 16px 16px;
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.modal-empty {
  text-align: center;
  color: var(--ds-text-dim);
  padding: 32px 0;
  font-size: 0.9rem;
}

.state-option {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  text-align: left;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  padding: 10px 12px;
  cursor: pointer;
  transition: all 0.15s;
  font-family: inherit;
}

.state-option:hover {
  border-color: var(--ds-primary);
  background: var(--ds-surface);
}

.state-option-main {
  flex: 1;
  min-width: 0;
}

.state-option-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.state-option-name {
  font-size: 0.82rem;
  font-family: var(--ds-font-mono);
  background: var(--ds-surface-2);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  color: var(--ds-text-strong);
}

.state-option-cn {
  font-size: 0.85rem;
  color: var(--ds-text);
}

.state-option-badge {
  font-size: 0.68rem;
  padding: 1px 7px;
  border-radius: var(--ds-r-md);
  flex-shrink: 0;
}

.state-option-badge.offline {
  background: var(--ds-warning-bg);
  color: var(--ds-warning);
}

.state-option-desc {
  margin-top: 4px;
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  line-height: 1.5;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
}

.state-option-add {
  font-size: 1.1rem;
  color: var(--ds-primary);
  flex-shrink: 0;
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 20px;
  border-top: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.footer-hint {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}


</style>
