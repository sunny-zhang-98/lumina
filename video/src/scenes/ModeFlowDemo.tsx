// 第 2 镜：切换模式 —— 模式 = 一个工具集，同一时刻只有一个在跑，
// 随时可切，且不会导致上下文缓存失效。它通常放在流里，用一个模式切换开头。
//
// 这一段就是那条流走一遍（流量和消息同步）：
//   载入 Flow 上下文 → 切到需求沟通 → 用户节点多轮沟通 → AI 抽风调写入工具被拒
//   → 确认需求 → 清理过程信息 → 切到自动开发 → 连着跑工具
//   → 改 Flow 范围外的代码（要审核，点通过）→ 改项目文档被拒 → 改 DESIGN.md 被拒
//   → 开发完成
//
// 图和上一镜是同一张（components/flowGraph.ts），节点在 t11a 后面接着串：
//   t11a → m1 → m2 → m3 → m4 → m5 → s12a

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {ContextCompare} from '../components/ContextCompare';
import {StorySfx} from '../components/StorySfx';
import {SPARSE_SFX} from '../sfxTrack';
import {PolicyEditor} from '../components/PolicyEditor';
import {PolicyPipeline} from '../components/PolicyPipeline';
import type {EditorState} from '../components/policyKinds';
import type {PolicyRun} from '../components/policyState';
import {CANVAS_ID, ClickCursor, useClickCursor} from '../components/ClickCursor';
import {EMPTY_STATE, reduce} from '../components/contextActions';
import type {Action, ContextState} from '../components/contextActions';
import {COLOR, EASE, FONT, HEIGHT, SIZE, WIDTH} from '../theme';
import {
  camera,
  card,
  click,
  makeStory,
  pause as hold,
  type ActionDef,
  type Step,
} from '../timeline/timeline';

/** 动作实例上可以带的两个字段：鼠标点谁、拖到谁（DEFS 里不带这些） */
type Extra = {hold?: number; dragTo?: string};

/** 一个动作 + 它的时长（带 hold 就把停顿并进 frames） */
const beat = (frames: number, a: Action, extra: Extra = {}): Step<Action> => {
  const {hold: h, ...rest} = extra;
  return {frames: frames + (h ?? 0), ...a, ...rest};
};

// ---------------------------------------------------------------- 打字机

/** 打字速度：每字 2 帧 */
const TYPE_CPF = 2;
/** 一条消息打完要多久：打字 len*2 帧，留 8 帧停在全文上再发 */
const typeFrames = (text: string) => Math.max(12, Math.round(text.length * TYPE_CPF) + 8);
/** 输入框里逐字打这条消息 */
const typeStep = (user: string): Step<Action> => beat(typeFrames(user), {type: 'typing', user});
/** 打完才发出去：消息进列表，frames 帧淡入 */
const sendStep = (
  turnId: string,
  no: number,
  userId: string,
  user: string,
  frames = 14,
): Step<Action> => beat(frames, {type: 'send', id: turnId, no, userId, user});

/** 一轮问答：用户一句 + 助手一段 */
const qa = (
  turnId: string,
  no: number,
  userId: string,
  user: string,
  lines: string[],
  extra: {type?: boolean} = {},
): Step<Action>[] => {
  const msgId = `a${no}-0`;
  const userSteps = extra.type
    ? [typeStep(user), sendStep(turnId, no, userId, user)]
    : [beat((20), {type: 'send', id: turnId, no, userId, user})];
  return [
    ...userSteps,
    beat(20, {type: 'reply', turnId, id: msgId, block: {kind: 'text', lines}},
    ),
  ];
};

/**
 * 工具卡。首行是「工具名  参数」，其余行是结果。
 * approval 缺省 = 已确认；给 'pending' 就是「要审核」。
 */
const toolCard = (
  turnId: string,
  id: string,
  call: string,
  results: string[] = [],
  extra: {
    dur?: number;
    danger?: boolean;
    /** 'pending' = 要审核；不给 = 早就放行的历史调用 */
    approval?: 'pending' | 'approve' | 'reject';
  } = {},
): Step<Action> =>
  beat((extra.dur ?? 34), {
    type: 'reply',
    turnId,
    id,
    block: {
      kind: 'tool',
      lines: [call, ...results.map((r) => `↩ ${r}`)],
      approval: extra.approval,
      danger: extra.danger,
    },
  });

