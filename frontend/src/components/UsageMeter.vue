<script setup lang="ts">
import { computed, ref } from 'vue'
import { totalTokens, type TokenUsage } from '@/api/chat'

const props = defineProps<{
  /** 本会话累计消耗，四者相加即为合计 */
  usage: TokenUsage
  /** 当前上下文视图下的 token 估算；`null` = 还没算出来 */
  contextTokens: number | null
}>()

/** 消耗明细面板是否展开 */
const showUsage = ref(false)

/** 10480 → "10.5k"。小于 1000 的数字原样显示 —— 补个 ".0k" 反而看不清。 */
function formatTokens(n: number): string {
  if (n < 1000) return String(n)
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

/**
 * 缓存命中率：cache_read / (cache_read + 输入未命中 + 缓存写入)。
 *
 * 分母是「喂进去的 token 总量」（只算输入侧，不含输出）。输入与缓存命中互斥，
 * 二者连同缓存写入一起才是这一轮真正读进上下文的量。
 *
 * 没发生过任何输入时返回 null —— 显示 0% 会被误读成「命中率差」。
 */
const cacheHitRate = computed<string | null>(() => {
  const u = props.usage
  const totalInput = u.input_tokens + u.cache_read_input_tokens + u.cache_creation_input_tokens
  if (totalInput === 0) return null
  return `${((u.cache_read_input_tokens / totalInput) * 100).toFixed(1)}%`
})
</script>

<template>
  <!--
    token 消耗：一个块里两段读数 —— 总消耗（本会话累计）与上下文
    （下一次发消息实际带进去的量）。点「总消耗」展开明细。
  -->
  <div class="usage-meter">
    <button
      class="usage-chip"
      :class="{ active: showUsage }"
      title="本会话累计 token 消耗，点击查看明细"
      @click="showUsage = !showUsage"
    ><span class="usage-label">总消耗</span> {{ formatTokens(totalTokens(usage)) }}<template v-if="cacheHitRate"><span
      class="usage-rate-sep"
    >·</span><span
      class="usage-rate-inline"
      title="缓存命中率：缓存命中 ÷ 输入侧总量"
    >命中 {{ cacheHitRate }}</span></template></button>

    <button
      class="usage-chip context-chip"
      title="当前上下文视图下的 token 估算（下一次发消息实际带进去的量）"
    ><span class="usage-label">上下文</span> {{ contextTokens === null ? '—' : formatTokens(contextTokens) }}</button>

    <div v-if="showUsage" class="usage-panel">
      <div class="usage-row usage-total">
        <span>合计</span>
        <b>{{ totalTokens(usage).toLocaleString() }}</b>
      </div>
      <!--
        四行是**并列**的，不能把「缓存命中」缩进到「输入」下面 ——
        实测确认二者互斥（input_tokens 不含缓存），缩进会读成「命中是输入的
        一部分」，那正是最容易算重的地方。
      -->
      <div class="usage-row">
        <span>输入（未命中缓存）</span>
        <b>{{ usage.input_tokens.toLocaleString() }}</b>
      </div>
      <div class="usage-row">
        <span>缓存命中</span>
        <b>{{ usage.cache_read_input_tokens.toLocaleString() }}</b>
      </div>
      <div v-if="usage.cache_creation_input_tokens > 0" class="usage-row">
        <span>缓存写入</span>
        <b>{{ usage.cache_creation_input_tokens.toLocaleString() }}</b>
      </div>
      <div class="usage-row">
        <span>输出</span>
        <b>{{ usage.output_tokens.toLocaleString() }}</b>
      </div>
      <div class="usage-row usage-rate">
        <span title="缓存命中 ÷ 输入侧总量（输入未命中 + 缓存命中 + 缓存写入）">缓存命中率</span>
        <b>{{ cacheHitRate ?? '—' }}</b>
      </div>
      <div class="usage-note">四项相加即合计（输入与缓存命中互不重叠）</div>
    </div>
  </div>
</template>

<style scoped>
/* 面板相对它定位，所以量器本身是定位上下文。
   两段读数并排成一个块：中间只留一条分隔，不再各自占一个 `.usage-meter` */
.usage-meter {
  position: relative;
  flex-shrink: 0;
  display: inline-flex;
  align-items: stretch;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  overflow: visible;
}

/* 前置文字（「总消耗」「上下文」）：比数字淡一档，避免和数字抢注意力 */
.usage-label {
  color: var(--ds-text-soft);
  font-family: var(--ds-font-sans, inherit);
  font-weight: 400;
}

.usage-chip {
  font-size: 0.8rem;
  color: var(--ds-text);
  background: transparent;
  border: none;
  padding: 4px 11px;
  border-radius: 0;
  font-family: var(--ds-font-mono);
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.15s;
}

/* 两段读数之间一条竖向分隔线，拼成同一个块 */
.usage-chip + .usage-chip {
  border-left: 1px solid var(--ds-border);
}

.usage-chip:hover,
.usage-chip.active {
  background: var(--ds-surface-3);
}

.usage-chip:first-child { border-radius: var(--ds-r-sm) 0 0 var(--ds-r-sm); }
.usage-chip:last-child { border-radius: 0 var(--ds-r-sm) var(--ds-r-sm) 0; }

/* chip 里的命中率：与主读数同字号、同一等宽字体，只用颜色区分 */
.usage-rate-sep {
  margin: 0 6px;
  color: var(--ds-border-strong);
}
.usage-rate-inline {
  color: var(--ds-text-soft);
}

/* 上下文 token 估算用不同配色，和累计消耗区分开 */
.context-chip {
  color: var(--ds-primary);
  background: var(--ds-primary-bg);
}

.context-chip:hover,
.context-chip.active {
  background: var(--ds-primary-bg);
}

.usage-panel {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 20;
  /* 够宽，底下的说明才不会把「重叠）」甩到单独一行变成孤字 */
  min-width: 264px;
  padding: 10px 12px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-pop);
  font-size: 0.78rem;
  color: var(--ds-text);
}

.usage-row {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 0;
}

.usage-row b {
  font-family: var(--ds-font-mono);
  font-weight: 600;
}

.usage-total {
  padding-bottom: 6px;
  margin-bottom: 6px;
  border-bottom: 1px solid var(--ds-border);
  color: var(--ds-text-strong);
}

.usage-total b {
  font-size: 0.92rem;
}

.usage-note {
  margin-top: 8px;
  padding-top: 6px;
  border-top: 1px solid var(--ds-border);
  font-size: 0.68rem;
  color: var(--ds-text-dim);
  line-height: 1.4;
}
</style>
