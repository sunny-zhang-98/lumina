import { defineConfig } from 'vite'

/**
 * 单文件 IIFE 构建 —— 给**没有打包器**的宿主用（油猴脚本 @require、<script> 标签等）。
 *
 * 产出的 `dist/index.global.js` 会挂一个全局变量 `LuminaPlugin`，
 * 浏览器里直接用 `LuminaPlugin.definePlugin(...)`，不需要 import / bundler。
 *
 * 和主构建（vite.config.ts，出 ESM + CJS）互不干扰：各自独立的 config。
 */
export default defineConfig({
  build: {
    lib: {
      entry: 'src/index.ts',
      name: 'LuminaPlugin',
      formats: ['iife'],
      fileName: () => 'index.global.js',
    },
    // browser 里原生 WebSocket 是老 API，ES2020 足够。
    target: 'es2020',
    sourcemap: false,
    // 单文件版是给浏览器直接请求的，压一下省流量。
    minify: true,
    // 清空会删掉主构建的产物 —— 必须用独立 outDir
    emptyOutDir: false,
    outDir: 'dist',
    rollupOptions: {
      external: [],
    },
  },
})