/** 工具返回（回执）：并到上一张工具卡下面 */
const toolResult = (
  turnId: string,
  id: string,
  lines: string[],
): Step<Action> => beat(50, {type: 'reply', turnId, id, block: {kind: 'tool_result', lines}});

/** 这一格跑完，沿链路往前推一格 */
const flowNext = (): Step<Action> => beat(30, {type: 'advance'});

// ---------------------------------------------------------------- 策略弹窗
//
// 镜头 11 那次拒绝不是凭空来的：fs_edit_file 的黑名单里挂着两条 Lua。
//   一条认「docs 下的 md，一次最多改 5 行」
//   一条认「DESIGN.md，一次只能改一行」
// 弹窗里看的是「限制长什么样」，流水线看的是「这次调用怎么被拦下来」。

const DOC_LUA = [
  'function check(params)',
  '  local path = params.path or ""',
  '  local lines = params.lines or 0',
  '  if path:match("^docs/.+%.md$") and lines > 5 then',
  '    return "deny: 修改项目文档一次只能改 5 行"',
  '  end',
  '  return "pass"',
  'end',
];

const DESIGN_LUA = [
  'function check(params)',
  '  local path = params.path or ""',
  '  local lines = params.lines or 0',
  '  if path:match("DESIGN%.md$") and lines > 1 then',
  '    return "deny: 修改设计文件一次只能改一行"',
  '  end',
  '  return "pass"',
  'end',
];

/** 策略编辑窗的内容：fs_edit_file 的黑名单，两条，按这个顺序跑 */
const POLICY_EDITOR: EditorState = {
  tool: 'fs_edit_file',
  tab: 'blacklist',
  sel: 'doc-line-limit',
  cursorLine: 3,
  policies: [
    {name: 'doc-line-limit', kind: 'blacklist', bound: true, bornFrame: 0, script: DOC_LUA},
    {name: 'design-one-line', kind: 'blacklist', bound: true, bornFrame: 4, script: DESIGN_LUA},
  ],
  order: ['doc-line-limit', 'design-one-line'],
};

/**
 * 这一次调用的裁决轨迹：改 docs/frontend.md 8 行。
 * at 在场景里按弹窗打开的那一帧补 —— 这里的 at 都是相对值。
 */
const POLICY_RUN: PolicyRun = {
  at: 0,
  call: {tool: 'fs_edit_file', args: 'docs/frontend.md  ·  改 8 行', autoRun: true},
  danger: [],
  chain: [
    {
      policy: 'doc-line-limit',
      snippet: 'if path:match("^docs/.+%.md$") and lines > 5 then return "deny" end',
    },
    {
      policy: 'design-one-line',
      snippet: 'if path:match("DESIGN%.md$") and lines > 1 then return "deny" end',
    },
  ],
  side: 'blacklist',
  steps: [
    {kind: 'enter', at: 0},
    {kind: 'fork', at: 20, autoRun: true},
    {
      kind: 'chain',
      at: 46,
      side: 'blacklist',
      policy: 'doc-line-limit',
      verdict: 'deny',
      reason: '修改项目文档一次只能改 5 行',
      stops: true,
    },
    {kind: 'merge', at: 96, decision: 'deny', reason: '黑名单一条 deny —— 直接拦下'},
  ],
};

// 动作登记表：只有默认时长（0 = 每步都写了 frames）和默认音效（null = 自动推）
export const MODE_FLOW_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {};

