// 一个文件，一个 demo：镜头跟着动作走。
//
// 消息在正中，其余八块围成一圈（上排三块、中排两块、下排三块），彼此隔开 400。
// 每块就是一屏 1920×1080，里面装的是真组件（不是示意图），
// 视野恒定 = 恰好一屏，镜头只平移、从不拉远。
//
// 讲法像拍羽毛球：动作从这一块发出，飞向下一块，镜头追过去；
// 到达的那一块才开始变。任何时刻画面里只有一块，只有一处动。

import React from 'react';
import {AbsoluteFill, Easing, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {SceneCaption} from '../components/SceneCaption';
import {ContextCompare} from '../components/ContextCompare';
import {FlowView} from '../components/FlowView';
import {ModeBar} from '../components/ModeBar';
import {ContextStack} from '../components/ContextStack';
import {PolicyPipeline} from '../components/PolicyPipeline';
import {PolicyBoard} from '../components/PolicyBoard';
import {PolicyEditor} from '../components/PolicyEditor';
import {VSCodePanel} from '../components/VSCodePanel';
import {FrontendBridge} from '../components/FrontendBridge';
import {BOARD_DEMO_FRAMES, BOARD_STORY} from './BoardDemo';
import {EDITOR_DEMO_FRAMES, EDITOR_STORY} from './EditorDemo';
import {VSCODE_DEMO_FRAMES, VSCODE_STORY} from './VSCodeDemo';
import {BRIDGE_CAM, BRIDGE_DEMO_FRAMES, BRIDGE_STORY} from './BridgeDemo';
import {
  CTX_STORY,
  FLOW_STORY,
  MODE_STORY,
  MSG_STORY,
  POLICY_STORY,
} from './travelFlows';
import {HOLD_FRAMES} from '../timing';

// ---------------------------------------------------------------- 画布

const CELL_W = 1920;
const CELL_H = 1080;
const GAP = 400;

/** 整张画布的大小：3 列 3 行 —— 消息占正中，其余四块占上下左右 */
const WORLD_W = 3 * (CELL_W + GAP) - GAP;
const WORLD_H = 3 * (CELL_H + GAP) - GAP;

/** 一拍多少帧 */
const DUR = 96;

/** 一拍里动作占的比例，剩下的帧数定住不动（统一停顿） */
const MOVE = (DUR - HOLD_FRAMES) / DUR;

/** 视野比一块大一圈：四周留出 120 的背景，卡片不贴边 */
const NEAR = 0.9;

/** 拉远：退到刚好看得见相邻的块 */
const FAR = 0.52;

/** 整拍只有一条曲线：位置和缩放都由它派生，天然同相。前段陡 = 先走，后段缓 = 停得住 */
const CURVE = Easing.bezier(0.38, 0, 0.18, 1);

type ZoneKey =
  | 'msg'
  | 'policy'
  | 'ctx'
  | 'flow'
  | 'mode'
  | 'board'
  | 'editor'
  | 'vscode'
  | 'bridge';

type Zone = {
  title: string;
  sub: string;
  tone: string;
  x: number;
  y: number;
};

/** 原点在正中：-1 = 左 / 上，0 = 中间，1 = 右 / 下 */
const col = (i: number) => (i + 1) * (CELL_W + GAP);
const row = (i: number) => (i + 1) * (CELL_H + GAP);

const ZONES: Record<ZoneKey, Zone> = {
  msg: {title: '消息', sub: '是什么 · 在做什么', tone: COLOR.textDim, x: col(0), y: row(0)},

  board: {title: '策略总览', sub: '一个模式的全部工具', tone: COLOR.accentRed, x: col(-1), y: row(-1)},
  vscode: {title: '编辑器插件', sub: '看文件 · 改动等你确认', tone: COLOR.accent, x: col(0), y: row(-1)},
  bridge: {title: '业务系统', sub: '表单和按钮也是工具', tone: COLOR.accentWarm, x: col(1), y: row(-1)},

  editor: {title: '策略编辑', sub: '一条策略就是一段 Lua', tone: COLOR.accentRed, x: col(-1), y: row(0)},
  ctx: {title: '上下文栈', sub: '一轮轮沉淀成块', tone: COLOR.accentGreen, x: col(1), y: row(0)},

  flow: {title: '流', sub: '消息从这里被产生', tone: COLOR.accentPurple, x: col(-1), y: row(1)},
  mode: {title: '模式', sub: '决定它能用哪些工具', tone: COLOR.accentPurple, x: col(0), y: row(1)},
  policy: {title: '策略执行', sub: '每次调用都要过一遍', tone: COLOR.accentRed, x: col(1), y: row(1)},
};

/**
 * 镜头的一段：要么「飞过去」，要么「停在某块上」。
 * 飞过去固定一拍；停多久由那一块自己的内容长度决定 —— 不砍它的戏。
 */
type Seg =
  | {kind: 'move'; from: ZoneKey; to: ZoneKey; dur: number; note: string}
  | {kind: 'stay'; zone: ZoneKey; dur: number};

const SEGMENTS: Seg[] = [
  {kind: 'move', from: 'msg', to: 'policy', dur: DUR, note: '它要调一个工具 —— 先把参数递过去'},
  {kind: 'move', from: 'policy', to: 'msg', dur: DUR, note: '裁决回来，落在这条消息下面'},
  {kind: 'move', from: 'msg', to: 'ctx', dur: DUR, note: '这一轮结束，整轮沉进上下文'},
  {kind: 'move', from: 'ctx', to: 'msg', dur: DUR, note: '压过头就只剩摘要，细节回不来了'},
  {kind: 'move', from: 'msg', to: 'flow', dur: DUR, note: '再往上追：这条消息是谁放的'},
  {kind: 'move', from: 'flow', to: 'msg', dur: DUR, note: '流推进一格，又有一条进来'},

  {kind: 'move', from: 'msg', to: 'board', dur: DUR, note: '一个模式就是一个工具集，每个工具单独挂策略'},
  {kind: 'stay', zone: 'board', dur: BOARD_DEMO_FRAMES},
  {kind: 'move', from: 'board', to: 'editor', dur: DUR, note: '点开一条 —— 策略本体是一段 Lua'},
  {kind: 'stay', zone: 'editor', dur: EDITOR_DEMO_FRAMES},
  {kind: 'move', from: 'editor', to: 'vscode', dur: DUR, note: '读写文件不用另开窗口，就在你正在用的编辑器里'},
  {kind: 'stay', zone: 'vscode', dur: VSCODE_DEMO_FRAMES},
  {kind: 'move', from: 'vscode', to: 'bridge', dur: DUR, note: '也能直接落进业务系统的表单'},
  {kind: 'stay', zone: 'bridge', dur: BRIDGE_DEMO_FRAMES},
  {kind: 'move', from: 'bridge', to: 'msg', dur: DUR, note: '一圈走完，回到消息本身'},
];

/** 每段起始帧 */
const STARTS: number[] = [];
/** 每块「开讲」的帧：镜头落到它身上的那一刻 */
const ZONE_START = {} as Record<ZoneKey, number>;

let ACC = 0;
for (const seg of SEGMENTS) {
  STARTS.push(ACC);
  if (seg.kind === 'move') ZONE_START[seg.to] = ACC + seg.dur;
  else ZONE_START[seg.zone] = ACC;
  ACC += seg.dur;
}

export const TRAVEL_DEMO_FRAMES = ACC;

const centerX = (k: ZoneKey) => ZONES[k].x + CELL_W / 2;
const centerY = (k: ZoneKey) => ZONES[k].y + CELL_H / 2;

const rx = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

/** 这一帧落在哪一段 */
const segAt = (t: number) => {
  let i = 0;
  for (let k = 0; k < SEGMENTS.length; k++) if (STARTS[k] <= t) i = k;
  const seg = SEGMENTS[i];
  const local = Math.max(0, Math.min(seg.dur - 1, t - STARTS[i]));
  return {i, seg, local};
};

/**
 * 镜头：整拍只有一条曲线。
 *
 * q = CURVE(p) 是唯一的进度；位置按 q 走，
 * 缩放是 q 的副产物 —— 4q(1-q) 是钟形，峰值必然落在 q=0.5，
 * 也就是平移的正中。两条动作同源同相，不存在错位。
 */
const camAt = (t: number) => {
  const {seg, local} = segAt(t);

  // 停住的段：纹丝不动，把时间全留给这一块自己演
  if (seg.kind === 'stay') {
    return {cx: centerX(seg.zone), cy: centerY(seg.zone), s: NEAR};
  }

  const p = local / (seg.dur - 1);

  // 一拍拆两段：前 MOVE 走完动作，后 HOLD 定住不动 —— 留给观众理解
  const q = CURVE(Math.min(1, p / MOVE));
  const s = NEAR + (FAR - NEAR) * 4 * q * (1 - q);

  return {
    cx: centerX(seg.from) + (centerX(seg.to) - centerX(seg.from)) * q,
    cy: centerY(seg.from) + (centerY(seg.to) - centerY(seg.from)) * q,
    s,
  };
};

/** 落稳的那一帧：动作段走完、开始定住 */
const ARRIVE = (() => {
  for (let i = 0; i < DUR; i++) {
    if (CURVE(Math.min(1, i / (DUR - 1) / MOVE)) >= 0.995) return i;
  }
  return DUR - 1;
})();

/** 当前镜头是不是停在这一块上 */
const isHere = (k: ZoneKey, t: number) => {
  const {seg, local} = segAt(t);
  if (seg.kind === 'stay') return seg.zone === k;
  return (local < ARRIVE ? seg.from : seg.to) === k;
};

// ---------------------------------------------------------------- 块

/** 这一块自己的时间：镜头落到它身上那一刻算 0 */
const Local = (t: number, k: ZoneKey) => Math.max(0, t - ZONE_START[k]);

const Body: React.FC<{k: ZoneKey; t: number}> = ({k, t}) => {
  if (k === 'msg') {
    return (
      <div style={{height: '100%'}}>
        <ContextCompare state={MSG_STORY.state(t)} time={t} />
      </div>
    );
  }

  if (k === 'flow') {
    const s = FLOW_STORY.state(t);
    return (
      <div style={{height: '100%', width: '100%', position: 'relative'}}>
        <div
          style={{
            position: 'absolute',
            left: 40,
            top: 16,
            transform: 'scale(1.35)',
            transformOrigin: 'left top',
          }}
        >
          <FlowView state={s} time={t} />
        </div>
      </div>
    );
  }

  if (k === 'mode') {
    const s = MODE_STORY.state(t);
    return (
      <div style={{width: '100%', paddingTop: 24}}>
        <ModeBar state={s} time={t} gap={30} />
      </div>
    );
  }

  if (k === 'ctx') {
    const s = CTX_STORY.state(t);
    return (
      <div style={{height: '100%', paddingTop: 28, paddingLeft: 200}}>
        <ContextStack state={s} time={t} width={860} />
      </div>
    );
  }

  if (k === 'board') {
    const s = Local(t, 'board');
    const st = BOARD_STORY.state(s);
    return (
      <div
        style={{
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        {st.board ? <PolicyBoard board={st.board} time={s} focus={st.focus} /> : null}
      </div>
    );
  }

  if (k === 'editor') {
    const s = Local(t, 'editor');
    return (
      <div
        style={{
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: 'scale(0.94)',
        }}
      >
        <PolicyEditor state={EDITOR_STORY.state(s)} time={s} />
      </div>
    );
  }

  if (k === 'vscode') {
    const s = Local(t, 'vscode');
    return (
      <div
        style={{
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <VSCodePanel state={VSCODE_STORY.state(s)} time={s} />
      </div>
    );
  }

  if (k === 'bridge') {
    const s = Local(t, 'bridge');
    return (
      <div
        style={{
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <FrontendBridge state={BRIDGE_STORY.state(s)} time={s} camera={BRIDGE_CAM} />
      </div>
    );
  }

  // policy
  const p = POLICY_STORY.state(t);
  return (
    <div style={{height: '100%', width: '100%'}}>
      {p.run ? (
        <PolicyPipeline run={p.run} time={t} />
      ) : (
        <div style={{paddingTop: 40, fontSize: 26, color: COLOR.textFaint}}>等待调用</div>
      )}
    </div>
  );
};

const Panel: React.FC<{k: ZoneKey; t: number}> = ({k, t}) => {
  const z = ZONES[k];
  const here = isHere(k, t);
  const born = interpolate(t, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <div
      style={{
        position: 'absolute',
        left: z.x,
        top: z.y,
        width: CELL_W,
        height: CELL_H,
        borderRadius: 20,
        background: COLOR.bgSoft,
        border: `2px solid ${here ? rx(z.tone, 0.65) : COLOR.border}`,
        boxShadow: here ? `0 0 90px ${rx(z.tone, 0.18)}` : 'none',
        padding: 44,
        display: 'flex',
        flexDirection: 'column',
        gap: 16,
        opacity: born,
      }}
    >
      <div style={{display: 'flex', alignItems: 'baseline', gap: 16}}>
        <span style={{fontSize: 40, fontWeight: 700, color: COLOR.text}}>{z.title}</span>
        <span style={{fontSize: 24, color: COLOR.textFaint}}>{z.sub}</span>
      </div>
      <div
        style={{
          flex: 1,
          display: 'flex',
          flexDirection: 'column',
          gap: 12,
          paddingTop: 8,
          overflow: 'hidden',
        }}
      >
        <Body k={k} t={t} />
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 场景

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const TravelDemo: React.FC = () => {
  const t = useCurrentFrame();
  const {cx, cy, s} = camAt(t);
  const {seg, local} = segAt(t);

  // 字幕：飞行途中播「要去哪」，停住时播那一块自己的旁白。
  // 停住时那几块各自有自己的 story，淡入交给 SceneCaption 算（传 story 就行）
  const zoneStory =
    seg.kind === 'move'
      ? undefined
      : seg.zone === 'board'
        ? BOARD_STORY
        : seg.zone === 'editor'
          ? EDITOR_STORY
          : seg.zone === 'vscode'
            ? VSCODE_STORY
            : BRIDGE_STORY;
  const caption =
    zoneStory ? zoneStory.note(local) : seg.kind === 'move' ? seg.note : '';

  // 世界层往左上挪，让 (cx, cy) 落在画面正中
  const tx = -(cx - 960 / s);
  const ty = -(cy - 540 / s);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, fontFamily: FONT.family}}>
      <div style={{position: 'absolute', inset: 0, overflow: 'hidden'}}>
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            transformOrigin: '0 0',
            transform: `scale(${s}) translate(${Math.round(tx)}px, ${Math.round(ty)}px)`,
          }}
        >
          {/* 连线：从一块的边缘拉到另一块，块本身盖住中间那段 */}
          <svg
            width={WORLD_W}
            height={WORLD_H}
            style={{position: 'absolute', left: 0, top: 0, pointerEvents: 'none'}}
          >
            {seg.kind === 'move'
              ? (() => {
                  const tone = ZONES[seg.to].tone;
                  const x1 = centerX(seg.from);
                  const y1 = centerY(seg.from);
                  const x2 = centerX(seg.to);
                  const y2 = centerY(seg.to);
                  return (
                    <g>
                      <line
                        x1={x1}
                        y1={y1}
                        x2={x2}
                        y2={y2}
                        stroke={rx(tone, 0.5)}
                        strokeWidth={3}
                        strokeDasharray="10 16"
                        strokeDashoffset={-t * 4}
                      />
                      <line
                        x1={x1}
                        y1={y1}
                        x2={x2}
                        y2={y2}
                        stroke={tone}
                        strokeWidth={5}
                        strokeDasharray="60 600"
                        strokeDashoffset={-t * 8}
                        strokeLinecap="round"
                      />
                    </g>
                  );
                })()
              : null}
          </svg>

          {(Object.keys(ZONES) as ZoneKey[]).map((k) => (
            <Panel key={k} k={k} t={t} />
          ))}
        </div>
      </div>

      {/* 字幕：统一走 SceneCaption（自带底色渐变，压住底下的面板） */}
      {zoneStory ? (
        <SceneCaption story={zoneStory} frame={local} />
      ) : (
        <SceneCaption text={caption} />
      )}
    </AbsoluteFill>
  );
};
