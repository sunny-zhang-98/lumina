import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';
import {
  ContextCompare,
  type ContextMark,
  type ContextTurn,
  type MsgKey,
  type MsgMarks,
  userKey,
  assistantKey,
} from '../components/ContextCompare';
import {useClickCursor, isClicked, ClickCursor, CANVAS_ID, type ClickStep} from '../components/ClickCursor';

// 02 上下文手控 · 左右对照
//
// 渲染与"哪些消息怎么进上下文"的判定全部交给 <ContextCompare>，
// 本文件只负责：时间轴、鼠标动画、标记状态的推进。
//
// 逻辑照真实实现（src/agent/context.rs）：
// - 标记挂在单条消息上，只有 user / assistant 能标
// - 用户消息是锚点，决定整轮；助手消息的标记只覆盖自己
// - 同一条消息的标记再点一次 = 清除
// - 窗口是默认值，手动标记覆盖它

// ---------------------------------------------------------------- 分段时长

const STEP = {
  intro: 60, // 2.0s  场景铺垫，左右栏入场
  del: 100, // 3.3s  点轮2 用户消息「排除」→ 整轮消失
  brief: 100, // 3.3s  点轮3 用户消息「简写」→ 压成一行
  zip: 115, // 3.8s  点轮4 用户消息「压缩」→ loading → 摘要
  keep: 105, // 3.5s  轮2 一条助手消息「保留」→ 整轮被排除时它自保
  win: 115, // 3.8s  设窗口 → 右侧按轮分层
  render: 95, // 3.2s  点「渲染视图」→ 只显示会进上下文的消息
  outro: 50, // 1.7s  点题
} as const;

/** 本镜总帧数，timeline.ts 直接取用 */
export const CONTEXT_FRAMES = Object.values(STEP).reduce((a, b) => a + b, 0);

const at = (() => {
  let f = 0;
  const out: Record<keyof typeof STEP, number> = {} as never;
  for (const [k, v] of Object.entries(STEP) as [keyof typeof STEP, number][]) {
    out[k] = f;
    f += v;
  }
  return out;
})();

/** 每段内鼠标的相对时刻 */
const MOVE_B = 42;
const PRESS_A = 44;
const PRESS_B = 54;

// ---------------------------------------------------------------- 数据

const TURNS: ContextTurn[] = [
  {
    no: 1,
    user: '帮我梳理一下 SOP 的节点类型',
    replies: [
      {kind: 'tool', lines: ['fs.read_file  doc/design/SOP.md']},
      {
        kind: 'tool_result',
        lines: ['SOP 含六类节点，见 docs'],
      },
      {
        kind: 'text',
        lines: ['SOP 一共六类节点：用户对话 / 场景 /', '模式切换 / 指令 / 工具 / 清理。'],
      },
    ],
  },
  {
    no: 2,
    user: '那 scene 和 switch_mode 为什么要拆开？',
    replies: [
      {kind: 'tool', lines: ['fs.read_file  src/repositories/message/mod.rs']},
      {
        kind: 'tool_result',
        lines: ['含 scene / mode 等节点定义'],
      },
      {
        kind: 'text',
        lines: ['因为「想分一段」和「想换权限」是两件事。', '以前绑在一起，想分段就得顺手切个模式。'],
      },
      {kind: 'text', lines: ['所以拆成两个节点，各管一件事。']},
    ],
  },
  {
    no: 3,
    user: '明白，那 prune 呢？',
    replies: [
      {kind: 'tool', lines: ['fs.grep  prune  src/']},
      {
        kind: 'tool_result',
        lines: ['命中 3 处，均在 context 相关文件'],
      },
      {
        kind: 'text',
        lines: ['prune 只标不删。最后一条 scene 之后，', '没打 keep 标记的消息全部标成删除。'],
      },
    ],
  },
  {
    no: 4,
    user: '那个 mark 是怎么存的？',
    replies: [
      {kind: 'tool', lines: ['fs.read_file  src/models/context.rs']},
      {
        kind: 'tool_result',
        lines: ['action 字段：keep / exclude / compress / summarize'],
      },
      {
        kind: 'text',
        lines: ['messages.action 一列，四个值互斥单选：', 'keep / exclude / compress / summarize。'],
      },
    ],
  },
  {
    no: 5,
    user: '好，现在帮我写测试',
    replies: [
      {
        kind: 'text',
        lines: ['先确认一下：你要的是 flow 层的单测，', '还是端到端的完整流程测试？'],
      },
    ],
  },
];

const WINDOWS = {from: 2, summarize: 4};

// ---------------------------------------------------------------- 点击脚本

type ClickScript = {start: number; len: number; key: MsgKey; mark: ContextMark};

const CLICKS: ClickScript[] = [
  {start: at.del, len: STEP.del, key: userKey(2), mark: 'exclude'},
  {start: at.brief, len: STEP.brief, key: userKey(3), mark: 'summarize'},
  {start: at.zip, len: STEP.zip, key: userKey(4), mark: 'compress'},
  // 轮 2 已被排除，给它的第二条助手消息（text）打「保留」→ 自保
  {start: at.keep, len: STEP.keep, key: assistantKey(2, 2), mark: 'keep'},
];