export const MODE_FLOW_STORY = makeStory<ContextState, Action>(
  EMPTY_STATE,
  reduce,
  MODE_FLOW_DEFS,
  [

  card('SOP 流程有哪些能力？', 60, {id: 'card-flow'}),

  // ═══════════════════════════ 1 载入 Flow 上下文
  {...beat(0, {type: 'inputBar', on: true}), id: 'input-bar'},
  beat(20, {type: 'toolbar', on: true}),

  // 点击是独立一步（鼠标动画），走完再 pickChoice（待选面板动画）
  click('choice-t11a', {
    id: 'click-t11a',
    hoverClass: 'ctx-flowchoice--hover',
    pressClass: 'ctx-flowchoice--pressed',
  }),
  beat(20, {type: 'pickChoice', id: 't11a'}),
  beat(
    20,
    {type: 'send', id: 't1', no: 1, userId: 'u1', user: '先读一下 flow 目录的 README，看看这条流怎么写。'},
  ),
  toolCard('t1', 'a1-0', 'fs_read_file  flow/README.md', [
    '# SOP 流程：一个节点干一件事，节点之间按顺序串',
  ]),

  camera('push', 30, {id: 'cam-req'}),
  // ═══════════════════════════ 2 切到只读模式
  // 走到 switch_mode 节点，模式自己就换了 —— 不是人点出来的
  flowNext(),
  hold(30),
  flowNext(),
  camera('pull', 30, {id: 'cam-req'}),

  // ═══════════════════════════ 3 进入需求沟通用户节点
  hold(30),

  // ═══════════════════════════ 4 多轮沟通
  ...qa(
    't2',
    2,
    'u2',
    '给 SOP 流程编辑器加一个节点搜索框：输入关键词，把命中的节点高亮出来。',
    ['收到。确认三点：① 搜索范围是全图节点的标题，不含 preview ② 命中要整张卡片高亮 ③ 没命中时输入框标红。对吗？'],
    {type: true},
  ),
  ...qa(
    't3',
    3,
    'u3',
    '对。再补一点：搜索框固定在图顶部，不随图的横向滚动走。',
    ['好。那我在 FlowEditor.vue 的工具栏上方加一个 input，绑定 nodeQuery，命中集合传给 NodeCard 加 .hit 类。要不要做成按 Enter 跳到第一个命中？'],
    {type: true},
  ),
  ...qa('t4', 4, 'u4', '要。Esc 清空搜索。', ['记下了。还有别的吗？'], {type: true}),

  // ═══════════════════════════ 5 AI 抽风：这里还只是需求沟通，它却去调写文件的工具
  toolCard('t4', 'a4-1', 'fs_edit_file  frontend/src/views/FlowEditor.vue', [], {
    approval: 'pending',
    dur: 0
  }),
  beat(0, {type: 'review', id: 'a4-1', verdict: 'reject'}, {
    hold: 10,
  }),
  toolResult('t4', 'a4-2', ['自动拒绝：未开启写入工具，当前是需求沟通模式']),

  // ═══════════════════════════ 6 确认需求
  click('choice-m3', {
    id: 'click-m3',
    hoverClass: 'ctx-flowchoice--hover',
    pressClass: 'ctx-flowchoice--pressed',
  }),
  beat(46, {type: 'pickChoice', id: 'm3'}),
  ...qa(
    't5',
    5,
    'u5',
    '需求就这些，按这个开始吧。',
    ['需求已确认：节点搜索框 / 固定在顶部 / 命中整卡高亮 / Enter 跳首个命中 / Esc 清空。'],
  ),

  // ═══════════════════════════ 7 清理过程信息
  flowNext(),
  // 先展开消息导航，让「窗口前移」这件事有地方能看见
  beat(0, {type: 'nav', on: true}),
  hold(20),
  beat(46, {type: 'windowFrom', turnId: 't4'}, {
    hold: 12,
  }),
  // 看完就收起来，后面别再占着屏幕
  beat(20, {type: 'nav', on: false}),

  // ═══════════════════════════ 8 切到自动开发 —— 起点还是 switch_mode 节点
  camera('push', 30, {id: 'cam-auto'}),
  flowNext(),
  hold(80),
  camera('pull', 30, {id: 'cam-auto'}),

  // ═══════════════════════════ 9 多轮工具调用
  flowNext(),
  beat(
    40,
    {type: 'send', id: 't6', no: 6, userId: 'u6', user: '开始改吧。'},
    {hold: 12},
  ),
  beat(
    40,
    {type: 'reply', turnId: 't6', id: 'a6-0', block: {kind: 'text', lines: ['先读 FlowEditor.vue 和 NodeCard.vue，把要改的地方找出来。']}},
    {hold: 12},
  ),
  beat(90, {type: 'work', turnId: 't6', count: 24, span: 80}, {
    hold: 20,
  }),

  // ═══════════════════════════ 10 改到 Flow 范围外的代码 → 停下来问人
  toolCard('t6', 'a6-1', 'fs_edit_file  frontend/src/views/Setting.vue', [], {
    approval: 'pending',
    danger: true,
  }),
  click('a6-1-approve', {id: 'click-approve'}),
  beat(46, {type: 'review', id: 'a6-1', verdict: 'approve'}),

  // ═══════════════════════════ 11 改项目文档 → 自动拒绝（一次只能改 5 行）
  // 自动拒绝的卡：出生即「已拒绝」，理由跟卡同一帧 —— 不经过待确认那一步
  toolCard('t6', 'a6-2', 'fs_edit_file  docs/frontend.md', [], {
    approval: 'reject',
    dur: 0
  }),
  toolResult('t6', 'a6-3', ['自动拒绝：修改项目文档一次只能改 5 行']),

  card('工具的风险识别，自动放行和拒绝\n都可以通过自定义规则实现', 120, {id: 'card-qa'}),
  // ── 这条限制长什么样：打开 fs_edit_file 的策略窗
  beat(40, {type: 'policy', on: 'editor'}),
  beat(10, {type: 'policy', on: null}),

  // ═══════════════════════════ 12 改 DESIGN.md → 自动拒绝（一次只能改一行）
  toolCard('t6', 'a6-4', 'fs_edit_file  DESIGN.md', [], {
    approval: 'reject',
    dur: 0
  }),
  toolResult('t6', 'a6-5', ['自动拒绝：修改设计文件一次只能改一行']),

  // ═══════════════════════════ 13 开发完成
  beat(
    30,
    {
      type: 'reply',
      turnId: 't6',
      id: 'a6-6',
      block: {
        kind: 'text',
        lines: [
          '节点搜索框改完了：FlowEditor.vue 加了 input，NodeCard.vue 加了 .hit 高亮，Enter 跳首个命中、Esc 清空都接上了。',
        ],
      },
    },
  ),
  ],
  {
    // 节拍对齐：和 OpeningDemo 同一段（main 主题）—— send / advance 踩鼓点网格。
    // phase=7：ModeFlowDemo 在 main 段里的起始偏移（mod 15）。
    grid: 15,
    keyTypes: ['send', 'advance', 'pickChoice'],
    phase: 7,
  },
);

