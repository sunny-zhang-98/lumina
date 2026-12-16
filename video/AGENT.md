# AGENT.md — lumina-video 项目说明

Remotion 代码动画项目：Lumina 功能讲解视频。1920×1080 / 30fps / h264。
本文件给接手的人（或 AI）看的：项目结构、必须遵守的规矩、常见改动的落点。

---

## 1. 命令

```bash
npm run studio      # 浏览器实时预览（调试首选）
npm run render      # 出主片 out/main.mp4
npm run typecheck   # tsc --noEmit，改完必须跑，exit 0 才算完
npx remotion still Main out/x.png --frame=1200   # 渲染单帧看图
```

改完代码**必须跑 `tsc --noEmit`**。这个项目长期没有渲染验证，类型检查是唯一兜底。

---

## 2. 目录结构

```
video/
  DESIGN.md      原始分镜（口语文案，需求源头）
  STORYBOARD.md  分镜 → 画面 → 代码行 对照表
  WORKLOG.md     做过什么 + 踩过的坑（规矩都在这）
  public/
    audio/       配音（目前全空）
    fonts/       中文字体，必须本地放
    shots/       真实 UI 截图
  scripts/
    gen-logo.mjs 生成 public/logo.png
  src/
    index.ts     入口 registerRoot
    Root.tsx     注册 Main + 每个章节各自一个 Composition
    Main.tsx     主片：按 timeline 拼 Sequence，挂章节音频
    timeline.ts  章节表：id / title / audio / seconds / frames / props
    theme.ts     颜色、字号、间距、缓动 —— 唯一来源
    fonts.ts     字体加载
    timing.ts    FPS / HOLD_FRAMES / CLICK_SETTLE / toFlow / retime
    story.ts     makeStory —— 全片唯一的时间轴机制
    sfx.ts       代码合成音效（data URI）
    sfxTrack.ts  story → 音效时刻表（自动推导）
    scenes/      每章一个组件 + index.ts 注册表
      PreviewSop.tsx        预览 1/5 · SOP 流（React Flow 画的流程图）
      PreviewPolicy.tsx     预览 2/5 · 工具放行策略化（两页翻）
      PreviewRegistry.tsx   预览 3/5 · 反向工具注册（MCP vs Lumina 对照）
      PreviewWrap.tsx       预览 4/5 · 内置工具包装（命令行 → Lua 工具）
      PreviewContext.tsx    预览 5/5 · 手动上下文管理（删/简写/保留）
    components/  可复用积木 + 各状态机 reducer
      PreviewShell.tsx      5 个预览场景共用的版式（顶部一行标题 + 铺满区）
```

---

## 3. 核心机制：story

**一切都是 story。** 一个场景 = 一条 `makeStory(init, reduce, defs, steps)`。

- `steps` 是时刻表：一步 = 一个动作 + `frames`（内置还有 `pause` / `card` / `camera` / `click`）
- 帧由 `frames` 累加得出，**不手写绝对帧**；不自动加停顿，要停就写 `pause`
- **生效帧 = 步首**（`state()` 在这一步起点 reduce），没有 delay
- `story.state(frame)` 只认 action；`story.at(id)` 查一步的起止；`story.progressOf(frame, id)` 给组件 0..1 进度
- 画面 = f(frame)，同一个 frame 永远同一帧。**不能有 useState / useEffect 计时器**——Remotion 抽帧渲染不是实时播放

### 写 step

```ts
{id?, frames, type, ...动作自己的字段}     // 动作
pause(frames, {id?})                        // 内置：纯停顿
card(text, frames, {id?, big?})             // 内置：幕间字卡
camera(move, frames, {id?})                 // 内置：镜头
click(target, {id?, dragTo?, hoverClass?, pressClass?})  // 内置：纯鼠标点击
```

- `frames` 就是这一步多长；不写 `frames` 又没登记就抛错
- `click` 的 frames 由 `click()` 按段表算好写进去（带 `dragTo` 用拖动段表）
- 鼠标点谁写在这些内置步骤上；普通动作不再带 `target`

### 加一步
往 `STORY` 的 steps 数组**末尾追加**，不用回头改帧。

### 派生时间点
```ts
const t = STORY.at('push1');            // {from, dur, to}
const p = STORY.progressOf(frame, 'push1');  // 0..1，钳好在范围内
```
`at` 找不到 id 直接抛错，不静默。

---

## 4. 状态机（`components/*Actions.ts`）

state 是纯数据 + 时间戳。`reduce(s, action, at)` 是唯一改法。

**时间戳字段是动画的来源。** action 生效那一帧写进去，渲染层用 `frame - 该帧` 除出进度：

| 字段 | 含义 | 驱动 |
|---|---|---|
| `markAt[id]` | 标记生效帧 | 排除淡出 |
| `scrollAt` | 滚动起始帧 | 滚动滑过去 |
| `nodeAt[id]` | 节点成为当前的帧 | 链路逐格亮 |
| `policyAt` | 弹窗打开帧 | 流水线基准 |
| `modalPanAt` | 弹窗起滑帧 | 横向滑动 |

**裸布尔值没有动画。** 想滑进来就得知道「从哪一帧开始」，必须补伴生时间戳（如 `nav: boolean` 缺 `navAt`）。

现有状态机：`contextActions` / `flowActions` / `modeActions` / `policyState` / `editorActions` / `shellActions` / `toolSdkActions` / `luaPackActions` / `vscodeActions` / `bridgeActions` / `contextStackActions`。

---

## 5. 渲染层约定

