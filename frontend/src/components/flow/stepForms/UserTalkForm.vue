<script setup lang="ts">
/**
 * 「用户对话」节点的 config 表单：没有配置项。
 *
 * 引擎走到这里就停下，把下游作为卡片交给用户点 —— 只有出口，没有 config。
 */
</script>

<template>
  <div class="ucf-root">
    <p class="ucf-hint">这个类型没有配置项，直接点下方「保存」即可，配置只剩出口。</p>
  </div>
</template>

<style scoped>
.ucf-root {
  padding: 8px 0;
}

.ucf-hint {
  margin: 0;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}
</style>
