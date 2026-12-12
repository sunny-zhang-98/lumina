# 讲解视频设计文档

> Lumina 功能讲解视频的设计与实现说明。
> 面向：要改这个视频的人。
> 技术栈：Remotion 4 + React 18 + TypeScript。
> 视频规格：1920×1080 / 30fps / H.264。

---

## 0. 一句话

**每个镜头只用一个主视觉装置，用「变化」说事，不用文字说事。**

文字只出现在必须读的标签上（工具名、节点名、裁决结果），解释由画面承担。

---

## 1. 全片结构

13 个镜头，约 139 秒。章节表在 `src/timeline.ts`，改时长只改那里。

| # | Composition | 标题 | 装置 | 说的功能 |
|---|---|---|---|---|
| 01 | `Intro` | 开场 · 手动挡 | 三条线汇聚成 Lumina 再散开 | 定位：手动挡 Agent |
| 02 | `Context` | 上下文手控 | 真实消息列表 + 窗口框 | 逐条消息 删除/简化/压缩/保持 |
| 03 | `SceneAbility` | 场景 · 能力 · 引导 | 三同心环雷达 | 换场景，能力与引导一起换 |
| 04 | `ScenarioCompare` | 场景对比 | 上下对照 | 一条指令塞四件事 vs 三个指令节点串流 |
| 05 | `SopFlow` | SOP 六节点 | 横向节点图 | 六类节点 + 停住等人 + 无环校验 |
| 06 | `ModeTool` | 模式与人类导航 | 一排开关 + 分叉路 | 模式=一组开关；决策由人做 |
| 07 | `ToolFive` | 工具五段注册 | 块裂五段 | preview/params_html/params_text/result_html/approval_mode |
| 08 | `ReverseMcp` | 反向注册与状态 | 箭头翻转 + WS 波浪线 | 插件主动注册；工具 vs 状态 |
| 09 | `PolicyChain` | 策略链 | 流水线阀门 | whitelist 短路放行 / danger 默认生效 |
| 10 | `ApprovalPersist` | 审批与持久化 | 时间轴 + 断电 | 审批不超时；DB 是唯一状态源；预览不盲写 |
| 11 | `LuaMacro` | Lua 工具宏 | 吸管收成胶囊 | 参数 6→1，确认 3→0 |
| 12 | `Growth` | 个人成长 | DAG + 结论回灌 | 灵感/资本/目标/结论 |
| 13 | `Ending` | 收尾 | 三条线再汇聚 | 让人进化，而不是 Agent |

---

## 2. 视觉设计原则

### 2.1 每条原则

| 原则 | 说明 | 反例 |
|---|---|---|
| **一镜一装置** | 一个镜头只有一个主视觉隐喻，其余元素为它服务 | 一屏塞四个卡片并列介绍 |
| **画变化，不画状态** | 必须有「改前 → 改后」的形变 | 静态图 + 一段说明文字 |
| **画真实的东西** | 消息就是气泡，工具就是卡片，策略就是阀门 | 用抽象几何图形比喻功能 |
| **文字最少化** | 只写必须读的标签：工具名、节点名、裁决结果 | 整句话打在屏幕上 |
| **母题贯穿** | 三条线（人类决策/精细控制/思维引导）在 01 出现，13 收尾呼应 | 每镜各用各的配色体系 |

### 2.2 配色

全部在 `src/theme.ts` 的 `COLOR`，改一处全片生效。

| 角色 | 色值 | 用途 |
|---|---|---|
| `bg` | `#0B0D12` | 背景 |
| `text` | `#E8EAF0` | 主文字 |
| `textDim` | `#8A93A6` | 次要文字 |
| `textFaint` | `#5A6376` | 提示文字 |
| `accent` | `#5B9DFF` | 蓝 · 主要强调、工具、指令 |
| `accentWarm` | `#FFB35B` | 橙 · 用户、人、停下 |
| `accentGreen` | `#3ECF8E` | 绿 · 通过、安全、引导 |
| `accentRed` | `#FF6B6B` | 红 · 拒绝、危险、删除 |
| `accentPurple` | `#B47BFF` | 紫 · 模式切换、Lua、结论 |

