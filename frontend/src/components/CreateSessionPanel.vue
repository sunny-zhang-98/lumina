<script setup lang="ts">
/**
 * 创建会话大面板 —— 进对话页的第一屏。
 *
 * 为什么要它：SOP 即流之后，「选 SOP」和「建会话」是同一件事的两面。
 * 会话一旦建起来，绑定的 SOP 就定了，中途只能切工作模式。所以必须先选定、
 * 再建。做成一个满屏面板，就是为了把这个顺序摆明白。
 *
 * SOP 是纯文件，没有 id —— 提交给后端的是 `sop_name`（也就是 `sop.name`）。
 * 会话标题可以自填，不填就等第一条消息自动截。
 */
import { computed, ref } from 'vue'
import type { SopItem } from '@/api/chat'

const props = defineProps<{
  /** 只该传能加载的 SOP（`ok === true`），失败的滤掉。 */
  sops: SopItem[]
  /** 建会话中，按钮置灰防止连点 */
  creating?: boolean
}>()

const emit = defineEmits<{
  create: [sopName: string, title: string]
}>()

const pickedName = ref<string | null>(null)
const title = ref('')

const picked = computed(() => props.sops.find(s => s.name === pickedName.value) ?? null)

/** 没选就不能建 —— 没有 SOP 的会话不知道按哪张图跑。 */
const canCreate = computed(() => !!pickedName.value && !props.creating)

/** 卡片主标题：有 title 用 title，否则退回 name。 */
function label(s: SopItem): string {
  return s.title || s.name
}

function pick(s: SopItem): void {
  pickedName.value = s.name
}

function submit(): void {
  if (!canCreate.value || !pickedName.value) return
  emit('create', pickedName.value, title.value.trim())
}
</script>

<template>
  <div class="create-panel">
    <header class="cp-head">
      <h1>开始一个新对话</h1>
      <p class="cp-sub">
        选一个 SOP —— 每个 SOP 是一张会自己往下走的流。会话开始后 SOP 就定了，中途只能切工作模式。
      </p>
    </header>

    <section class="cp-sops">
      <button
        v-for="s in sops"
        :key="s.name"
        type="button"
        :class="['cp-sop', { active: pickedName === s.name }]"
        @click="pick(s)"
      >
        <span class="cp-sop-name">{{ label(s) }}</span>
        <span class="cp-sop-meta">
          {{ s.node_count ?? 0 }} 个节点<template v-if="s.entry_title"> · 从「{{ s.entry_title }}」开始</template>
        </span>
        <span v-if="s.description" class="cp-sop-desc">{{ s.description.slice(0, 90) }}</span>
        <span class="cp-sop-path">{{ s.name }}</span>
      </button>
      <div v-if="sops.length === 0" class="cp-empty">
        还没有可用的 SOP。把一份 <code>sop.yaml</code> 放进
        <code>~/.lumina/sops/&lt;名字&gt;/</code> 再刷新，目录名必须等于 <code>name</code>。
      </div>
    </section>

    <section class="cp-form">
      <label class="cp-label" for="cp-title">会话标题（可留空）</label>
      <input
        id="cp-title"
        v-model="title"
        class="cp-input"
        placeholder="留空则用第一条消息的前 50 字"
        maxlength="120"
        @keydown.enter="submit"
      />
    </section>

    <footer class="cp-foot">
      <span class="cp-picked">
        {{ picked ? `已选：${label(picked)}` : '请先选一个 SOP' }}
      </span>
      <button class="btn btn-primary" :disabled="!canCreate" @click="submit">
        {{ creating ? '创建中…' : '创建会话' }}
      </button>
    </footer>
  </div>
</template>

<style scoped>
.create-panel {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 20px;
  padding: 48px 40px;
  overflow-y: auto;
  min-width: 0;
}

.cp-head h1 {
  font-size: 1.5rem;
  margin: 0 0 6px;
}
.cp-sub {
  margin: 0;
  color: var(--ds-text-soft);
  font-size: 0.88rem;
  line-height: 1.6;
  max-width: 64ch;
}

.cp-sops {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
  gap: 12px;
}

.cp-sop {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 14px 16px;
  text-align: left;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-surface);
  color: var(--ds-text);
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s;
}
.cp-sop:hover {
  border-color: var(--ds-primary-border-soft);
}
.cp-sop.active {
  border-color: var(--ds-primary);
  background: var(--ds-primary-bg);
}

.cp-sop-name {
  font-weight: 600;
  font-size: 0.95rem;
}
.cp-sop-meta {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}
.cp-sop-desc {
  font-size: 0.76rem;
  color: var(--ds-text-soft);
  line-height: 1.45;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
}
.cp-sop-path {
  font-size: 0.7rem;
  color: var(--ds-text-dim);
  font-family: var(--ds-font-mono, monospace);
}

.cp-empty {
  color: var(--ds-text-dim);
  font-size: 0.88rem;
  padding: 24px 0;
}

.cp-form {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-width: 520px;
}
.cp-label {
  font-size: 0.8rem;
  color: var(--ds-text-soft);
}
.cp-input {
  padding: 9px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-size: 0.92rem;
  font-family: inherit;
  outline: none;
}
.cp-input:focus {
  border-color: var(--ds-primary-border);
}

.cp-foot {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-top: auto;
}
.cp-picked {
  font-size: 0.84rem;
  color: var(--ds-text-soft);
}
</style>
