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
 *
 * 「还剩什么没得选」也归它管：一份 SOP 都没有时可从这里直接新建。
 */
import { computed, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import type { SopItem } from '@/api/chat'
import { deleteSop } from '@/api/flow'
import WorkspacePicker from '@/components/WorkspacePicker.vue'

const props = defineProps<{
  /** 只该传能加载的 SOP（`ok === true`），失败的滤掉。 */
  sops: SopItem[]
  /** 建会话中，按钮置灰防止连点 */
  creating?: boolean
}>()

const emit = defineEmits<{
  create: [sopName: string, title: string, workspaceRoot: string | null]
  /** 打开「新建 SOP」弹窗 */
  createSop: []
  /** 编辑某份 SOP（父组件打开角色设置弹窗） */
  editSop: [sopName: string]
  /** 删掉了一份 SOP（父组件负责刷新列表） */
  deleted: []
  /** 打开会话列表弹窗（弹窗由父组件持有） */
  openSessions: []
}>()

const pickedName = ref<string | null>(null)
const title = ref('')
/** 建会话时就定下的工作目录。null = 不设，本机工具不可用（和以前一样） */
const workspaceRoot = ref<string | null>(null)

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
  emit('create', pickedName.value, title.value.trim(), workspaceRoot.value)
}

/** 正在删的那份，按钮转圈 / 防连点。 */
const deleting = ref<string | null>(null)

async function remove(s: SopItem): Promise<void> {
  if (deleting.value) return
  const label = s.title || s.name
  try {
    await ElMessageBox.confirm(
      `删除 SOP「${label}」（${s.name}）会把整个目录连同节点、模式、策略、脚本一起删掉，无法恢复。`,
      '确认删除',
      { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' },
    )
  } catch {
    return // 用户取消
  }

  deleting.value = s.name
  try {
    await deleteSop(s.name)
    // 删的正好是选中的那份 —— 清掉选择，别让「创建会话」指向一份不存在的 SOP
    if (pickedName.value === s.name) pickedName.value = null
    ElMessage.success(`已删除 SOP「${label}」`)
    emit('deleted')
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    deleting.value = null
  }
}
</script>

<template>
  <div class="create-panel">
    <header class="cp-head">
      <div class="cp-head-main">
        <h1>开始一个新对话</h1>
        <p class="cp-sub">选一个 SOP</p>
      </div>
      <!-- 会话列表入口：和聊天页头部的「会话」同一个出口 —— 没有它，建新会话这一屏就回不到旧会话 -->
      <button
        type="button"
        class="hdr-link"
        title="切换会话（快捷键 s）"
        @click="emit('openSessions')"
      >会话</button>
    </header>

    <section class="cp-sops">
      <button
        v-for="s in sops"
        :key="s.name"
        type="button"
        :class="['cp-sop', { active: pickedName === s.name }]"
        @click="pick(s)"
      >
        <span class="cp-sop-head">
          <span class="cp-sop-name">{{ label(s) }}</span>
          <!-- 卡片上的两个小动作：@click.stop 免得顺带选中这张卡 -->
          <span
            class="cp-sop-act"
            role="button"
            tabindex="0"
            title="编辑提示词 / 工具 / 模式"
            @click.stop="emit('editSop', s.name)"
            @keydown.enter.stop="emit('editSop', s.name)"
          >编辑</span>
          <span
            class="cp-sop-act cp-sop-del"
            role="button"
            tabindex="0"
            title="删除这份 SOP"
            @click.stop="remove(s)"
            @keydown.enter.stop="remove(s)"
          >{{ deleting === s.name ? '…' : '删除' }}</span>
        </span>
        <span class="cp-sop-meta">
          {{ s.node_count ?? 0 }} 个节点<template v-if="s.entry_title"> · 从「{{ s.entry_title }}」开始</template>
        </span>
        <span v-if="s.description" class="cp-sop-desc">{{ s.description.slice(0, 90) }}</span>
        <span class="cp-sop-path">{{ s.name }}</span>
      </button>

      <!-- 建会话的唯一前置就是「有一份 SOP」，所以新建入口必须在这一屏里 -->
      <button type="button" class="cp-sop cp-sop-new" @click="emit('createSop')">
        <span class="cp-sop-name">＋ 新建 SOP</span>
        <span class="cp-sop-meta">写一份新的流程，建完就能直接选来开会话</span>
      </button>
    </section>

    <div v-if="sops.length === 0" class="cp-empty">
      还没有可用的 SOP。点上面的「＋ 新建 SOP」建一份，或者把一份
      <code>sop.yaml</code> 放进 <code>~/.lumina/sops/&lt;名字&gt;/</code> 再刷新，
      目录名必须等于 <code>name</code>。
    </div>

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

      <!--
        工作目录：留空也能建（行为和以前一样），但在这里选比进了会话再补强 ——
        忘了补的代价是第一轮工具全部 NO_WORKSPACE，而那时模型已经拿着报错往下走了。
      -->
      <span class="cp-label">工作目录（可留空）</span>
      <div class="cp-ws">
        <WorkspacePicker v-model="workspaceRoot" />
        <span class="cp-ws-hint">文件与命令工具只能在这里面操作</span>
      </div>
    </section>

    <footer class="cp-foot">
      <span class="cp-picked">
        {{ picked ? `已选：${label(picked)}` : '请先选一个 SOP' }}
      </span>
      <button class="ds-btn ds-btn--primary" :disabled="!canCreate" @click="submit">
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

.cp-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}
.cp-head-main {
  min-width: 0;
}
/* 与聊天页头部的 `.hdr-link` 同款：无边框纯文字链接 */
.hdr-link {
  flex: none;
  border: none;
  background: transparent;
  padding: 2px 4px;
  font-size: 0.85rem;
  font-family: inherit;
  color: var(--ds-text-soft);
  cursor: pointer;
  white-space: nowrap;
  transition: color 0.15s;
}
.hdr-link:hover {
  color: var(--ds-text-strong);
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

/* 新建卡片：虚线框，和「选已有」在视觉上区分开 */
.cp-sop-new {
  border-style: dashed;
  background: transparent;
}
.cp-sop-new .cp-sop-name {
  color: var(--ds-primary);
}

.cp-sop-name {
  font-weight: 600;
  font-size: 0.95rem;
}

/* 标题行：名字靠左，删除靠右 */
.cp-sop-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.cp-sop-head .cp-sop-name {
  flex: 1;
  min-width: 0;
}

/* 删除平时不显眼，hover 卡片才浮出来 —— 别让「选一份开始对话」变成删按钮面板 */
.cp-sop-act {
  flex: none;
  font-size: 0.72rem;
  font-weight: 400;
  color: var(--ds-text-dim);
  padding: 1px 6px;
  border-radius: var(--ds-r-sm, 4px);
  opacity: 0;
  transition: opacity 0.15s, color 0.15s, background 0.15s;
}
.cp-sop:hover .cp-sop-act,
.cp-sop-act:focus-visible {
  opacity: 1;
}
.cp-sop-act:hover {
  color: var(--ds-text-strong);
  background: var(--ds-fill, rgba(127, 127, 127, 0.12));
}
.cp-sop-del:hover {
  color: var(--ds-danger, #d9534f);
  background: var(--ds-danger-bg, rgba(217, 83, 79, 0.1));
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

/* 目录选择器那行：按钮和说明文字同一行，窄屏才换行 */
.cp-ws {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-top: 2px;
}
.cp-ws-hint {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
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
