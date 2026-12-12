import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {SceneTitle, ToolChip, useProgress} from '../components/kit';
import {COLOR, EASE, FONT} from '../theme';

// 03 场景 / 能力 / 引导
// 装置：三个同心环（雷达）
// 换场景时：外环的工具包、内环的指令链同时换掉
// 这一镜是「从实操到哲学」的升华

const SCENES = [
  {
    name: '编程',
    color: COLOR.accent,
    tools: ['fs.read_file', 'fs.grep', 'fs.edit_file', 'fs.run_command'],
    chain: ['摘要', '口语化', '说清怎么改'],
  },
  {
    name: '代码编写者',
    color: COLOR.accentGreen,
    tools: ['fs.edit_file', 'fs.write_file', 'lua.frontend_check', 'fs.cargo_check'],
    chain: ['口语化', '摘要'],
  },
  {
    name: '视频分析',
    color: COLOR.accentWarm,
    tools: ['camera-studio.list_videos', 'camera-studio.get_plan', 'camera-studio.get_vocabulary'],
    chain: ['切换到分析', '用户对话'],
  },
];

const CX = 500;
const CY = 400;

export const SceneAbility: React.FC = () => {
  const frame = useCurrentFrame();

  const header = useProgress(0, 16);
  const ringIn = useProgress(8, 26);

  const activeIdx = frame > 130 ? 2 : frame > 78 ? 1 : 0;
  const active = SCENES[activeIdx];
  const switchAt = activeIdx * 50;

  const flash = (i: number) =>
    interpolate(frame, [i * 50, i * 50 + 8, i * 50 + 26], [0, 1, 0], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    });

  const philosophy = interpolate(frame, [176, 206], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, fontFamily: FONT.family, padding: '64px 90px'}}>
      <div style={{opacity: header}}>
        <SceneTitle kicker="02 · 设计哲学">场景 · 能力 · 引导</SceneTitle>
      </div>

      <div style={{position: 'relative', flex: 1}}>
        {/* 同心环 */}
        <svg width={1000} height={760} style={{position: 'absolute', left: 0, top: 0}}>
          {[
            {r: 280, c: COLOR.accentWarm},
            {r: 200, c: COLOR.accent},
            {r: 120, c: COLOR.accentGreen},
          ].map((ring, i) => {
            const p = interpolate(ringIn, [i * 0.15, 0.6 + i * 0.15], [0, 1], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
            });
            return (
              <circle
                key={i}
                cx={CX}
                cy={CY}
                r={ring.r}
                fill="none"
                stroke={i === 1 ? active.color : ring.c}
                strokeWidth={i === 1 ? 2.5 : 1.2}
                strokeDasharray={i === 1 ? '0 0' : '5 12'}
                opacity={p * (i === 1 ? 0.9 : 0.35)}
                transform={`rotate(${frame * 0.12 * (i % 2 ? -1 : 1)} ${CX} ${CY})`}
              />
            );
          })}
        </svg>

        {/* 圆心 */}
        <div
          style={{
            position: 'absolute',
            left: CX,
            top: CY,
            transform: 'translate(-50%, -50%)',
            textAlign: 'center',
            opacity: ringIn,
          }}
        >
          <div
            style={{
              fontSize: 34,
              fontWeight: 700,
              color: active.color,
              textShadow: `0 0 30px ${active.color}66`,
            }}
          >
            {active.name}
          </div>
          <div style={{fontSize: 13, color: COLOR.textFaint, marginTop: 6, letterSpacing: 3}}>
            场景
          </div>
        </div>

        {/* 能力：工具包 */}
        {active.tools.map((t, i) => {
          const ang = (i / active.tools.length) * Math.PI * 2 - Math.PI / 2;
          const x = CX + Math.cos(ang) * 200;
          const y = CY + Math.sin(ang) * 200;
          const appear = interpolate(frame, [switchAt + 8, switchAt + 24], [0, 1], {
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });
          return (
            <div
              key={t}
              style={{
                position: 'absolute',
                left: x,
                top: y,
                transform: `translate(-50%, -50%) scale(${0.85 + appear * 0.15})`,
                opacity: appear,
              }}
            >
              <ToolChip name={t} active color={COLOR.accent} />
            </div>
          );
        })}

        {/* 引导：指令节点串 */}
        <div
          style={{
            position: 'absolute',
            left: CX,
            top: CY,
            transform: 'translate(-50%, -50%)',
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
            alignItems: 'center',
          }}
        >
          {active.chain.map((c, i) => {
            const appear = interpolate(
              frame,
              [switchAt + 14 + i * 5, switchAt + 30 + i * 5],
              [0, 1],
              {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
            );
            return (
              <React.Fragment key={c}>
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 14,
                    padding: '3px 11px',
                    borderRadius: 5,
                    background: `${COLOR.accentGreen}22`,
                    border: `1px solid ${COLOR.accentGreen}88`,
                    color: COLOR.accentGreen,
                    opacity: appear,
                    transform: `translateY(${(1 - appear) * 8}px)`,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {c}
                </div>
                {i < active.chain.length - 1 ? (
                  <div style={{width: 1, height: 7, background: `${COLOR.accentGreen}66`}} />
                ) : null}
              </React.Fragment>
            );
          })}
        </div>

        {/* 环标签 */}
        <div style={{position: 'absolute', left: 0, top: 0, opacity: ringIn}}>
          <div
            style={{
              position: 'absolute',
              left: CX - 26,
              top: CY - 300,
              fontSize: 17,
              color: COLOR.accentWarm,
              fontWeight: 600,
            }}
          >
            场景 · 要做什么
          </div>
          <div
            style={{
              position: 'absolute',
              left: CX + 208,
              top: CY - 8,
              fontSize: 17,
              color: COLOR.accent,
              fontWeight: 600,
            }}
          >
            能力
          </div>
          <div
            style={{
              position: 'absolute',
              left: CX + 106,
              top: CY + 58,
              fontSize: 17,
              color: COLOR.accentGreen,
              fontWeight: 600,
            }}
          >
            引导
          </div>
        </div>

        {/* 右侧：真实 SOP 卡片 */}
        <div
          style={{
            position: 'absolute',
            right: 10,
            top: 20,
            width: 440,
            display: 'flex',
            flexDirection: 'column',
            gap: 16,
          }}
        >
          <div
            style={{
              fontSize: 14,
              color: COLOR.textFaint,
              letterSpacing: 2,
              opacity: header,
            }}
          >
            真实内置 SOP
          </div>
          {SCENES.map((s, i) => {
            const on = activeIdx === i;
            const f = flash(i);
            return (
              <div
                key={s.name}
                style={{
                  padding: '14px 18px',
                  borderRadius: 11,
                  border: `1px solid ${on ? s.color : COLOR.border}`,
                  background: on ? `${s.color}14` : COLOR.panel,
                  boxShadow: f > 0 ? `0 0 ${f * 40}px ${s.color}` : 'none',
                }}
              >
                <div
                  style={{
                    fontSize: 21,
                    color: on ? s.color : COLOR.textDim,
                    fontWeight: 600,
                  }}
                >
                  {s.name}
                </div>
                <div
                  style={{
                    fontSize: 13,
                    color: COLOR.textFaint,
                    marginTop: 5,
                    fontFamily: FONT.mono,
                  }}
                >
                  {s.tools.length} 个工具 · {s.chain.length} 个指令节点
                </div>
              </div>
            );
          })}
        </div>

        {/* 哲学落点 */}
        <div
          style={{
            position: 'absolute',
            right: 10,
            top: 380,
            width: 440,
            opacity: philosophy,
            transform: `translateY(${(1 - philosophy) * 14}px)`,
          }}
        >
          <div style={{fontSize: 22, lineHeight: 1.85, color: COLOR.text}}>
            <span style={{color: COLOR.accentWarm}}>场景</span> 是你现在要做什么，
            <br />
            <span style={{color: COLOR.accent}}>能力</span> 是这个场景允许用哪些工具，
            <br />
            <span style={{color: COLOR.accentGreen}}>引导</span> 是用几个指令节点
            <br />
            把复杂问题拆成步骤。
          </div>
          <div
            style={{
              marginTop: 18,
              fontSize: 16,
              color: COLOR.textFaint,
              lineHeight: 1.7,
            }}
          >
            换场景，能力和引导一起换 ——
            <br />
            所以「下一步该用什么能力」不用猜。
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
