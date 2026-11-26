<script setup lang="ts">
/**
 * 沙箱渲染插件提供的 HTML。
 *
 * 安全约束见 utils/pluginSandbox.ts 的模块注释，简言之：
 * `sandbox="allow-scripts"`（**绝不加 allow-same-origin**）+ CSP `connect-src 'none'`
 * + `referrerpolicy="no-referrer"`，三者缺一不可。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { SANDBOX_HEIGHT_MESSAGE, buildSandboxDoc } from '@/utils/pluginSandbox'

const props = defineProps<{
  html: string
  data?: unknown
  height?: number
}>()

/** 沙箱内容高度**真的变了**时通知父组件。审批卡靠它把按钮滚回视野。 */
const emit = defineEmits<{ resize: [height: number] }>()

/**
 * 沙箱高度的上限。沙箱里 `overflow-y:hidden`，高度必须罩得住内容，否则会**被裁**
 * 而不是滚动 —— 所以这个上限其实是「最多展示多高」，要给长 diff 留足空间，同时兜底
 * 插件乱报超大高度（1e9 那种）不会把页面撑爆。
 */
const MAX_SANDBOX_HEIGHT = 20000

const iframeRef = ref<HTMLIFrameElement | null>(null)
const frameHeight = ref(props.height ?? 120)

const srcdoc = computed(() => buildSandboxDoc(props.html, props.data))

function onMessage(event: MessageEvent) {
  // 必须校验来源：页面上可能有多个沙箱，也可能有其他来源的 postMessage
  if (event.source !== iframeRef.value?.contentWindow) return
  const payload = event.data
  if (payload && payload[SANDBOX_HEIGHT_MESSAGE] && typeof payload.height === 'number') {
    const next = Math.min(Math.max(payload.height, 40), MAX_SANDBOX_HEIGHT)
    // 只在真的变化时才冒事件：高度过渡会反复触发，别让父组件空跑
    if (next !== frameHeight.value) {
      frameHeight.value = next
      emit('resize', next)
    }
  }
}

onMounted(() => window.addEventListener('message', onMessage))
onUnmounted(() => window.removeEventListener('message', onMessage))
</script>

<template>
  <iframe
    ref="iframeRef"
    class="plugin-sandbox"
    :srcdoc="srcdoc"
    :style="{ height: `${frameHeight}px` }"
    sandbox="allow-scripts"
    referrerpolicy="no-referrer"
    loading="lazy"
  ></iframe>
</template>

<style scoped>
.plugin-sandbox {
  display: block;
  width: 100%;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: transparent;
  transition: height 0.15s ease-out;
}
</style>
