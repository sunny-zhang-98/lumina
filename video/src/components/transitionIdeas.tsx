// 转场不是换画面，是引导注意力的走向。
//
// 八种切法，切的全是**真组件**（ContextCompare / PolicyBoard / PolicyEditor /
// PolicyPipeline / FlowView），不是画的示意图。
// 组件都定格在一个已展开的时刻，所以画面本身不动 —— 动的是"怎么换"。
//
// 每个只吃一个 0..1 的进度 p，方便按固定节拍排。

import React from 'react';
import {COLOR, FONT} from '../theme';
import {ContextCompare} from './ContextCompare';
import {PolicyBoard} from './PolicyBoard';
import {PolicyEditor} from './PolicyEditor';
import {PolicyPipeline} from './PolicyPipeline';
import {FlowView} from './FlowView';
import {FLOW_STORY, MSG_STORY, POLICY_STORY} from '../scenes/travelFlows';
import {BOARD_STORY} from '../scenes/BoardDemo';
import {EDITOR_STORY} from '../scenes/EditorDemo';

const W = 1920;
const H = 1080;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const lerp = (a: number, b: number, p: number) => a + (b - a) * p;

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

// ---------------------------------------------------------------- 真组件定格

/** 消息：第三轮刚出结果 */
const MsgView: React.FC = () => <ContextCompare state={MSG_STORY.state(300)} time={300} />;

/** 流：图已经走完一遍 */
const FlowViewSnap: React.FC = () => <FlowView state={FLOW_STORY.state(520)} time={520} />;

/** 策略总览 */
const boardSnap = BOARD_STORY.state(420).board;

/** 策略编辑 */
const EditorView: React.FC = () => <PolicyEditor state={EDITOR_STORY.state(500)} time={500} />;

/** 一次调用过链 */
const runSnap = POLICY_STORY.state(560).run;

/**
 * 把 1920×1080 的画面缩到 w 宽，居中摆在一个框里。
 * 组件本身按 1920×1080 设计，缩完还是原样，只是变小。
 */
const Fit: React.FC<{w: number; children: React.ReactNode}> = ({w, children}) => {
  const k = w / W;
  return (
    <div
      style={{
        width: w,
        height: H * k,
        position: 'relative',
        overflow: 'hidden',
        borderRadius: 12,
        border: `1px solid ${COLOR.border}`,
        background: COLOR.bg,
      }}
    >
      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          width: W,
          height: H,
          transform: `scale(${k.toFixed(4)})`,
          transformOrigin: '0 0',
        }}
      >
        <div
          style={{
            position: 'absolute',
            inset: 0,
            background: COLOR.bg,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          {children}
        </div>
      </div>
    </div>
  );
};

/** 全屏铺一层组件，给 clip 类转场用 */
const Full: React.FC<{children: React.ReactNode}> = ({children}) => (
  <div
    style={{
      position: 'absolute',
      inset: 0,
      background: COLOR.bg,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
    }}
  >
    {children}
  </div>
);

// ---------------------------------------------------------------- 八种切法

export type Idea = {
  name: string;
  hint: string;
  render: (p: number, t: number) => React.ReactNode;
};

/** ① 因果接力：一根线从消息长出去，策略在线的末端长出来 */
const relay: Idea = {
  name: '因果接力',
  hint: '消息里的那条调用 → 线段自己长过去 → 策略在这头长出来',
  render: (p) => {
    const grow = clamp01(p / 0.55);
    const x2 = lerp(880, 1200, grow);
    const show = clamp01((p - 0.42) / 0.4);
    return (
      <>
        <div style={{position: 'absolute', inset: 0, background: COLOR.bg}} />

        <div style={{position: 'absolute', left: 70, top: 300}}>
          <Fit w={780}>
            <MsgView />
          </Fit>
        </div>

        <svg width={W} height={H} style={{position: 'absolute', inset: 0}}>
          <path
            d={`M 868 540 L ${x2} 540`}
            stroke={COLOR.accentWarm}
            strokeWidth={3}
            fill="none"
            strokeDasharray="10 12"
          />
          <circle cx={x2} cy={540} r={6} fill={COLOR.accentWarm} />
        </svg>

        <div
          style={{
            position: 'absolute',
            left: 1210,
            top: 300,
            opacity: show,
            transform: `translateX(${(1 - show) * 46}px)`,
          }}
        >
          <Fit w={640}>{runSnap ? <PolicyPipeline run={runSnap} time={560} /> : null}</Fit>
        </div>
      </>
    );
  },
};

