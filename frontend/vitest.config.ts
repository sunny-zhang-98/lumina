import { fileURLToPath, URL } from 'node:url'

import { defineConfig } from 'vitest/config'

/**
 * 独立于 `vite.config.ts`：那份配置挂着 vue / devtools 插件和 dev server 代理，
 * 都是跑单测用不上的东西。这里只需要 `@` 这个别名。
 *
 * `environment: 'node'` 是够的 —— 被测的都是纯函数，不碰 DOM。
 */
export default defineConfig({
  test: {
    environment: 'node',
    include: ['src/**/__tests__/**/*.test.ts'],
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
})