### 颜色
**只从 `theme.ts` 出。** 组件和 CSS 里不许写裸色值。CSS 侧走 `ctxVars` 注入的 `--ctx-*` 变量。
需要新颜色就在 `theme.ts` 加语义名。

### 字号缩放
用 `zoom`（走布局管线，文字重新绘制），**不用 `transform: scale`**（先栅格化再放大，字发虚）。
唯一例外：镜头推近/拉远是镜头语言（`ContextCompare` 的 `focus` / `focusZoom`）。

### 文字动画
只留 `opacity` + 整像素 `translateY`。**不加 scale / blur** —— 小数位移和缩放会让中文亚像素重采样，一跳一跳。

### 幕间字卡
字卡是一步 `card('文案', 96, {id: 'card1'})`，时长就是这一步的 frames。
`cardOp` 用 `story.now(frame)` 的 `d` / `dur` 算：头 12 帧淡入、尾 12 帧淡出。
`sfxTrack` 会自动给 card 配 `cut` 音；想安静就显式 `sfx: null`。

### 点击 = 独立的一步
`click('u2-exclude', {id: '...', hoverClass: 'ctx-chip--hover', pressClass: 'ctx-chip--pressed'})`

- 时长由 `clickSpans()` 算好写进 frames，不写 `frames`
- 按钮要有 `data-click="u2-exclude"`
- 高亮类名由 `ClickCursor` 自己加 / 摘，别的组件不用管
- 点击是独立一步：走完（按下那一刻）才轮到下一步的动作生效

### 音效
`<StorySfx story={S} defs={DEFS} />` 一行接全章，帧位从 step 自动推导，和 action 同源。
- 音量在 `sfx.ts` 的 `SFX_VOLUME`，**别在场景里手写**
- 当前是「无配音」档（0.45~1）。有配音后整体乘 0.6~0.7
- 音量已接近上限，再响要改波形振幅（`make()` 里的系数），不是音量系数
- 显式覆盖：`step.sfx = 'send'`；明确不要：`step.sfx = null`
- 自动规则：`markTurn` 按 mark 分 keep/exclude/summarize；`render` 按 on 分 toggleOn/toggleOff；`card` → cut；`click` → click

---

## 6. 章节表

`timeline.ts` 的 `CHAPTERS` 每章只写 `seconds`；帧数由 `chapterFrames()` 从各章导出的 `*_FRAMES`（= `STORY.frames`）取。
`frames` 字段已不再手写 —— 章节时长跟 story 自动对齐。

片头之后是 5 个「快速预览」场景（各 150 帧，一屏讲一件事，先告诉观众这玩意儿跟他有啥关系）：

| 场景 | 内容 |
|---|---|
| `PreviewSop` | SOP 流：主链推进 + 三个用户节点各自展开分支（用 React Flow 画） |
| `PreviewPolicy` | 工具放行策略化：按目录限「一次最多改几行」，两页翻 |
| `PreviewRegistry` | 反向工具注册：MCP（Agent 去连）vs Lumina（前端标签页注册过来） |
| `PreviewWrap` | 内置工具包装：一串命令包成一个 Lua 工具，一次放行 |
| `PreviewContext` | 手动上下文管理：删 / 简写 / 保留，逐条标记 |

其余章节：OpeningTitle / OpeningDemo / ModeFlowDemo / ToolSdkDemo / LuaPackDemo / VSCodeDemo / SopDemo / CompareDemo / OutroDemo。

**预览场景共用 `components/PreviewShell.tsx`**：标题轻放顶部，其余铺满。**没有卡片外壳**。


---

## 7. 踩过的坑（别重复）

1. **弹窗整层透明** —— `FlowModal` 依赖外层注入 `ctxVars`，挂在别处就没了 → 组件自己带
2. **满屏白卡片边界消失** —— `COLOR.bg` 太近 `bgSoft` → 底色要明显暗于卡片
3. **浅底遮罩压不住** —— `mask` 0.42 → 0.62
4. **`LogoMark` 在浅底变黑球** —— 去掉 `invert + hue-rotate`；`mixBlendMode: screen` 浅底失效
5. **`ClickCursor` 在浅底看不见** —— 改深填充 + 浅描边
6. **写入带 U+FFFD 乱码** —— 写文件后检查
7. **相对路径层级写错** —— `components/` 里引用上层用 `../`
8. **幕间字卡没写成 `card(...)`** —— `cardOp` 恒 0，画面会空一段

---

## 8. 待办 / 未完成

- [ ] **`tsc` 之前长期没跑**，现在改完必须跑
- [ ] 章节帧数已自动取 story，仍未渲染核对
- [ ] 4 处幕间卡没做（`限制，是为了给自由` / `流，可以更丰富` / `一切工具，都值得再包一层`）
- [ ] 质量分析与沉淀流程（DESIGN 41–42）
- [ ] **配音**：`timeline.ts` 的 `audio` 字段全空，`Main.tsx` 里 `<Audio>` 分支没走过
  - 方案：离线 TTS 合成 → 存 `public/audio/` → 按 step 起点贴帧
  - 不建议 Remotion 渲染时调 TTS（不稳定 + 慢）
- [ ] 导航面板进场无动画（`nav: boolean` 缺 `navAt` 时间戳）
- [ ] 小项：弹窗「当前节点」高亮、工具卡「已确认」→「已执行」、孤儿文件清理

---

## 9. 改动规矩

- 改完跑 `tsc --noEmit`
- 颜色只从 `theme.ts`
- 不手写绝对帧，走 story
- 加动画先想「有没有时间戳字段」
- 文件头注释写清楚为什么这么写（这个项目靠注释传知识）