// ---------------------------------------------------------------- 小工具

const gate = (f: number, a: number, b: number, ease = EASE.out) =>
  interpolate(f, [a, b], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: ease,
  });



// ---------------------------------------------------------------- 主组件

/** 点击脚本 → ClickCursor 的步表；最后加一步点「渲染视图」 */
const TOGGLE_STEP: ClickStep = {
  from: at.render,
  duration: STEP.render,
  target: 'toggle-only',
};

const STEPS: ClickStep[] = [
  ...CLICKS.map((c) => ({
    from: c.start,
    duration: c.len,
    target: `${c.key}-${c.mark}`,
  })),
  TOGGLE_STEP,
];

const TOGGLE_IDX = STEPS.length - 1;

export const Context: React.FC = () => {
  const frame = useCurrentFrame();

  // —— 标记：每次点击在按下后生效
  const marks: MsgMarks = {};
  CLICKS.forEach((c, i) => {
    if (isClicked(STEPS, frame, i)) marks[c.key] = c.mark;
  });

  // —— 渲染视图：点一下「渲染视图」，列表只显示会进上下文的消息
  const onlyInContext = isClicked(STEPS, frame, TOGGLE_IDX);

  // —— 压缩："压缩中"持续约 1.4s
  const zipClick = CLICKS[2];
  const dZip = frame - zipClick.start;
  const compressing: MsgKey[] = [];
  if (dZip >= PRESS_B && dZip < PRESS_B + 42) compressing.push(zipClick.key);

  // —— 窗口
  const dWin = frame - at.win;
  const winP = gate(dWin, 18, 48, EASE.inOut);

  // 窗口分两档落地：初始不套窗口（两侧一致）；先排除老轮次，再开简写档
  const effWindows = {
    from: winP >= 0.45 ? WINDOWS.from : 0,
    summarize: winP >= 0.8 ? WINDOWS.summarize : 0,
  };

  // —— 鼠标：封装好的 hook，位置从 DOM 现取
  const REST = {x: 1330, y: 860};
  const cur = useClickCursor(STEPS, REST);

  /** 把 `u2-exclude` 拆回 {key, mark}，喂给组件 */
  const parseTarget = (t?: string) => {
    if (!t) return undefined;
    const i = t.lastIndexOf('-');
    return {key: t.slice(0, i), mark: t.slice(i + 1) as ContextMark};
  };

  // —— 入场 / 出场
  const head = gate(frame, 0, 16);
  const outro = gate(frame, at.outro, at.outro + 26);

  const msgProgress = (turn: number) => gate(frame, 8 + turn * 5, 26 + turn * 5);

  const rowProgress = (turn: number) => {
    const intro = gate(frame, 12 + turn * 5, 30 + turn * 5);
    if (winP < 0.45) return intro;
    const stepBase = winP >= 0.8 ? 42 : 30;
    const winIn = gate(dWin, stepBase, stepBase + 12);
    return Math.max(intro, winIn);
  };

  return (
    <AbsoluteFill
      id={CANVAS_ID}
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        overflow: 'hidden',
      }}
    >
      {/* padding 放在内层：让画布根的 border box 就是整个画面，
          ClickCursor 的 absolute 原点才等于画布左上角 */}
      <div
        style={{
          padding: '46px 72px',
          boxSizing: 'border-box',
          flex: 1,
          display: 'flex',
          flexDirection: 'column',
          minHeight: 0,
        }}
      >
        <div style={{opacity: head, marginBottom: 20}}>
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: SIZE.tiny,
              letterSpacing: 4,
              color: COLOR.accent,
              marginBottom: 6,
            }}
          >
            02 · 上下文手控
          </div>
          <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
            每一轮，你说怎么进上下文
          </div>
        </div>

        <div style={{height: 810}}>
          <ContextCompare
            turns={TURNS}
            marks={marks}
            windows={effWindows}
            windowsProgress={winP}
            onlyInContext={onlyInContext}
            hover={parseTarget(cur.hoverTarget)}
            pressed={parseTarget(cur.pressedTarget)}
            rowProgress={rowProgress}
            msgProgress={msgProgress}
            compressing={compressing}
          />
        </div>

        <div
          style={{
            marginTop: 18,
            height: 56,
            opacity: outro,
            transform: `translateY(${Math.round((1 - outro) * 10)}px)`,
          }}
        >
          <div style={{fontSize: SIZE.text, color: COLOR.text, lineHeight: 1.55}}>
            每一轮都是<span style={{color: COLOR.accentWarm}}>锚点</span>，定了整轮的基调 ——
            窗口给<span style={{color: COLOR.accent}}>默认</span>，你的标记做覆盖。
          </div>
        </div>
      </div>

      <ClickCursor state={cur} />
    </AbsoluteFill>
  );
};