**语义固定**：同一个颜色在全片表达同一件事。橙永远是「人」，绿永远是「通过/安全」，红永远是「拒绝/危险」。

### 2.3 字号

在 `src/theme.ts` 的 `SIZE`。1920×1080 下比网页大一档。

| 档 | 值 | 用途 |
|---|---|---|
| `h1` | 104 | 开场主字 |
| `h2` | 72 | 镜头主标题 |
| `h3` | 52 | 副标题 |
| `body` | 36 | 主要说明 |
| `text` | 26 | 正文、气泡、卡片正文 |
| `small` | 22 | 次要说明 |
| `tiny` | 18 | 标签、meta 行 |

---

## 3. 工程结构

```
video/
├── package.json
├── tsconfig.json
├── remotion.config.ts       # h264 / crf18 / yuv420p
├── public/
│   ├── audio/               # TTS 配音，按章节命名
│   ├── fonts/               # 中文字体（必须本地放）
│   └── shots/               # 真实 UI 截图（可选）
└── src/
    ├── index.ts             # registerRoot
    ├── Root.tsx             # 注册 Main + 13 个章节 Composition
    ├── Main.tsx             # 主片，按 timeline 拼 Sequence + 挂音频
    ├── timeline.ts          # 章节表：id / 标题 / 音频 / 秒数
    ├── theme.ts             # 颜色 / 字号 / 间距 / 缓动 唯一来源
    ├── fonts.ts             # 字体加载（原生 FontFace，不依赖 @remotion/fonts）
    ├── components/
    │   ├── kit.tsx          # 视觉原语：Bubble / ToolChip / Switch / CmdBlock / SceneTitle / Punch
    │   ├── FadeIn.tsx       # 淡入 + 上移
    │   ├── FlowEdge.tsx     # SVG 连线，pathLength 描线
    │   ├── NodeCard.tsx     # SOP 节点卡
    │   ├── Shot.tsx         # 截图 + 缓动
    │   └── Scene.tsx        # 通用全屏容器
    └── scenes/              # 13 个镜头，与上表一一对应
        ├── index.ts         # id → 组件 的唯一映射
        ├── Intro.tsx
        ├── Context.tsx
        ├── SceneAbility.tsx
        ├── ScenarioCompare.tsx
        ├── SopFlow.tsx
        ├── ModeTool.tsx
        ├── ToolFive.tsx
        ├── ReverseMcp.tsx
        ├── PolicyChain.tsx
        ├── ApprovalPersist.tsx
        ├── LuaMacro.tsx
        ├── Growth.tsx
        └── Ending.tsx
```

### 3.1 三处单一来源

| 想改什么 | 改哪 |
|---|---|
| 颜色、字号、缓动 | `src/theme.ts` |
| 镜头时长、顺序、配音 | `src/timeline.ts` |
| 镜头 id 与组件的对应 | `src/scenes/index.ts` |

`Root.tsx` 和 `Main.tsx` 都从 `scenes/index.ts` 取组件，不各自维护映射表。

---

## 4. 每个镜头的设计

### 01 Intro（12s）

**装置**：三条线从左侧入场 → 收向中心 → Lumina 主字浮现 → 定语逐字打出 → 主句上移 → 原话两行 → 三条短杠 → 落版。

| 帧 | 内容 |
|---|---|
| 0–30 | 三条线入场 |
| 36–64 | 收向中心消失 |
| 64–90 | `Lumina` 淡入去模糊 |
| 92–134 | 定语打字机：`你唯一需要的那个 Agent` |
| 140–166 | 主句区上移 |
| 170–206 | `当我们不把 AI 当 AGI，`（AGI 标红） |
| 212–250 | `才发现 —— 退一步，海阔天空`（后半句绿） |
| 254–284 | 三条短杠，呼应开头 |
| 292–326 | 落版：`手动挡 Agent` / `下面，请欣赏` |