/** ② 层层追问：消息 → 总览 → 编辑 → 那一行，每级都从上一级的窗口里长出来 */
const zoomChain: Idea = {
  name: '层层追问',
  hint: '四个真组件，一级比一级近；每级都从上一级的窗口原位展开',
  render: (p) => {
    const a = clamp01(p / 0.32);
    const b = clamp01((p - 0.31) / 0.32);
    const c = clamp01((p - 0.62) / 0.3);
    const d = clamp01((p - 0.88) / 0.12);

    const box = (r: number[], q: number) =>
      `inset(${lerp(r[0], 0, q)}% ${lerp(r[1], 0, q)}% ${lerp(r[2], 0, q)}% ${lerp(r[3], 0, q)}%)`;

    return (
      <>
        <Full>
          <MsgView />
        </Full>

        <div style={{position: 'absolute', inset: 0, clipPath: box([34, 26, 34, 26], a)}}>
          <Full>{boardSnap ? <PolicyBoard board={boardSnap} time={420} /> : null}</Full>
        </div>

        <div style={{position: 'absolute', inset: 0, clipPath: box([38, 22, 32, 22], b)}}>
          <Full>
            <EditorView />
          </Full>
        </div>

        <div
          style={{
            position: 'absolute',
            inset: 0,
            clipPath: box([48, 26, 36, 26], c),
            background: COLOR.bg,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 62,
              color: COLOR.accentRed,
              whiteSpace: 'pre',
              opacity: d > 0 ? 1 : 0.9,
            }}
          >
            if cmd:match("rm%s+%-rf")
          </div>
        </div>
      </>
    );
  },
};

/** ③ 变量对照：两个真面板同框，只差一个开关 */
const toggle: Idea = {
  name: '变量对照',
  hint: '同一个工具的两份配置，唯一的差别是 auto_run',
  render: (p) => {
    const q = clamp01((p - 0.2) / 0.4);
    const left = boardSnap;
    const right = left
      ? {
          ...left,
          tools: left.tools.map((t) =>
            t.tool === 'fs.run_command' ? {...t, autoRun: true} : t,
          ),
        }
      : undefined;

    return (
      <div style={{position: 'absolute', inset: 0, background: COLOR.bg}}>
        <div style={{position: 'absolute', left: 40, top: 226}}>
          <div style={{fontSize: 22, color: COLOR.textFaint, marginBottom: 10, marginLeft: 4}}>
            auto_run 关 · 走白名单
          </div>
          <Fit w={900}>{left ? <PolicyBoard board={left} time={420} /> : null}</Fit>
        </div>

        <div
          style={{
            position: 'absolute',
            left: 980,
            top: 226,
            opacity: q,
            transform: `translateX(${(1 - q) * 40}px)`,
          }}
        >
          <div style={{fontSize: 22, color: COLOR.accentWarm, marginBottom: 10, marginLeft: 4}}>
            auto_run 开 · 走黑名单
          </div>
          <Fit w={900}>{right ? <PolicyBoard board={right} time={420} /> : null}</Fit>
        </div>

        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 96,
            textAlign: 'center',
            fontSize: 26,
            color: COLOR.textDim,
            opacity: clamp01((p - 0.5) / 0.3),
          }}
        >
          工具、脚本、顺序都没动，只拨了这一个开关
        </div>
      </div>
    );
  },
};

/** ④ 减法聚焦：整张表推近，只留那一行 */
const subtract: Idea = {
  name: '减法聚焦',
  hint: '总览整体推近并压暗，一束框收在 run_command 那一行',
  render: (p) => {
    const q = clamp01(p / 0.75);
    return (
      <div style={{position: 'absolute', inset: 0, background: COLOR.bg, overflow: 'hidden'}}>
        <div
          style={{
            position: 'absolute',
            left: 960,
            top: 540,
            transform: `translate(-50%, -50%) scale(${(1 + q * 0.5).toFixed(3)})`,
            opacity: 1 - q * 0.35,
          }}
        >
          <Fit w={1500}>{boardSnap ? <PolicyBoard board={boardSnap} time={420} /> : null}</Fit>
        </div>

        <div
          style={{
            position: 'absolute',
            left: lerp(210, 150, q),
            top: lerp(452, 236, q),
            width: lerp(1500, 1620, q),
            height: lerp(82, 610, q),
            borderRadius: 12,
            border: `2px solid ${rgba(COLOR.accentWarm, q)}`,
            boxShadow: `0 0 ${q * 60}px ${rgba(COLOR.accentWarm, q * 0.25)}`,
          }}
        />
      </div>
    );
  },
};

