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
    components/  可复用积木 + 各状态机 reducer
```

---

## 3. 核心机制：story

**一切都是 story。** 一个场景 = 一条 `makeStory(init, reduce, steps)`。

- `steps` 是时刻表：`{dur, action?, target?, note?, delay?, hold?, interlude?, sfx?}`
- 帧由 `dur` 累加得出，**不手写绝对帧**。`makeStory` 自动在每步后加停顿（`hold ?? min(HOLD_FRAMES, dur)`）
- `story.state(frame)` 只认 action；`story.note(frame)` 字幕；`story.noteStart(frame)` 字幕换字帧；`story.cursor()` 鼠标脚本
- 画面 = f(frame)，同一个 frame 永远同一帧。**不能有 useState / useEffect 计时器**——Remotion 抽帧渲染不是实时播放

### 写 step
`makeStory` 只认 `Step` 结构，没有 `beat / pause / now` 这类简写（曾写在文档里，代码里不存在）：

```ts
{dur, action?, target?, dragTo?, note?, delay?, hold?, cursorHold?, interlude?, sfx?}
```

- `dur` 必写；`action` 不给就只是推进时间 + 换字幕
- 每步之后自动加停顿 `hold ?? min(HOLD_FRAMES, dur)`，想贴边就写 `hold: 0`
- 带 `target` 的步骤 action 自动延后 `CLICK_SETTLE`，可用 `delay` 覆盖

### 加一步
往 `STORY` 的 steps 数组**末尾追加**，不用回头改帧。鼠标路径由 `target` 自动算。

### 派生时间点
```ts
const T_NAV = stepAt('nav');   // 找第一个该 type 的 action 在第几帧
```
找不到返回 `Infinity`，插值永远为 0，不会炸。
（注：`story.ts` 目前没有导出 `stepAt`，场景里是自己扫 `story.steps` / `story.starts`。）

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
字卡靠 `cardOp` 淡入淡出，**不写 `interlude: true` 就永远 opacity=0** —— 画面会直接空一段。
（`interlude: true` 还会让 `sfxTrack` 自动配 `cut` 音，脚本里想安静就显式 `sfx: null`。）
`cardOp` 的写法照 `SopDemo.tsx` 抄：`interpolate(local, [0,12],[0,1])` + 尾部 `[dur-12,dur]` 反向。
字幕同时传 `fade={1 - cardOp}`，别和字卡两行字叠一起。

### 点击必须延时
`CLICK_SETTLE = 54` 帧。带 `target` 的 step，action 延后这么多帧才生效（光标走过去按下）。
否则按钮在鼠标到达前就没了，`targetCenter` 返回 null，光标僵住。

### 字幕
统一 `<SceneCaption story={S} frame={frame} />`，**别自己算 `capIn`**。
必须按 `noteStart`（字幕换字那一帧）算淡入，按 step 起点算会闪（`dur:0` 的 step 让起点每帧跳）。
按需 `inline` 占位，幕间字卡传 `fade={1 - cardOp}`。

字幕带高 `CAPTION_BAND = 160`。`ContextCompare` 用 `captionReserve` 把内容盒缩到 `canvasH - 160`，
让内容让出底部，别让字幕压在输入框上（**镜头 `camY` 也按 `boxH` 算**，不然偏半个字幕带）。

### 音效
`<StorySfx story={S} />` 一行接全章，帧位从 step 自动推导，和 action 同源。
- 音量在 `sfx.ts` 的 `SFX_VOLUME`，**别在场景里手写**
- 当前是「无配音」档（0.45~1）。有配音后整体乘 0.6~0.7
- 音量已接近上限，再响要改波形振幅（`make()` 里的系数），不是音量系数
- 显式覆盖：`step.sfx = 'send'`；明确不要：`step.sfx = null`
- 自动规则：`markTurn` 按 mark 分 keep/exclude/summarize；`render` 按 on 分 toggleOn/toggleOff；`interlude` → cut；有 target 无映射 → click

---

## 6. 章节表

`timeline.ts` 的 `CHAPTERS`——`frames` / `seconds` 是**手写硬编码**。

> 踩过的坑：`frames: SOME_STORY.frames` 会让 Remotion 拿到 NaN（场景模块求值时导出还没初始化）。

10 章：OpeningTitle / OpeningDemo / ModeFlowDemo / ToolSdkDemo / LuaPackDemo / VSCodeDemo / SopDemo / ExperienceDemo / CompareDemo / OutroDemo。
全片 19880 帧（662.7 秒，约 11 分钟）。
**除了最近新增的两章（OpeningTitle 840 / CompareDemo 1260 已按 story 累加核对），其余帧数仍是手算，从未在真实渲染中核对过。**

未接入 story 的场景：`TravelDemo`、`ToolMorphDemo`、`ToolMorphReal`、`CurveLab`、`StackDemo`（手写帧，所以没有自动音效）。

---

## 7. 踩过的坑（别重复）

1. **字幕闪** —— 按 step 起点算淡入 → 改成 `noteStart`
2. **弹窗整层透明** —— `FlowModal` 依赖外层注入 `ctxVars`，挂在别处就没了 → 组件自己带
3. **满屏白卡片边界消失** —— `COLOR.bg` 太近 `bgSoft` → 底色要明显暗于卡片
4. **浅底遮罩压不住** —— `mask` 0.42 → 0.62
5. **`LogoMark` 在浅底变黑球** —— 去掉 `invert + hue-rotate`；`mixBlendMode: screen` 浅底失效
6. **`ClickCursor` 在浅底看不见** —— 改深填充 + 浅描边
7. **写入带 U+FFFD 乱码** —— 写文件后检查
8. **相对路径层级写错** —— `components/` 里引用上层用 `../`
9. **幕间字卡漏写 `interlude: true`** —— `cardOp` 恒 0，开头直接空 5 秒（OpeningTitle 踩过）
10. **`timeline.ts` 的 `frames` 与 story 实际累加值不一致** —— 章节尾巴被截断 / 多留空白。
    改 `dur` 或加 step 后，按 `Σ dur + min(30, dur)` 重算一遍，别只改 `seconds`

---

## 8. 待办 / 未完成

- [ ] **`tsc` 之前长期没跑**，现在改完必须跑
- [ ] 帧数手算，从未渲染核对（OpeningTitle / CompareDemo 两章已按 story 核对，其余未动）
- [ ] 4 处幕间卡没做（`限制，是为了给自由` / `流，可以更丰富` / `一切工具，都值得再包一层`）
- [ ] 质量分析与沉淀流程（DESIGN 41–42）
- [ ] **配音**：`timeline.ts` 的 `audio` 字段全空，`Main.tsx` 里 `<Audio>` 分支没走过
  - 方案：离线 TTS 合成 → 存 `public/audio/` → 按 `noteStart` 贴帧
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
