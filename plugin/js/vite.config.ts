import { defineConfig } from 'vite'
import dts from 'vite-plugin-dts'

/**
 * SDK 是**独立包**，所以这里自带一套构建配置 —— 主应用 `frontend/vite.config.ts`
 * 是应用配置（没有 `build.lib`），两边不能共用。
 *
 * 出 ESM + CJS 两份：浏览器和现代打包器走 ESM，Node 里 `require()` 的走 CJS。
 * 类型由 `vite-plugin-dts` 从源码生成并**打成一个** `.d.ts`
 * （`rollupTypes`），免得消费者在 `dist/` 里翻十几个文件。
 */
export default defineConfig({
  build: {
    lib: {
      entry: 'src/index.ts',
      name: 'AgentPluginSDK',
      formats: ['es', 'cjs'],
      fileName: (format) => (format === 'es' ? 'index.js' : 'index.cjs'),
    },
    // 与 tsconfig 的 target 对齐。SDK 里没有需要降级的语法。
    target: 'es2020',
    sourcemap: true,
    minify: false, // 这是个库，压缩交给使用方的打包器
    rollupOptions: {
      // 零运行时依赖 —— 不要往产物里塞任何东西
      external: [],
    },
  },
  plugins: [
    dts({
      include: ['src'],
      rollupTypes: true,
      tsconfigPath: './tsconfig.json',
    }),
  ],
})