/** ⑤ 问题先行：先让观众带着问题，答案从问题下面长出来 */
const question: Idea = {
  name: '问题先行',
  hint: '先出一行问题停住；策略编辑从问题下面纵向展开',
  render: (p) => {
    const qa = clamp01(p / 0.3);
    const out = clamp01((p - 0.44) / 0.24);
    const aw = clamp01((p - 0.5) / 0.5);
    return (
      <div style={{position: 'absolute', inset: 0, background: COLOR.bg, overflow: 'hidden'}}>
        <div
          style={{
            position: 'absolute',
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontSize: 54,
            color: COLOR.text,
            opacity: qa * (1 - out),
            transform: `translateY(${-out * 240}px) scale(${1 - out * 0.35})`,
          }}
        >
          那谁来保证它不会乱删？
        </div>

        <div
          style={{
            position: 'absolute',
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            opacity: aw,
            transform: `scaleY(${(0.12 + aw * 0.88).toFixed(3)})`,
          }}
        >
          <EditorView />
        </div>

        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: H / 2 - 1,
            height: 2,
            background: COLOR.accentWarm,
            boxShadow: `0 0 18px ${COLOR.accentWarm}`,
            opacity: (1 - aw) * out,
          }}
        />
      </div>
    );
  },
};

/** ⑥ 并置同框：左消息右流，扫描线扫到哪，两边同时亮 */
const split: Idea = {
  name: '并置同框',
  hint: '不切镜头：消息和流同框，一条扫描线对齐它们',
  render: (p) => (
    <div style={{position: 'absolute', inset: 0, background: COLOR.bg, overflow: 'hidden'}}>
      <div style={{position: 'absolute', left: 30, top: 90, fontSize: 22, color: COLOR.textFaint}}>
        消息
      </div>
      <div style={{position: 'absolute', left: 990, top: 90, fontSize: 22, color: COLOR.accentPurple}}>
        流
      </div>

      <div style={{position: 'absolute', left: 30, top: 130}}>
        <Fit w={900}>
          <MsgView />
        </Fit>
      </div>

      <div style={{position: 'absolute', left: 990, top: 130}}>
        <Fit w={900}>
          <FlowViewSnap />
        </Fit>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: lerp(130, 636, p),
          height: 2,
          background: COLOR.accentWarm,
          boxShadow: `0 0 24px ${COLOR.accentWarm}`,
          opacity: 0.9,
        }}
      />
    </div>
  ),
};

/** ⑦ 倒带回放：内容倒着收回去，再正着重放一遍 */
const rewind: Idea = {
  name: '倒带回放',
  hint: '用观众的记忆：编辑器倒放一遍，第二遍看的是另一处',
  render: (p) => {
    const back = clamp01(p / 0.45);
    const fwd = clamp01((p - 0.5) / 0.5);
    const cut = Math.max(0, 1 - (1 - back) * (1 - back)) * 0.9 - fwd * 0.9;

    return (
      <div style={{position: 'absolute', inset: 0, background: COLOR.bg}}>
        <div
          style={{
            position: 'absolute',
            left: 210,
            top: 170,
            clipPath: `inset(0 ${Math.max(0, cut) * 100}% 0 0)`,
          }}
        >
          <Fit w={1500}>
            <EditorView />
          </Fit>
        </div>

        <div
          style={{
            position: 'absolute',
            left: 70,
            top: 80,
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            opacity: p < 0.5 ? 1 : 0.3,
          }}
        >
          <span style={{fontSize: 26, color: COLOR.accentWarm, fontFamily: FONT.mono}}>◀◀</span>
          <span style={{fontSize: 22, color: COLOR.textFaint}}>3 秒前</span>
        </div>
      </div>
    );
  },
};

/** ⑧ 尺度连续：四个真组件一层层套，镜头一级级推下去 */
const nest: Idea = {
  name: '尺度连续',
  hint: '消息 → 总览 → 编辑 → 那一行，四级真组件逐级推近',
  render: (p) => {
    const k = Math.min(3, Math.floor(p * 4));
    const local = clamp01(p * 4 - k);
    const scale = lerp(1, 2.1, local);

    const views = [<MsgView key="a" />, boardSnap ? <PolicyBoard key="b" board={boardSnap} time={420} /> : null, <EditorView key="c" />, null];

    return (
      <div style={{position: 'absolute', inset: 0, background: COLOR.bg, overflow: 'hidden'}}>
        {views.slice(0, 3).map((v, i) => {
          const on = i === k;
          const done = i < k;
          return (
            <div
              key={i}
              style={{
                position: 'absolute',
                inset: 0,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                opacity: on ? 1 : done ? 0 : 0.28,
                transform: on ? `scale(${scale.toFixed(3)})` : 'scale(1)',
              }}
            >
              {v}
            </div>
          );
        })}

        <div
          style={{
            position: 'absolute',
            left: 80,
            top: 70,
            fontSize: 24,
            color: COLOR.textFaint,
            fontFamily: FONT.mono,
          }}
        >
          {['消息', '策略总览', '策略编辑', '一行 Lua'][k]} · {k + 1}/4
        </div>
      </div>
    );
  },
};

export const IDEA_LIST: Idea[] = [relay, zoomChain, toggle, subtract, question, split, rewind, nest];