**注意**：原话必须分两行出现，中间留停顿。打包成一句会失去节奏。

### 02 Context（13s）

**装置**：左侧真实消息列表（9 张卡片），右侧窗口框 + 计数 + 图例。

**消息卡片结构**：`meta 行（you · 第 N 轮 / assistant · tool_use xxx）` + `多行正文` + `左侧角色色条`。
用户消息靠左色条是橙，assistant 是蓝。tool_use 消息额外挂一个 `tool` 徽标。

**核心动效**：

| 时间 | 动作 |
|---|---|
| 150 | 卡片 1 标「删除」→ 左移淡出 + 删除线 |
| 172 | 卡片 2 标「简化」→ 正文压成一行，前缀 `〔简化〕` |
| 194 | 卡片 3 标「压缩」→ 同上 |
| 216 | 卡片 6 标「删除」 |
| 252–320 | 窗口框向下拖 200px |
| 324–352 | 点题文字淡入 |

右侧计数从 `8 轮 → 4 轮` 实时跳变。

### 03 ScenarioCompare（12s）

**装置**：上下对照。

- **上**：一条 user 指令塞四个诉求 → assistant 回复越写越长 → 底部冒出三个 ✕ 标签（摘要没做透 / 口语化夹生 / 下一步含糊）
- **下**：三个 `send_command` 节点用箭头串起来，逐个点亮，每段下面挂一条 assistant 回复 → 收益标注

**点题**：同一条摘要，拆成三步，每步都是一整轮。

### 04 SopFlow（14s）

**装置**：横向六个节点卡片 + 连线。

| 阶段 | 动作 |
|---|---|
| 6–80 | 六个节点逐个落地（scale 0.9→1） |
| 80–150 | 五条连线依次描出（`pathLength` 技术） |
| 150–210 | 用户节点脉冲光环 + ✋「这里停住，等你」 |
| 210–236 | 镜头推近（`scale` + `translateX`），其他节点虚化 |
| 236–296 | 用户节点伸出三条分支，分支按钮取目标节点 title |
| 296–320 | 回拉 |
| 330–374 | 红色环包住全图 → ✂️ 剪断 |
| 378–396 | 底部结论：`加载期校验：无环 · 连线指向存在的节点 · 模式必须先定义` |

**节点配色**（`NODE_COLOR`）：user_talk 橙 / scene 蓝 / switch_mode 紫 / send_command 绿 / tool_call 红 / prune 灰。

### 05 SceneAbility（11s）

**装置**：三个同心环 = 场景（外）/ 能力（中）/ 引导（内）。右侧是真实内置 SOP 卡片。

| 时间 | 动作 |
|---|---|
| 0–78 | 环依次绘出，场景「编程」 |
| 78 | 切到「代码编写者」，外环工具与内环指令一起换 |
| 130 | 切到「视频分析」 |
| 176–206 | 底部哲学落点淡入 |

**关键**：切换时要能看到「外环和内环**同时**换掉」——这是「场景=要做什么、能力=有什么工具、引导=指令节点串」的视觉证明。

三个场景都来自 `src/sop/builtin/` 的真实 YAML，工具名和节点名不要编。

### 06 ModeTool（13s）

**装置**：左半边是一排开关（8 个真实 fs 工具），右半边是分叉路。

| 时间 | 动作 |
|---|---|
| 0–70 | 工具列表入场，默认「只读」模式 |
| 70–100 | 切「审核式文件编辑」：5 个开关推上去，其中写类工具显示 🔒 需确认 |
| 130–160 | 切「Auto」：全部推上去，绿色扫描线自上而下扫过 |
| 222–244 | 右侧：assistant 说「代码写完了」 |
| 238–272 | AI 伸手想自己选 → ✋ 按住 |
| 292–322 | 光标点「进测试」，另一条路淡出 |

### 07 ToolFive（11s）

