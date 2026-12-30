<script setup lang="ts">
import { ref } from 'vue'
import { RouterView } from 'vue-router'
import GlobalNav from '@/components/GlobalNav.vue'
import CommandHelp from '@/components/CommandHelp.vue'
import SopManagerDialog from '@/views/SopsView.vue'
import { useCommands, cmd, type Command } from '@/composables/useCommands'
import { useModal } from '@/composables/useModalScope'

const { register, available } = useCommands()

/** 全局快捷键面板（?）：纯展示浮层，占被动作用域。 */
const showHelp = ref(false)
const helpCommands = ref<Command[]>([])
useModal(showHelp, { id: 'help.close', desc: '关闭键位表' })

register(
  cmd('global.showHelp', ['?'], 'chat', '快捷键一览')(() => true, () => {
    // 先快照可用命令，再打开 —— 打开后面板自己占作用域，清单会变
    helpCommands.value = available.value
    showHelp.value = true
  }),
)


</script>

<template>
  <!-- 全局壳：左侧常驻导航 + 右侧内容区 -->
  <div class="app-shell">
    <GlobalNav />
    <div class="app-content">
      <!-- 对话页切走不销毁（KeepAlive）：来回跳 /sops、/instructions 不重连 WS、
           不重新拉工具和 SOP 列表、滚动位置和输入框内容都留着。
           名单只含 ChatView，别的页面照旧销毁。 -->
      <RouterView v-slot="{ Component }">
        <KeepAlive include="ChatView">
          <component :is="Component" />
        </KeepAlive>
      </RouterView>
    </div>
  </div>

  <CommandHelp v-model:visible="showHelp" :commands="helpCommands" />
  <SopManagerDialog />
</template>

<style>
@import '@/assets/tokens.css';
@import '@/assets/ui.css';
/* 候选浮层单独一份 —— 两个面板共用，不往 ui.css 里塞。 */
@import '@/assets/candidates.css';
/* element-overrides.css 在 main.ts 里紧跟 element-plus 样式之后加载 ——
   它必须排在 EL 之后才能覆盖 :root 下的 --el-color-primary。 */

* {
  margin: 0;
  padding: 0;
  box-sizing: border-box;
}

body {
  font-family: var(--ds-font-sans);
  background: var(--ds-bg, #0d1d2e);
  color: var(--ds-text, #c2d4e2);
}

/* ── 滚动条：深海配色 ── */
* {
  scrollbar-width: thin;
  scrollbar-color: var(--ds-surface-3) transparent;
}
*::-webkit-scrollbar {
  width: 10px;
  height: 10px;
}
*::-webkit-scrollbar-track {
  background: transparent;
}
*::-webkit-scrollbar-thumb {
  background: var(--ds-scrollbar);
  border-radius: var(--ds-r-full);
  border: 2px solid transparent;
  background-clip: padding-box;
}
*::-webkit-scrollbar-thumb:hover {
  background: var(--ds-scrollbar-hover);
  background-clip: padding-box;
}
*::-webkit-scrollbar-corner {
  background: transparent;
}

/* ── 全局壳：左侧导航固定，右侧内容滚动 ── */
.app-shell {
  position: relative;
  z-index: 1;
  display: flex;
  height: 100vh;
  overflow: hidden;
}
.app-content {
  flex: 1;
  min-width: 0;
  height: 100vh;
  overflow: auto;
}
</style>
