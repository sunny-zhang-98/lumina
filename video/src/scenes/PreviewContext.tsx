// 预览 5/5：手动上下文管理 —— 删、简写、保留，一条条由你决定。
//
// 用聊天气泡演一段真对话：3 轮，左边是助手，右边是你。
// 操作都在气泡旁边的按钮上，由「手指」点下去（模拟人在操作）：
//   ① 点轮 1 用户消息上的「删除」→ 整轮塌成「此处删除 1 轮 · 2 条消息」
//   ② 点轮 2 用户消息上的「简写」→ 整轮塌成「此处简写 1 轮 · 3 条消息」
//   ③ 点轮 3 助手消息上的「简写」→ 单条变「此处简写 1 条消息」
//   ④ 点轮 3 用户消息上的「保留」→ 绿框 + 保留标签
//
// 颜色只从 theme.ts 出；动画只有 opacity + 整像素位移 + 整像素高度。

import React from 'react';
import {useCurrentFrame} from 'remotion';
import {COLOR} from '../theme';
import {hexA, PreviewShell, ease, rise} from '../components/PreviewShell';

// 230 → 243：多停 13 帧。
// 为什么：main 主题段（OpeningDemo 起）的起点要落在 BGM 鼓点网格（15 帧）
// 上，不然 main 段里所有「关键 cue 踩点」都会整体差 2 帧。preview 段
// 末尾多停 13 帧，main 段起点 1307 → 1320（15 的倍数）。
// 这 13 帧是画面静止的停顿 —— 不影响任何分镜内容。
export const PREVIEW_CONTEXT_FRAMES = 243;

const BUBBLE_H = 44;
const GAP = 10;
/** 手指：6 帧淡入到位 → 晃 14 帧 → 按下（动作生效） */
const ACT = 20;

type Row = {id: string; who: 'user' | 'ai'; text: string};
type Turn = {id: string; user: string; ai: string[]};
type Op = {
  kind: 'del-turn' | 'sum-turn' | 'sum-msg' | 'keep';
  target: string;
  at: number;
  label: string;
  text?: string;
};

const TURNS: Turn[] = [
  {id: 't1', user: '帮我看看这个报错', ai: ['grep -rn "ERR_" src/  →  3 处命中']},
  {
    id: 't2',
    user: '先确认是配置还是代码',
    ai: ['确认是配置：端口写错了', '我改一下，顺手跑检查'],
  },
  {id: 't3', user: '端口是 8080，不是 8081', ai: ['改好了，检查全绿']},
];

const ROWS: Row[] = TURNS.flatMap((t) => [
  {id: `${t.id}.user`, who: 'user' as const, text: t.user},
  ...t.ai.map((text, i) => ({id: `${t.id}.ai.${i}`, who: 'ai' as const, text})),
]);

const ORDER = new Map(ROWS.map((r, i) => [r.id, i]));

const OPS: Op[] = [
  {kind: 'del-turn', target: 't1', at: 30, label: '删除', text: '此处删除 1 轮 · 2 条消息'},
  {kind: 'sum-turn', target: 't2', at: 74, label: '简写', text: '此处简写 1 轮 · 3 条消息'},
  {kind: 'sum-msg', target: 't3.ai.0', at: 118, label: '简写', text: '此处简写 1 条消息'},
  {kind: 'keep', target: 't3.user', at: 162, label: '保留'},
];

const toneOf = (op: Op) =>
  op.kind === 'del-turn'
    ? COLOR.accentRed
    : op.kind === 'keep'
      ? COLOR.accentGreen
      : COLOR.accent;

// ---------------------------------------------------------------- 手指

