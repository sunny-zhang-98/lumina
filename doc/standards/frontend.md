# 前端规范

> 适用于 `frontend/src/`。开发环境、常用命令、目录见 [frontend/README.md](../../frontend/README.md)。

主题：**深海**——深海蓝为底，晴朗透亮的层次，多巴胺亮色作克制点缀。

---

## 1. 唯一真相源：Design Tokens

所有颜色 / 圆角 / 字体 / 阴影 / 发光，**只允许**在 `src/assets/tokens.css` 里定义，
其他地方一律用 `var(--ds-*)` 引用。

**禁止**在组件里写死颜色值（`#xxx` / `rgba()`）、圆角像素、字体名。

```css
/* ✗ 禁止 */
.btn-save { background: #53C4EE; border-radius: 6px; }

/* ✓ 正确 */
.btn-save { background: var(--ds-primary); border-radius: var(--ds-r-md); }
```

### 色彩体系

| Token | 用途 |
|---|---|
| `--ds-bg` | 页面底色（深海蓝） |
| `--ds-surface` / `-2` / `-3` | 层级面（海底 → 水面，逐级抬升） |
| `--ds-panel` / `--ds-panel-strong` | 半透明面板（让海浪透出）+ `--ds-glass-blur` |
| `--ds-border` / `--ds-border-strong` | 描边（半透明，弱对比） |
| `--ds-text-strong` / `--ds-text` / `--ds-text-soft` / `--ds-text-dim` | 文字四级灰阶 |
| `--ds-primary` / `-hover` / `-ink` | 主色（海面天光）+ 主色上的文字色 |
| `--ds-coral` | 情感锚点（唯一的多巴胺暖色，克制使用） |
| `--ds-success` / `--ds-warning` / `--ds-danger` / `--ds-accent` | 状态色 |
| `--ds-*-bg` | 状态色半透明底（浅色块背景） |
| `--ds-focus-ring` / `--ds-primary-glow*` | 焦点环 / 发光 |

### 圆角分档（三档）

| Token | 值 | 用于 |
|---|---|---|
| `--ds-r-sm` | 5px | 小控件、标签、chip |
| `--ds-r-md` | 9px | 按钮、输入框、卡片 |
| `--ds-r-lg` | 13px | 弹窗、大卡片 |

### 阴影 / 字体

`--ds-shadow-sm/md/lg`（多层细腻）、`--ds-shadow-inset*`（输入框内凹）；
字体只用 `--ds-font-sans`（正文）与 `--ds-font-mono`（等宽/代码）。

---

## 2. 组件样式：`src/assets/ui.css`

通用组件一律用 `ds-` 前缀的类，**不依赖**任何组件内部选择器。

| 组件 | 类名 |
|---|---|
| 按钮 | `.ds-btn` + `.ds-btn--primary/ghost/danger/success/warning/accent/solid-danger` + `.ds-btn--sm/xs/lg` |
| 卡片 | `.ds-card` + `.ds-card__title` / `.ds-card__desc` |
| 输入框 | `.ds-input` / `.ds-textarea` |
| 标签 | `.ds-tag` + `.ds-tag--coral/success/warn/info` |
| 徽章 | `.ds-badge` + `.ds-badge--solid/dot` |
| 开关 | `.ds-switch` + `.ds-switch__track` / `.ds-switch__label` |
| 模态框 | `.ds-modal` + `.ds-modal__head/body/foot`，配 `.ds-overlay` 遮罩 |

```html
<button class="ds-btn ds-btn--primary ds-btn--sm">保存</button>
<input class="ds-input" placeholder="...">
<span class="ds-tag ds-tag--coral">方向</span>
```

### 按钮规范

- **语义色**：主操作=主色（蓝）；次要=描边；危险=红；成功=绿；警告=黄；强调=紫。
  不要凭喜好选色，按语义。
- **尺寸三档**：`sm` / 默认(md) / `lg`。同一排元素用同一档，保持等高。
- 圆角统一 `--ds-r-md`，不要有大有小。

> 历史遗留的 `.btn` / `.btn-primary` 等类名在 `ui.css` 末尾做了**别名映射**，
> 指向 `ds-btn` 的同一套样式。新代码请直接用 `ds-` 前缀。

---

## 3. 全局海浪背景：`OceanBackdrop.vue`

深海主题的基底，**只在 `App.vue` 挂一次**，铺在所有页面最底层：

```vue
<OceanBackdrop />
<RouterView />
```

结构：海平面（圆滑正弦波）+ 4 层水下波纹，每层波纹上铺一层随机涌动的文字
（JS `requestAnimationFrame` 驱动，越深的层越淡越慢）。海平面高度由
CSS 变量 `--ds-sea-level` 控制（默认 `22%`）。

页面若要有"海浪透出来"的效果，容器背景用 `var(--ds-panel)` + `var(--ds-glass-blur)`，
**不要**用不透明实色盖住。

---

## 4. Element Plus 用法

### 弹窗一律 `ElDialog`

- 外壳（遮罩、圆角、阴影、header/footer 边距、层级、Esc、焦点锁定）全部由 EP 负责，
  **不要**再写 `.modal-overlay` / `.modal-mask` / `.btn-close`，也不要设 `z-index`。
- 组件里只写内容排版（列表、表单、卡片），不写 `:deep(.el-dialog__*)` 去改外壳边距。
- 窄屏宽度用 `width="560px"` 这类属性，不靠 CSS 覆盖。
- 防误关丢表单：`:close-on-click-modal="false"`。

```ts
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
```

### `el-select` / `el-input` 等

- 高度用 `size`（`small` / `default` / `large`）对齐，不要用 CSS 覆盖 `height`。
- 宽度用 `style="width: 100%"` 内联，别为单个属性另开一个 CSS 类。

---

## 5. 样式写法约定

- `<style scoped>` 优先；全局样式只放 `assets/` 下。
- 组件内不重复定义已有 token / `ds-` 组件样式。
- **只有一个属性的样式直接内联**（如 `style="width: 100%"`），不要为它开一个类。
- 动画遵循 `prefers-reduced-motion`。
- 滚动条样式在 `App.vue` 全局统一（深海配色）。

---

## 6. 状态与 WebSocket

- **有 WebSocket 就禁止轮询**：后端已有广播的状态变化，前端一律监听事件，
  不许写 `setInterval` / `setTimeout` 循环反复拉接口。
- `agentSocket` 是 `ChatView` 的局部实例；别的页面 / 组件要收帧走 `api/bus.ts`（mitt）。
  mitt 三条：handler 必须具名；用 `onScopeDispose` 退订，不用 `onUnmounted`；
  `event` / `pong` / `error` 帧不进 bus。

---

## 7. 目录分层

```
src/
  assets/       全局样式（tokens.css / ui.css / experience.css）
  components/   通用组件（含 OceanBackdrop 全局海浪背景）
  composables/  组合式函数
  views/        页面
  stores/       全局状态
  router/       路由
  api/          后端接口封装（只做请求，不写业务逻辑）
  utils/        工具函数
```

---

## 8. 自检

```sh
cd frontend
pnpm lint        # ESLint + oxlint
pnpm type-check  # vue-tsc
pnpm test        # vitest
```
