import { fileURLToPath, URL } from 'node:url'
import { readdir, rm } from 'node:fs/promises'
import { join } from 'node:path'

import { defineConfig, type Plugin } from 'vite'
import vue from '@vitejs/plugin-vue'
import vueJsx from '@vitejs/plugin-vue-jsx'
import vueDevTools from 'vite-plugin-vue-devtools'
import Components from 'unplugin-vue-components/vite'
import { ElementPlusResolver } from 'unplugin-vue-components/resolvers'
import { compression } from 'vite-plugin-compression2'

/**
 * 产物里凡是生成了 `.gz` 的原始文件一律删掉。
 *
 * 后端 `rust-embed` 会把 `frontend/dist` 整个嵌进二进制，原文件 + .gz 两份
 * 会白占一倍体积。删掉原文件后，handler 只取 `.gz` 并按 Content-Encoding
 * 下发，浏览器透明解压图片/字体没有 `.gz`，不会被删，原样内嵌。
 *
 * 放在 `closeBundle`：此时 compression 插件已写完所有 `.gz`。
 */
function dropOriginalsWithGz(): Plugin {
  return {
    name: 'lumina:drop-originals-with-gz',
    apply: 'build',
    enforce: 'post',
    async closeBundle() {
      const dist = join(__dirname, 'dist')

      const walk = async (dir: string): Promise<string[]> => {
        const entries = await readdir(dir, { withFileTypes: true })
        const nested = await Promise.all(
          entries.map((e) => {
            const p = join(dir, e.name)
            return e.isDirectory() ? walk(p) : Promise.resolve([p])
          }),
        )
        return nested.flat()
      }

      const all = await walk(dist)
      const originals = all.filter((f) => f.endsWith('.gz')).map((f) => f.slice(0, -3))
      const existing = new Set(all)

      let removed = 0
      for (const original of originals) {
        if (existing.has(original)) {
          await rm(original)
          removed++
        }
      }
      console.log(`[lumina] 删除 ${removed} 个已被 .gz 取代的原始产物`)
    },
  }
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [
    vue(),
    vueJsx(),
    vueDevTools(),
    // Element Plus 按需引入：模板里写 <el-transfer> 自动按需带入 + 样式
    Components({ resolvers: [ElementPlusResolver()] }),
    // 预压缩：产物旁生成 .gz，后端只内嵌 .gz 并按 Content-Encoding 下发。
    // 只压文本类资源；图片/字体本就压过，再压反而更大。
    compression({
      // 只生成 gzip：后端 handler 只认 `.gz`，brotli 副本没人用、纯占体积
      algorithms: ['gzip'],
      include: [/\.(js|css|html|svg|json)$/i],
      deleteOriginalAssets: false,
    }),
    // 必须排在 compression 之后（compress 最后才写 .gz）
    dropOriginalsWithGz(),
  ],
  server: {
    host: '0.0.0.0',
    // 允许任意 Host 访问（反代 / 内网 IP / 隧道域名都不被拦）
    allowedHosts: true,
    proxy: {
      '/api': {
        // 后端地址。默认连开发端口 2666；要连别的用 `--` 的 env 覆盖：
        //   VITE_API_TARGET=http://127.0.0.1:2663 pnpm dev
        target: process.env.VITE_API_TARGET ?? 'http://127.0.0.1:2666',
        // `/api/ws` 也在 /api 下，但它是 WebSocket 升级请求 —— 不打开 ws
        // 就只会走普通 HTTP 代理，握手必然失败（浏览器报 closed before
        // the connection is established），前端一个帧都收不到。
        ws: true,
      },
    },
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
})
