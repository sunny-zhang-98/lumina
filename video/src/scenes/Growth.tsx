import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 12 个人成长
// 装置：灵感 / 资本 / 目标(DAG) / 结论 四块
// 动作：一条结论从下往上回灌进某个目标节点
// 点题：AI 不进化，人在进化

const GOALS = [
  {id: 'root', label: '做出一个真正好用的 Agent', x: 110, y: 40, w: 300},
  {id: 'a', label: 'SOP 场景化', x: 10, y: 150, w: 180},
  {id: 'b', label: '工具协议', x: 210, y: 150, w: 180},
  {id: 'c', label: '上下文可控', x: 10, y: 250, w: 180},
  {id: 'd', label: '插件生态', x: 210, y: 250, w: 180},
];

const EDGES = [
  ['root', 'a'],
  ['root', 'b'],
  ['a', 'c'],
  ['b', 'd'],
];

const CARDS = [
  {k: '灵感', v: '想法先落在库里，不急着做', c: COLOR.accentWarm},
  {k: '资本', v: '不只金钱：时间、技能、人脉', c: COLOR.accent},
  {k: '目标', v: '有向无环图，可以一直往下拆', c: COLOR.accentGreen},
  {k: '结论', v: '执行完沉淀，下次直接用', c: COLOR.accentPurple},
];

export const Growth: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const cardsIn = (i: number) =>
    interpolate(frame, [16 + i * 10, 40 + i * 10], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  // DAG 节点依次出现
  const nodeIn = (i: number) =>
    interpolate(frame, [64 + i * 10, 84 + i * 10], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  const edgeIn = (i: number) =>
    interpolate(frame, [100 + i * 10, 116 + i * 10], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.inOut,
    });

  // 结论回灌
  const feed = interpolate(frame, [160, 220], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const landed = interpolate(frame, [216, 236], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const punch = interpolate(frame, [248, 276], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const find = (id: string) => GOALS.find((g) => g.id === id)!;
  const ORIGIN_X = 900;
  const ORIGIN_Y = 520;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '54px 90px',
      }}
    >
      <div style={{opacity: headIn}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accent,
            marginBottom: 10,
          }}
        >
          12 · 人的进化
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          不进化 Agent，进化你自己
        </div>
      </div>

      <div style={{display: 'flex', gap: 70, marginTop: 34}}>
        {/* 左：四张卡 */}
        <div style={{width: 470, display: 'flex', flexDirection: 'column', gap: 14, paddingTop: 20}}>
          {CARDS.map((c, i) => (
            <div
              key={c.k}
              style={{
                opacity: cardsIn(i),
                transform: `translateX(${(1 - cardsIn(i)) * -20}px)`,
                padding: '14px 18px',
                borderRadius: 11,
                border: `1px solid ${c.c}55`,
                background: `${c.c}10`,
              }}
            >
              <div
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 13,
                  color: c.c,
                  letterSpacing: 2,
                  marginBottom: 4,
                }}
              >
                {c.k}
              </div>
              <div style={{fontSize: 18, color: COLOR.text, lineHeight: 1.5}}>{c.v}</div>
            </div>
          ))}
        </div>

        {/* 右：DAG */}
        <div style={{position: 'relative', width: 640, height: 560}}>
          <svg width={640} height={560} style={{position: 'absolute', left: 0, top: 0}}>
            {EDGES.map(([from, to], i) => {
              const f = find(from);
              const t = find(to);
              const p = edgeIn(i);
              const x1 = f.x + f.w / 2;
              const y1 = f.y + 62;
              const x2 = t.x + t.w / 2;
              const y2 = t.y;
              return (
                <path
                  key={i}
                  d={`M ${x1} ${y1} C ${x1} ${(y1 + y2) / 2}, ${x2} ${(y1 + y2) / 2}, ${x2} ${y2}`}
                  fill="none"
                  stroke={COLOR.accentGreen}
                  strokeWidth={1.6}
                  pathLength={1}
                  strokeDasharray="1 0"
                  strokeDashoffset={1 - p}
                  opacity={0.65}
                />
              );
            })}
          </svg>

          {GOALS.map((g, i) => {
            const p = nodeIn(i);
            const isLanded = g.id === 'c' && landed > 0;
            return (
              <div
                key={g.id}
                style={{
                  position: 'absolute',
                  left: g.x,
                  top: g.y,
                  width: g.w,
                  padding: '12px 14px',
                  borderRadius: 9,
                  border: `1.5px solid ${isLanded ? COLOR.accentPurple : COLOR.border}`,
                  background: isLanded ? `${COLOR.accentPurple}16` : COLOR.panel,
                  fontSize: 15,
                  color: p > 0.5 ? COLOR.text : COLOR.textFaint,
                  lineHeight: 1.45,
                  opacity: p,
                  transform: `scale(${0.9 + p * 0.1})`,
                  boxShadow: isLanded ? `0 0 ${landed * 30}px ${COLOR.accentPurple}66` : 'none',
                }}
              >
                {g.label}
              </div>
            );
          })}

          {/* 结论回灌的飞行块 */}
          {feed > 0 && feed < 1 ? (
            <div
              style={{
                position: 'absolute',
                left: interpolate(feed, [0, 1], [340, 60]),
                top: interpolate(feed, [0, 1], [ORIGIN_Y, 262]),
                padding: '8px 16px',
                borderRadius: 8,
                border: `1.5px solid ${COLOR.accentPurple}`,
                background: `${COLOR.accentPurple}22`,
                color: COLOR.accentPurple,
                fontFamily: FONT.mono,
                fontSize: 14,
                whiteSpace: 'nowrap',
                transform: `scale(${1 - feed * 0.25})`,
                boxShadow: `0 0 30px ${COLOR.accentPurple}66`,
              }}
            >
              结论：拆开 scene 后增长线消失了
            </div>
          ) : null}

          {/* 起点：结论 */}
          <div
            style={{
              position: 'absolute',
              left: 340,
              top: ORIGIN_Y,
              opacity: nodeIn(3) * (1 - feed),
              fontFamily: FONT.mono,
              fontSize: 14,
              color: COLOR.accentPurple,
            }}
          >
            ↑ 执行得到一条结论
          </div>
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          bottom: 52,
          width: '100%',
          left: 0,
          textAlign: 'center',
          opacity: punch,
          fontSize: 22,
          color: COLOR.text,
        }}
      >
        结论会回到目标上 —— 下一次你就不是从零开始
      </div>
    </AbsoluteFill>
  );
};
