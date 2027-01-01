<script setup lang="ts">
/**
 * 输入框候选列表 —— 纯列表，不再是「列表 + 表单」两阶段。
 *
 * 表单已经搬去 `input/ToolFormPanel.vue`：现在候选选中只**进入模式**，
 * 模式自己的展示由 `ControlPanel` 决定（指令只读区 / 工具表单）。
 *
 * 键盘由 `ControlPanel` 里的 textarea 处理，这里只管渲染与鼠标。
 */
import { computed } from 'vue'
import type { useCompletion } from '@/composables/useCompletion'

const props = defineProps<{
  completion: ReturnType<typeof useCompletion>
}>()

const emit = defineEmits<{
  pick: [index: number]
}>()

/** 多级补全时的路径标题（超过一层才显示）。 */
const pathTitle = computed(() => props.completion.path.value.join(' › '))

/** 当前模式名：栈顶那层的 key（指令 / 工具 / 更多 / 场景操作…）。 */
const modeName = computed(() => props.completion.top.value?.key ?? '')

/** 模式说明：栈顶槽的 `prompt`（函数形式按参数字求值，由 completion 求好了）。 */
const modeDesc = computed(() => props.completion.prompt.value ?? '')
</script>

<template>
  <div v-if="completion.showing.value" class="ds-cand-panel">
    <div v-if="completion.path.value.length > 1" class="ds-cand__path">{{ pathTitle }}</div>
    <div v-if="!completion.visible.value.length" class="ds-cand__empty">没有匹配项</div>
    <div
      v-for="(c, i) in completion.visible.value"
      :key="c.id"
      class="ds-cand"
      :class="{ active: i === completion.highlightRow.value }"
      @mousedown.prevent="emit('pick', completion.offset.value + i)"
    >
      <component
        v-if="c.render"
        :is="c.render"
        v-bind="c.renderProps"
        class="ds-cand__custom"
      />
      <template v-else>
        <span class="ds-cand__main">
          <span class="ds-cand__name">{{ c.label }}</span>
          <span v-if="c.sub" class="ds-cand__sub">{{ c.sub }}</span>
        </span>
        <span class="ds-cand__meta">
          <span v-if="c.tag" class="ds-cand__tag">{{ c.tag }}</span>
          <span v-if="c.note" class="ds-cand__note">{{ c.note }}</span>
          <span v-if="c.count" class="ds-cand__count">×{{ c.count }}</span>
        </span>
      </template>
    </div>
    <!-- 状态行：当前模式 + 模式说明 + 操作提示，钉在面板底部 -->
    <div class="ds-cand__footer">
      <span v-if="modeName" class="ds-cand__mode">{{ modeName }}</span>
      <span v-if="modeDesc" class="ds-cand__desc">{{ modeDesc }}</span>
      <span class="ds-cand__keys">Ctrl+j/k 选择 · Enter 确认 · Esc 返回</span>
    </div>
  </div>
</template>

<style scoped>
/* 列表的面板与条目样式在 `assets/candidates.css` 的 `ds-cand` 一节，这里不重复。 */
</style>
