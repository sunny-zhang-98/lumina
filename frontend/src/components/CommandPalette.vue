<script lang="ts">
/** 面板的一项。放在普通 `<script>` 里 —— `<script setup>` 不允许 ES 导出 */
export interface PaletteItem {
  id: string
  label: string
  /** 标题右边的小字，例如「3 个工具」 */
  sub?: string
}
</script>

<script setup lang="ts">
/**
 * 命令面板：输入筛选 + ↑↓ 选 + Enter 确认。
 *
 * **不含任何键盘的全局监听**，只在自己输入框上处理 `↑ ↓ Enter`（那几个键在面板
 * 内是「移动光标」的意思，出了面板没有意义，所以不必进注册表）。`Esc` 归
 * `ChatView` 那条 `modal.escape` —— 它已经知道该关哪一层，这里再抢一次就成
 * 两套规则各关各的了。
 *
 * 打开时由调用方 `holdScope('modal')`，于是背后的 `y` / `t` 自动闭嘴。
 */
import { computed, nextTick, ref, watch } from 'vue'

const props = defineProps<{
  visible: boolean
  title: string
  items: PaletteItem[]
  /** 当前已选中的那项，给个高亮 */
  currentId?: string | null
  placeholder?: string
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  select: [item: PaletteItem]
}>()

const query = ref('')
const activeIndex = ref(0)
const inputEl = ref<HTMLInputElement | null>(null)

/**
 * 筛选：空白分词，全部命中才算 —— 「cam plan」能同时命中 `camera-studio / get_plan`
 * 这类名字，比整串精确匹配好用得多。
 */
const filtered = computed<PaletteItem[]>(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean)
  if (words.length === 0) return props.items
  return props.items.filter(item => {
    const hay = `${item.label} ${item.sub ?? ''}`.toLowerCase()
    return words.every(w => hay.includes(w))
  })
})

watch(
  () => props.visible,
  async open => {
    if (!open) return
    query.value = ''
    // 打开时把高亮放在当前已选项上；没有就第一项
    const idx = props.items.findIndex(i => i.id === props.currentId)
    activeIndex.value = Math.max(idx, 0)
    await nextTick()
    inputEl.value?.focus()
  },
)

// 筛选结果变短时下标会越界 —— 越界后 Enter 就选不到东西，看上去像卡住了
watch(filtered, list => {
  if (activeIndex.value >= list.length) activeIndex.value = Math.max(list.length - 1, 0)
})

function move(delta: number): void {
  const n = filtered.value.length
  if (n === 0) return
  // 首尾相接：二十项的时候按一下 ↑ 就能到最后一项，比按十九下强
  activeIndex.value = (activeIndex.value + delta + n) % n
}

function confirm(): void {
  const item = filtered.value[activeIndex.value]
  if (!item) return
  emit('select', item)
  emit('update:visible', false)
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    move(1)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    move(-1)
  } else if (e.key === 'Enter') {
    e.preventDefault()
    confirm()
  }
}

function close(): void {
  emit('update:visible', false)
}
</script>

<template>
  <Teleport to="body">
    <div v-if="visible" class="palette-overlay" @click.self="close">
      <div class="palette-card">
        <div class="palette-search">
          <span class="palette-icon"><Icon name="search" :size="15" /></span>
          <input
            ref="inputEl"
            v-model="query"
            class="palette-input"
            :placeholder="placeholder ?? title"
            @keydown="onKeydown"
          />
        </div>

        <div v-if="filtered.length === 0" class="palette-empty">没有匹配项</div>
        <div v-else class="palette-list">
          <div
            v-for="(item, i) in filtered"
            :key="item.id"
            :class="['palette-item', { active: i === activeIndex, current: item.id === currentId }]"
            @mouseenter="activeIndex = i"
            @click="emit('select', item); emit('update:visible', false)"
          >
            <span class="palette-label">{{ item.label }}</span>
            <span v-if="item.sub" class="palette-sub">{{ item.sub }}</span>
          </div>
        </div>

        <div class="palette-footer">
          <span><kbd>↑</kbd><kbd>↓</kbd> 选择</span>
          <span><kbd>Enter</kbd> 确认</span>
          <span><kbd>Esc</kbd> 关闭</span>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.palette-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding-top: 12vh;
  z-index: 1100;
}

.palette-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 680px;
  max-width: 92vw;
  max-height: 64vh;
  display: flex;
  flex-direction: column;
  box-shadow: var(--ds-shadow-modal);
  overflow: hidden;
}

.palette-search {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 16px 20px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.palette-icon {
  font-size: 1.1rem;
  opacity: 0.7;
}

.palette-input {
  flex: 1;
  min-width: 0;
  padding: 6px 4px 6px 10px;
  border: none;
  outline: none;
  background: transparent;
  color: var(--ds-text-strong);
  font-size: 1.15rem;
  font-family: inherit;
  line-height: 1.4;
}

.palette-empty {
  padding: 24px 0;
  text-align: center;
  color: var(--ds-text-dim);
  font-size: 0.9rem;
}

.palette-list {
  overflow-y: auto;
  padding: 6px;
}

.palette-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
}

/* 键盘移到的位置和鼠标移到的位置要长得一样，否则用户不知道 Enter 会选哪个 */
.palette-item.active {
  background: var(--ds-surface-2);
}

.palette-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 0.9rem;
  color: var(--ds-text);
}

/* 当前生效的那项用一个小圆点标出来，和「光标在这」是两件事 */
.palette-item.current .palette-label {
  font-weight: 600;
  color: var(--ds-primary-hover);
}

.palette-sub {
  font-size: 0.75rem;
  color: var(--ds-text-soft);
  flex-shrink: 0;
}

.palette-footer {
  display: flex;
  gap: 14px;
  padding: 8px 16px;
  border-top: 1px solid var(--ds-border);
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  flex-shrink: 0;
}

.palette-footer kbd {
  font-family: var(--ds-font-mono);
  font-size: 0.7rem;
  padding: 1px 4px;
  margin-right: 2px;
  border: 1px solid var(--ds-border-strong);
  border-bottom-width: 2px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}
</style>