**装置**：一个工具块横向裂成五段，每段各自滑出并展开成小演示。

| 段 | 演示内容 |
|---|---|
| `preview` | 真 diff（−2 +1，红绿行） |
| `params_html` | 参数卡片（路径 + 变更内容） |
| `params_text` | 折成一行灰字 |
| `result_html` | 结果框 + 「也可以返回沙箱 HTML 视图」 |
| `approval_mode` | Host / Plugin 两岔 |

**关键**：用「一块裂成五块」这个动作直接证明「一个工具不是两段是五段」。

### 08 ReverseMcp（13s）

**装置**：上半 MCP，下半 Lumina，箭头方向翻转。

| 时间 | 动作 |
|---|---|
| 16–40 | 上半：`Agent →→→ Service`，标注「要求服务端可被访问 + 改造权限」 |
| 70–104 | 下半翻转出来：`工具/前端页面 ←WS→ Agent` |
| 110–128 | 穿墙动画：插件只要「能连出去」就行 |
| 136–210 | 四个消息气泡依次走线：`hello` `register` `invoke` `state.get` |
| 230–300 | 底部「工具 vs 状态」分野，状态画成循环箭头「每轮刷新 · 不进历史」 |

**点题**：`工具决定「能做什么」，状态决定「能看见什么」`。

### 09 PolicyChain（11s）

**装置**：一条流水线，五个 Lua 阀门。

策略名全部来自 `src/sop/builtin/programming.yaml`，不要编：
`fs_run_cmd_allow_cat` / `fs_run_cmd_allow_git_status` / `fs_run_command_danger` / `fs_run_command_danger_git` / `fs_run_cmd_allow_cargo_build`

| 时间 | 动作 |
|---|---|
| 56–150 | `git status` 令牌流过，前两个阀门变绿显示 `pass → 短路` |
| 176–254 | `rm -rf /tmp` 令牌流过，第三个阀门红灯，弹出 `risky: 递归删除`，卡住 |
| 280–304 | 底部点题 |

**点题**：whitelist 命中就快速放行，不用点确认；danger **定义即生效**，不需要任何配置。

### 10 ApprovalPersist（13s）

**装置**：一条时间轴 + SSE 流 + diff 面板。三幕。

| 幕 | 时间 | 动作 |
|---|---|---|
| A | 16–130 | 流推进到 `tool_approval_required` 后凝固，脉冲发光，标注「永久阻塞，不超时」 |
| B | 136–216 | ⚡ 断电 → 「进程重启」→ 流从 DB 读回未处理的 tool_use，重新长出一条绿流 |
| C | 236–328 | diff 面板出现 → 「基线已变」→ 拒绝提示：「预览已失效…本次执行已中止」 |

**点题**：人在环里 —— 是设计本身，不是兜底方案。

### 11 LuaMacro（9s）

**装置**：六个工具被 Lua 管道吸走，收成一个胶囊 `ship_it`。

| 时间 | 动作 |
|---|---|
| 14–70 | 六个工具卡片入场 |
| 70–116 | 沿虚线被吸向中心 |
| 116–146 | 胶囊成型，标注 `parameters: { msg }` |
| 150–186 | 数字跳变：参数 `6 → 1`，确认 `3 → 0` |

### 12 Growth（10s）

**装置**：左侧四张卡（灵感/资本/目标/结论），右侧目标 DAG。

| 时间 | 动作 |
|---|---|
| 16–70 | 四张卡依次入场 |
| 64–130 | DAG 节点 + 边绘出 |
| 160–236 | 一条结论「拆开 scene 后增长线消失了」从下往上飞进「上下文可控」节点并点亮 |

**点题**：结论会回到目标上 —— 下一次你就不是从零开始。

### 13 Ending（7s）

三条线重新汇聚，落两行字：`让人进化` / `而不是 Agent`，底部一行 `Lumina · Rust 内嵌网页 · MIT`。

---

## 5. 内容准确性约束

**所有专有名词必须来自代码，不许编。** 对照表：

