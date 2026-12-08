/**
 * 三度数刻度：紧急度 / 重要度 / 难度，各 5 段格子。
 *
 * 目标节点、目标列表卡片、行动节点、行动卡片四处共用，统一显示规则。
 */
<script setup lang="ts">
defineProps<{
  urgency?: number | null
  importance?: number | null
  difficulty?: number | null
}>()

const LEVELS = [
  { key: 'urgency', icon: 'urgent', label: '紧急度' },
  { key: 'importance', icon: 'star', label: '重要度' },
  { key: 'difficulty', icon: 'difficulty', label: '难度' },
] as const
</script>

<template>
  <span class="level-badges">
    <span v-for="lv in LEVELS" :key="lv.key" class="level-badge" :title="lv.label">
      <Icon :name="lv.icon" :size="12" /><span class="level-block">
        <i
          v-for="n in 5"
          :key="n"
          :class="{ on: n <= ((lv.key === 'urgency' ? urgency : lv.key === 'importance' ? importance : difficulty) ?? 0) }"
        />
      </span>
    </span>
  </span>
</template>