const Finger: React.FC<{d: number; at: number}> = ({d, at}) => {
  const local = d - at;
  if (local < 0) return null;

  const show = ease(local / 6);
  // 单击：按下那一下整体缩小再弹回
  const press = ease(local / 10) - ease((local - 14) / 12);
  const scale = 1 - 0.18 * press;
  const ring = local >= 6 && local < 20 ? (local - 6) / 14 : 0;

  return (
    <div
      style={{
        position: 'absolute',
        left: -18,
        top: 2,
        opacity: show,
        transform: `scale(${scale.toFixed(3)})`,
        transformOrigin: '50% 30%',
        pointerEvents: 'none',
      }}
    >
      {ring > 0 ? (
        <div
          style={{
            position: 'absolute',
            left: -6,
            top: -2,
            width: 30,
            height: 30,
            borderRadius: '50%',
            border: `2px solid ${COLOR.accentWarm}`,
            opacity: (1 - ring) * 0.8,
          }}
        />
      ) : null}
      <svg
        width={26}
        height={32}
        viewBox="0 0 24 30"
        style={{filter: `drop-shadow(0 2px 4px ${COLOR.shadowStrong})`}}
      >
        <path
          d="M6 2 L6 19.6 L10.2 15.6 L12.9 21.5 L15.4 20.3 L12.7 14.5 L18.2 14.5 Z"
          fill={COLOR.text}
          stroke={COLOR.bgSoft}
          strokeWidth={1.1}
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
};

// ---------------------------------------------------------------- 操作按钮

const ActionButton: React.FC<{op: Op; d: number}> = ({op, d}) => {
  const local = d - op.at;
  const show = ease((local + 8) / 8);
  const hot = local >= 0 && local < ACT + 8;
  const tone = toneOf(op);

  return (
    <div
      style={{
        position: 'relative',
        display: 'flex',
        alignItems: 'center',
        height: BUBBLE_H,
        opacity: show,
      }}
    >
      <span
        style={{
          fontSize: 15,
          lineHeight: '20px',
          color: tone,
          border: `1px solid ${hot ? tone : hexA(tone, 0.45)}`,
          background: hot ? hexA(tone, 0.18) : hexA(tone, 0.07),
          borderRadius: 7,
          padding: '3px 11px',
          whiteSpace: 'nowrap',
        }}
      >
        {op.label}
      </span>
      <Finger d={d} at={op.at} />
    </div>
  );
};

// ---------------------------------------------------------------- 一条消息

const RowView: React.FC<{r: Row; d: number}> = ({r, d}) => {
  // 整轮操作（目标写成 turn id）挂在那一轮的用户消息上
  const turnId = r.id.split('.')[0];
  const op = OPS.find(
    (o) => o.target === r.id || (r.who === 'user' && o.target === turnId),
  );
  const idx = ORDER.get(r.id) ?? 0;
  const enter = ease((d - idx * 3) / 12);

  const act = op ? ease((d - op.at - ACT) / (op.kind === 'keep' ? 12 : 16)) : 0;
  const sum = op?.kind === 'sum-msg' ? act : 0;
  const keep = op?.kind === 'keep' ? act : 0;
  const user = r.who === 'user';

  return (
    <div style={{display: 'flex', width: '100%'}}>
      <div
        style={{
          display: 'flex',
          flex: 1,
          alignItems: 'center',
          gap: 10,
          flexDirection: user ? 'row-reverse' : 'row',
          opacity: enter,
          transform: rise(enter, 6),
        }}
      >
        <div style={{position: 'relative', height: BUBBLE_H}}>
          {/* 气泡本体 */}
          <div
            style={{
              height: BUBBLE_H,
              boxSizing: 'border-box',
              display: 'flex',
              alignItems: 'center',
              gap: 10,
              padding: '0 18px',
              borderRadius: 14,
              fontSize: 20,
              background: user ? COLOR.bubbleUser : COLOR.bubbleAI,
              border: `${keep > 0.5 ? 2 : 1}px solid ${
                keep > 0.5
                  ? COLOR.accentGreen
                  : user
                    ? COLOR.bubbleUserBorder
                    : COLOR.bubbleAIBorder
              }`,
              color: COLOR.text,
              opacity: 1 - sum,
              whiteSpace: 'nowrap',
            }}
          >
            {r.text}
            {op?.kind === 'keep' ? (
              <span
                style={{
                  fontSize: 15,
                  color: COLOR.accentGreen,
                  border: `1px solid ${hexA(COLOR.accentGreen, 0.6)}`,
                  background: hexA(COLOR.accentGreen, 0.14),
                  borderRadius: 6,
                  padding: '2px 10px',
                  opacity: keep,
                }}
              >
                保留
              </span>
            ) : null}
          </div>

          {/* 简写后同尺寸的块 */}
          {sum > 0 && op?.text ? (
            <div
              style={{
                position: 'absolute',
                left: 0,
                top: 0,
                height: BUBBLE_H,
                boxSizing: 'border-box',
                display: 'flex',
                alignItems: 'center',
                padding: '0 16px',
                borderRadius: 12,
                border: `1px dashed ${COLOR.accent}`,
                background: hexA(COLOR.accent, 0.08),
                fontSize: 18,
                color: COLOR.accent,
                opacity: sum,
                whiteSpace: 'nowrap',
              }}
            >
              {op.text}
            </div>
          ) : null}
        </div>

        {op ? <ActionButton op={op} d={d} /> : null}
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 一整轮

const TurnView: React.FC<{t: Turn; d: number}> = ({t, d}) => {
  const op = OPS.find((o) => o.target === t.id && o.kind !== 'keep');
  const c = op ? ease((d - op.at - ACT) / 18) : 0;

  const rows = ROWS.filter((r) => r.id.startsWith(t.id + '.'));
  const fullH = rows.length * BUBBLE_H + (rows.length - 1) * GAP;
  const h = fullH + (BUBBLE_H - fullH) * c;
  const tone = op ? toneOf(op) : COLOR.accent;

  return (
    <div style={{position: 'relative', height: Math.round(h), overflow: 'hidden'}}>
      <div style={{display: 'flex', flexDirection: 'column', gap: GAP, opacity: 1 - c}}>
        {rows.map((r) => (
          <RowView key={r.id} r={r} d={d} />
        ))}
      </div>

      {op?.text ? (
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            height: BUBBLE_H,
            boxSizing: 'border-box',
            display: 'flex',
            alignItems: 'center',
            padding: '0 16px',
            borderRadius: 12,
            border: `1px dashed ${tone}`,
            background: hexA(tone, 0.08),
            fontSize: 18,
            color: tone,
            opacity: c,
            whiteSpace: 'nowrap',
          }}
        >
          {op.text}
        </div>
      ) : null}
    </div>
  );
};

// ---------------------------------------------------------------- 场景

const Chat: React.FC<{d: number}> = ({d}) => {
  const cap = ease((d - 202) / 14);

  return (
    <div style={{display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 22}}>
      <div
        style={{
          width: 800,
          borderRadius: 16,
          border: `1px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            height: 44,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '0 20px',
            borderBottom: `1px solid ${COLOR.border}`,
            background: COLOR.surface2,
            fontSize: 18,
            color: COLOR.textDim,
          }}
        >
          <span>上下文 · 本次会话</span>
          <span style={{fontSize: 15, color: COLOR.textFaint}}>3 轮 · 7 条消息</span>
        </div>

        <div style={{padding: '18px 22px', display: 'flex', flexDirection: 'column', gap: 16}}>
          {TURNS.map((t) => (
            <TurnView key={t.id} t={t} d={d} />
          ))}
        </div>
      </div>

      <div
        style={{
          fontSize: 21,
          color: COLOR.textDim,
          opacity: cap,
          transform: rise(cap, 8),
        }}
      >
        删除 / 简写 / 保留 —— 发什么给模型，你说了算
      </div>
    </div>
  );
};

export const PreviewContext: React.FC = () => {
  const frame = useCurrentFrame();
  const p = ease(frame / 14);
  return (
    <PreviewShell
      title="手动上下文管理"
      sub="每一条消息都能单独标：删除 / 简写 / 保留。想省事就把它做成 SOP 的一个节点，让流程自动整理。"
      p={p}
    >
      <Chat d={frame} />
    </PreviewShell>
  );
};