| 类别 | 来源 |
|---|---|
| 工具名 | `src/tools/**/*.rs` 的 `ToolDef.name` |
| 工具注册字段 | `src/tools/mod.rs` 的 `ToolDef` 结构体 |
| SOP 节点类型 | `src/models/flow.rs` 的 `StepType` |
| 内置 SOP 名与内容 | `src/sop/builtin/*.yaml` |
| 策略名与裁决词 | `src/sop/builtin/programming.yaml` 的 `policies` |
| 插件协议方法名 | `plugin/protocol/plugin-protocol-v2.md` |
| 审批/基线失效语义 | `src/tools/shell/tools/write.rs` 头注释 |
| 上下文处置四档 | `doc/功能点讲解规划表.md` |

新增术语前先在仓库里搜一遍，搜不到就不要写进画面。

---

## 6. 已知问题

### 6.1 文字「一跳一跳」

**现象**：渲染时文字边缘每帧轻微移动，观感上像在抖。

**原因**：文字落在非整数像素上，浏览器逐帧重新做亚像素抗锯齿。三个来源：

1. `transform: scale()` 用在文字上（`SopFlow` 的节点缩放、`SceneAbility` 的环标签）
2. `filter: blur()` 逐帧变（`Intro` 的 Lumina 渐入）
3. `interpolate` 输出小数位移，直接进 `translateY`

**修法（待实施）**：

```tsx
// 位移取整
transform: `translateY(${Math.round(y)}px)`

// 不要用 scale 缩放文字，改用整数字号
fontSize: 26  // ✅ 而不是 fontSize: 24 + scale(1.08)

// 不要给文字加 blur，用 opacity + 整数位移
opacity: p
transform: `translateY(${Math.round((1 - p) * 16)}px)`

// 加提示
willChange: 'transform, opacity'
```

缩放需求可以通过「整数字号切换」或「用 `remotion` 的 `<Freeze>` 锁定结尾帧」解决。

### 6.2 时长与配音未对齐

`timeline.ts` 里的 `seconds` 全是估值。配音定稿后要按音频真实时长替换，并同步调整每镜内 `interpolate` 的时间点。

### 6.3 字体未随仓库分发

`public/fonts/` 目前是空的。缺字体时中文会降级到系统字体，渲染结果不稳定。需要放入：

- `SourceHanSansSC-Regular.otf`
- `SourceHanSansSC-Bold.otf`
- `JetBrainsMono-Regular.ttf`

---

## 7. 工作流

### 7.1 日常改一个镜头

```bash
cd video
pnpm studio                 # 打开 Studio
# 左侧选那个 Composition 单独调
```

### 7.2 出静帧检查

```bash
npx remotion still Context out/ctx.png --frame=200
```

### 7.3 出整片

```bash
pnpm render                 # → out/main.mp4
```

### 7.4 加一个镜头

1. `src/scenes/` 下建组件
2. `src/scenes/index.ts` 注册
3. `src/timeline.ts` 的 `CHAPTERS` 加一项

三处都要改，缺一不可。

---

## 8. 技术要点

| 需求 | 做法 |
|---|---|
| 节点描线 | SVG `pathLength={1}` + `strokeDashoffset={1 - p}` |
| 打字机 | `text.slice(0, Math.floor(len * progress))` |
| 数字跳变 | `interpolate(frame, [a, b], [6, 1])` 后取 `Math.round` |
| 胶囊形 | `borderRadius: 999` |
| 脉冲 | `(Math.sin(frame / 9) + 1) / 2` |
| 沿路径运动 | SVG `<animateMotion path={d}>` |
| 穿墙条纹 | `repeating-linear-gradient(45deg, ...)` |
| 列表滚动遮罩 | 底部 `linear-gradient(transparent, bg)` |
| DAG 布局 | 手工写死坐标（拓扑固定，不引 elkjs） |

---

## 9. 版权与授权

Remotion 商用授权：团队 ≤3 人免费，超过需购买 license。
