# frontend

Vue 3 + Vite + TypeScript。本文件分两部分：**开发指南** 与 **前端设计规范**。

---

## 一、开发指南

### 环境

```sh
pnpm install
```

Node 要求：`^22.18.0 || >=24.12.0`

### 常用命令

```sh
pnpm dev        # 开发（热更新）
pnpm build      # 类型检查 + 构建
pnpm lint       # ESLint + oxlint
pnpm test       # vitest
```

### IDE

VS Code + [Vue (Official)](https://marketplace.visualstudio.com/items?itemName=Vue.volar)（关闭 Vetur）。
`.vue` 的类型检查由 `vue-tsc` 承担。

### 目录

```
src/
  assets/       全局样式（tokens.css / ui.css / experience.css）
  components/   通用组件（含 OceanBackdrop 全局海浪背景）
  composables/  组合式函数
  views/        页面（ChatView + experience/ 经验系统）
  router/       路由
  api/          后端接口封装
  utils/        工具函数
```

---

## 二、前端设计规范

> **已迁出**，规范正文见 [`doc/standards/frontend.md`](../doc/standards/frontend.md)。
> 本文只留速查摘要，两者冲突以 `doc/standards/frontend.md` 为准。

- 颜色 / 圆角 / 字体 / 阴影只用 `var(--ds-*)`，来源于 `src/assets/tokens.css`，禁止硬编码。
- 通用样式用 `ds-` 前缀类（`src/assets/ui.css`）；只有一个属性的样式直接内联。
- 弹窗一律 `ElDialog`；`el-select` 高度用 `size`、宽度用内联 `style="width: 100%"`。
- 有 WebSocket 就禁止轮询；`<style scoped>` 优先。
- 自检：`pnpm lint`、`pnpm type-check`、`pnpm test`。
