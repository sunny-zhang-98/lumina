# 时间线（`src/timeline/`）

一个场景一条时间线：**步骤表**。所有时间点都从它查，别处不写绝对帧。

## 为什么

之前帧号散在各处手算：场景里 `T_BULK_CLICK = T_BULK + 54`、`T_DRAG - PUSH_FRAMES - 34`，
光标自己一套 42/44/54，状态机再判一遍 54，组件里还有 `SCROLL_FRAMES` / `PULSE_FRAMES`。
改一个时长要改好几处，改漏就错位（悬停加 30 帧那次，按下点没跟着挪）。

现在：数字只写在两处 —— **每步的 `frames`** 和 **光标那张段表**。

## 三个文件

| 文件 | 干什么 |
|---|---|
| `seg.ts` | `accumulate`：一串带 `frames` 的东西 → 每段起止 + 总长；`overrideSegs`：按段名覆盖时长。全片唯一累加/覆盖算法 |
| `click.ts` | 光标两张段表：`CLICK_SEG`（move 42 / hover 30 / press 10）、`DRAG_SEG`（+hold 60 / release 18） |
\| `timeline.ts` \| `makeStory`：算时长、累加起点、查帧、判生效；内置 `pause` / `card` / `camera` / `click` \|

## 三条规矩

1. **对外只查 `at(id)`** —— 一步的起点。终点是下一步的起点（或 `frames`）。
   步内怎么分（什么时候按下）是组件自己的事，不暴露段名。
2. **生效帧 = 这一步的起点**。状态机只判这个，不另加常数。
3. **时长**：写了 `frames` 用它；`click(...)` 的 frames 由它自己按段表算好；其他问动作登记表的默认时长。
   不自动加停顿 —— 要停就写 `pause`。

## 写一个场景

```ts
import {makeStory, pause, card, camera, click} from '../timeline/timeline';

const DEFS = {
  send: {frames: 32, sfx: 'send'},
  markTurn: {frames: 50, sfx: 'markKeep'},
};

export const STORY = makeStory<ContextState, Action>(EMPTY, reduce, DEFS, [
  send('t4', 4, 'u4', '按这个方案开始开发吧。', {id: 'send4'}),
  click('u1-summarize', {id: 'sum1', hoverClass: 'ctx-chip--hover'}),
  markTurn('t1', 'summarize'),
  pause(80, {id: 'gap'}),
  camera('push', 36, {id: 'push1'}),
  card('限制，是为了给自由', 120),
]);
```

- `id` 是这一步的名字，查帧用它。
- 鼠标动作是独立一步 `click(target, {hoverClass, pressClass, dragTo})`：走完（按下那一刻）下一步动作才生效。
- **光标节奏全片统一**，不做步骤级覆盖 —— 要调节奏只改 `click.ts` 里的数字。

## 组件怎么写

组件不认名字、不知道自己在哪一步。要么拿相对帧，要么拿进度：

```ts
const frame = useCurrentFrame();

// 1) 进度：0..1，clamp 好了
const p = STORY.progressOf(frame, 'push1');
<AbsoluteFill style={{zoom: 1 + p * 0.6}} />

// 2) 当前在哪一步、走了几成
const {step, d, dur, p} = STORY.now(frame);

// 3) 对齐某个点
interpolate(frame, [STORY.at('push1'), STORY.at('push1') + 36], [0, 1], CLAMP);
```

缓动（`EASE.inOut` / `EASE.out`）是组件的事；时长归时间线。

## 光标

`click.ts` 的段表只给光标自己用：`d = frame - 这一步起点`，

```
d < 42       飞过去（贝塞尔，进度 d/42）
d < 72       停住，悬停态
d < 82       按下（进度 (d-72)/10，波形 + 涟漪）
之后         停住，等这一步结束
```

光标组件从 story 的 `click` 步骤自己取脚本，不经过外部。

## 音效

- 动作登记表里给默认音效名，步骤上 `sfx: 'xxx'` 覆盖，`sfx: null` 静音。
- 跨步骤的音效（BGM、铺底）用轨道的端点写步骤 id，不写帧数。

## 容易踩的坑

- **别在场景里写 `at('xxx','press')`** —— 没有这个 API，按下第几帧只有光标知道。
- **别在组件里手写 `SCROLL_FRAMES` / `PULSE_FRAMES`** —— 放进组件自己那张段表，用 `accumulate`。
- **`at()` 找不到 id 会抛错**（不静默返回 0/Infinity）。


---

## 规范（定稿）

### 查询 API

| 方法 | 返回 | 用途 |
|---|---|---|
| `at(id)` | `{from, dur, to}` | 按名查某一步：从哪帧开始、多长、到哪帧结束 |
| `now(frame)` | `{step, index, d, dur, p}` | 当前走到哪一步：`d` 相对帧、`p` 进度 0..1 |
| `progressOf(frame, id)` | `number` | 某一步走了几成（clamp 好了） |
\| `state(time)` \| 状态机 state \| 跑到某一步起点就 reduce 那一步 \|

- 没有 `durOf` / `endOf` —— `at(id).dur` / `at(id).to` 就是。
- 没有段名查询（`at(id,'press')` 不存在）：步内的分段只有组件自己知道。
- `at` 找不到 id 直接抛错，不静默。

### 动作登记表

```ts
export type ActionDef<A> = {
  frames?: number | ((a: A) => number);   // 默认时长
  sfx?: SfxName | null;                   // 默认音效，null = 明确不要
};
```

**只有这两个字段。** `target` / `dragTo` 写在**动作实例**上（同一个 type
可能点不同按钮）；没有 `delay`，生效帧恒等于步首。

登记表写在**场景自己的文件里**（`scenes/Xxx.tsx` 导出 `DEFS`），不另建共用表 ——
动作类型是场景私有的。

### 内置三类

`pause(frames, e?)`、`card(text, frames, e?)`（`e.big` 大字）、`camera(move, frames, e?)`
（`e.amount`），都不需要登记进 `DEFS`。

### 组件怎么写

```ts
const frame = useCurrentFrame();

const p = STORY.progressOf(frame, 'push1');                       // 0..1
const {from, to} = STORY.at('push1');                             // 起止帧
const {step, d, dur, p} = STORY.now(frame);                       // 当前这一步
```

缓动（`EASE.*`）在组件里定；时长归时间线。

### 段表公共方法（`seg.ts`）

```ts
accumulate(segs)              // → {spans, total, at(name)}；每段 from/to
overrideSegs(segs, {hold: 70}) // 按段名覆盖帧数，没给的保持原值
```

`click.ts`：

```ts
CLICK_SEG  // move 42 / hover 30 / press 10
DRAG_SEG   // move 42 / hover 30 / press 10 / hold 60 / release 18

clickSpans()               // 点击段表（无参数，全片一个节奏）
dragSpans(dragHold?)       // 拖动段表，dragHold 覆盖 hold 那一段
```

光标组件拿到 `d`（相对这一步起点）后按 `clickSpans().at(...)` / `dragSpans().at(...)` 查各段起止。
`click(target, ...)` 构造函数把 `clickSpans().total`（拖动时 `dragSpans().total`）写进 frames。