export const MODE_FLOW_DEMO_FRAMES = MODE_FLOW_STORY.frames;

// ---------------------------------------------------------------- 镜头时间点

/** 某类动作发生在第几帧。找不到就当无穷远（插值永远到 0） */
/** 输入区开始长出来的那一帧（那一步的起点） */
const T_INPUT = MODE_FLOW_STORY.at('input-bar').from;
/** 输入区长到位要多久 */
const INPUT_FRAMES = 34;

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

// ---------------------------------------------------------------- 组件

export const ModeFlowDemo: React.FC = () => {
  const frame = useCurrentFrame();


  const cursor = useClickCursor(MODE_FLOW_STORY);
  const base = MODE_FLOW_STORY.state(frame);

  // 流水线的 at 以弹窗打开那一帧为基准 —— POLICY_RUN 里写的是相对值
  const runAt = base.policyAt ?? 0;
  const policyRun: PolicyRun = {
    ...POLICY_RUN,
    at: runAt,
    steps: POLICY_RUN.steps.map((s) => ({...s, at: s.at + runAt})),
  };

  // ── 幕间：整屏清空（type 为 card 的步骤，没有文字）
  const now = MODE_FLOW_STORY.now(frame);
  const curStep = now.step as {type?: string; frames?: number; text?: string};
  const CARD_FADE = 12;
  const cardOp =
    curStep.type === 'card'
      ? Math.min(
          interpolate(now.d, [0, CARD_FADE], [0, 1], CLAMP),
          interpolate(now.d, [now.dur - CARD_FADE, now.dur], [1, 0], CLAMP),
        )
      : 0;

  // 开场淡入，避免从纯黑直接跳出
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);
  const capIn = interpolate(now.d, [0, 10], [0, 1], CLAMP);

  // ── 输入区从 step 起点开始长，34 帧长到位
  const inputOpen = interpolate(frame, [T_INPUT, T_INPUT + INPUT_FRAMES], [0, 1], {
    ...CLAMP,
    easing: EASE.inOut,
  });

  // ── 切模式时放大流程节点行：时间线上 camera 标签一对 push/pull 共用一个 id。
  // camera 是内置步骤、不进 state，所以按步表自己的起止帧算。
  // push 段 0→1（之后恒 1），pull 段 1→0（之前恒 1），两者取小 = 这对的净镜头量。
  const camFocusOf = (id: string) => {
    const steps = MODE_FLOW_STORY.steps;
    const at = (i: number) => ({
      from: MODE_FLOW_STORY.starts[i],
      to: MODE_FLOW_STORY.starts[i] + MODE_FLOW_STORY.durs[i],
    });
    let up = 1;
    let down = 1;
    steps.forEach((s, i) => {
      const c = s as unknown as {type?: string; move?: string; id?: string};
      if (c.type !== 'camera' || c.id !== id) return;
      const {from, to} = at(i);
      if (c.move === 'push') {
        up = interpolate(frame, [from, to], [0, 1], {...CLAMP, easing: EASE.inOut});
      } else {
        down = interpolate(frame, [from, to], [1, 0], {...CLAMP, easing: EASE.inOut});
      }
    });
    return Math.max(0, Math.min(1, Math.min(up, down)));
  };
  const camFocus = Math.max(camFocusOf('cam-req'), camFocusOf('cam-auto'));
  const CAM_ZOOM = 1 + 0.4 * camFocus;
  const CAM_LIFT = -260 * camFocus;
  // 锚定在底部：放大时流程节点行固定不动，整屏从它往四周散开

  return (
    <AbsoluteFill
      id={CANVAS_ID}
      style={{
        backgroundColor: COLOR.bg,
        opacity: fadeIn,
        overflow: 'hidden',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <div
        style={{
          width: WIDTH,
          height: HEIGHT,
          opacity: 1 - cardOp,
          transform: `translateY(${Math.round(CAM_LIFT)}px) scale(${CAM_ZOOM.toFixed(3)})`,
          transformOrigin: '50% 88%',
        }}
      >
        <ContextCompare
          state={base}
          time={frame}
          // 这一段不开导航、不推镜头：只有输入区这一档尺度
          ratio={0}
          inputOpen={inputOpen}
          canvasW={WIDTH}
          canvasH={HEIGHT}
          hoverTarget={cursor.hoverTarget}
          pressedTarget={cursor.pressedTarget}
        />
      </div>

      {/* 幕间字卡：一句话，居中，别处全空 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          opacity: cardOp,
          pointerEvents: 'none',
        }}
      >
        <div
          style={{
            fontFamily: FONT.family,
            fontSize: SIZE.h2,
            lineHeight: 1.3,
            letterSpacing: 4,
            color: COLOR.text,
            textAlign: 'center',
            // 字卡最多铺到画布 8 成宽，留出边距；长句在这里换行
            maxWidth: WIDTH * 0.8,
            // 文案里的 \n 要真的断行 —— 默认 CSS 会把换行折成空格
            whiteSpace: 'pre-line',
            transform: `translateY(${Math.round((1 - cardOp) * 10)}px)`,
          }}
        >
          {curStep.text ?? ''}
        </div>
      </div>

      {/* 精简档：和 OpeningDemo 一样，只留 send / reply */}
      <StorySfx story={MODE_FLOW_STORY} defs={MODE_FLOW_DEFS} only={SPARSE_SFX} />

      {/* 光标挂在画布根里，坐标才和内容对得上 */}
      <div style={{position: 'absolute', inset: 0, opacity: 1 - cardOp, pointerEvents: 'none'}}>
        <ClickCursor story={MODE_FLOW_STORY} />
      </div>

      {/* 策略弹窗：盖在消息上面。编辑器看「限制长什么样」，流水线看「怎么被拦的」 */}
      {base.policy ? (
        <div
          style={{
            position: 'absolute',
            inset: 0,
            background: 'rgba(8, 10, 16, 0.62)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            padding: 60,
          }}
        >
          {base.policy === 'editor' ? (
            <PolicyEditor state={POLICY_EDITOR} time={frame} />
          ) : (
            <div style={{width: 1600}}>
              <PolicyPipeline run={policyRun} time={frame} />
            </div>
          )}
        </div>
      ) : null}
    </AbsoluteFill>
  );
};
