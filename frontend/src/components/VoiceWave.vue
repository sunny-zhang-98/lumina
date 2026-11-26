<!--
  录音波形：一排竖柱，越新越靠右，右边留空表示「还没录到这儿」。

  纯展示组件 —— 数据来自 `useVoiceInput` 的 `levels`（0..1 的数组），
  这里不采样、不碰麦克风。柱子的宽度由容器分，所以不用 canvas，
  DOM 足够（80 根 div 的更新开销可以忽略），而且省掉一层 resize 处理。
-->
<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(
  defineProps<{
    /** 0..1 的电平序列，**最新在末尾** */
    levels: number[]
    /** 总共画多少根柱子（含右侧的空位） */
    bars?: number
  }>(),
  { bars: 80 },
)

/**
 * 补齐到 `bars` 根：左边补空、右边留白。
 *
 * 数据不够时靠右对齐 —— 新录的声音从右边长出来，和「时间向右流」一致；
 * 反过来（左对齐）会让人以为录音是从中间开始的。
 */
const slots = computed(() => {
  const data = props.levels.slice(-props.bars)
  const pad = props.bars - data.length
  return [
    ...Array.from({ length: Math.max(0, pad) }, () => 0),
    ...data,
  ]
})
</script>

<template>
  <div class="wave" :style="{ '--bars': bars }">
    <div
      v-for="(v, i) in slots"
      :key="i"
      class="wave-bar"
      :style="{ height: `${Math.max(6, v * 100)}%` }"
    ></div>
  </div>
</template>

<style scoped>
.wave {
  display: flex;
  align-items: center;
  /* 柱子和柱子之间留一道缝，太密会糊成一块 */
  gap: 1px;
  height: 100%;
  width: 100%;
  overflow: hidden;
}

.wave-bar {
  flex: 1 1 0;
  min-width: 1px;
  /* 静止时是 6% 高的一道细线，有声音才长起来 */
  border-radius: 1px;
  background: var(--ds-accent, #e5484d);
  /* 高度变化要动画，否则 50ms 一帧会显得很跳 */
  transition: height 80ms linear;
}
</style>
