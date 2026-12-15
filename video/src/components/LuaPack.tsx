// lua 包装：四步走。
//
//   ① 一条长管道 → 想拿规则拦住它 → 正则越写越长，写不出来
//   ② 包成 lua：命令行藏进脚本，只露一个参数
//   ③ 几个总是一起跑的命令，合成一个
//   ④ 包装好的安全调用，在模式里直接放行
//
// 组件只认 (state, time)：五段画面按 step 切，步内进度全按 time - since 算。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {tokenize} from './codeColor';
import {
  BROWSER_STEPS,
  BROWSER_TOOL,
  CMD_LINES,
  OUTRO_LINES,
  PACK_SCRIPT,
  PACK_TOOL,
  PASS_TOOL,
  RULE_HEAD,
  RULE_OVERFLOW,
  RULE_PATTERN,
  RULE_TAIL,
  STEP,
  type LuaPackState,
} from './luaPackActions';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...clamp, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

/** 这一步的画面：进来淡入，下一步头 14 帧淡出 */
const alpha = (s: number, cur: number, l: number) => {
  if (s === cur) return ease(l, 0, 16);
  if (s === cur - 1) return 1 - ease(l, 0, 14);
  return 0;
};

const Win: React.FC<{
  file: string;
  sub?: string;
  style?: React.CSSProperties;
  children: React.ReactNode;
}> = ({file, sub, style, children}) => (
  <div
    style={{
      position: 'absolute',
      borderRadius: 14,
      border: `1px solid ${COLOR.border}`,
      background: COLOR.bgSoft,
      overflow: 'hidden',
      ...style,
    }}
  >
    <div
      style={{
        height: 44,
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        padding: '0 20px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.surface2,
      }}
    >
      <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>{file}</span>
      {sub ? (
        <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>{sub}</span>
      ) : null}
    </div>
    {children}
  </div>
);

const CodeRow: React.FC<{line: string; opacity?: number}> = ({line, opacity = 1}) => (
  <div
    style={{
      fontFamily: FONT.mono,
      fontSize: 20,
      lineHeight: '42px',
      whiteSpace: 'pre',
      opacity,
    }}
  >
    {tokenize(line)}
  </div>
);

const ToolCard: React.FC<{
  api: string;
  zh: string;
  params: {key: string; value: string}[];
  badge?: string;
  reply?: string;
  width?: number;
  style?: React.CSSProperties;
}> = ({api, zh, params, badge, reply, width = 680, style}) => (
  <div
    style={{
      width,
      borderRadius: 14,
      border: `1px solid ${COLOR.border}`,
      background: COLOR.panel,
      padding: '24px 28px',
      ...style,
    }}
  >
    <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
      <span style={{fontFamily: FONT.mono, fontSize: 22, color: COLOR.accent}}>{api}</span>
      {badge ? (
        <span
          style={{
            marginLeft: 'auto',
            fontSize: 17,
            color: COLOR.accentGreen,
            border: `1px solid ${COLOR.accentGreen}`,
            background: rgba(COLOR.accentGreen, 0.14),
            borderRadius: 6,
            padding: '3px 12px',
          }}
        >
          {badge}
        </span>
      ) : null}
    </div>
    <div style={{marginTop: 10, fontSize: 24, color: COLOR.text}}>{zh}</div>
    <div style={{marginTop: 18, display: 'flex', gap: 10, flexWrap: 'wrap'}}>
      {params.map((p) => (
        <span
          key={p.key}
          style={{
            fontFamily: FONT.mono,
            fontSize: 19,
            border: `1px solid ${COLOR.border}`,
            borderRadius: 8,
            padding: '6px 14px',
            color: COLOR.textDim,
          }}
        >
          {p.key} <span style={{color: COLOR.text}}>{p.value}</span>
        </span>
      ))}
    </div>
    {reply ? (
      <div
        style={{
          marginTop: 16,
          fontFamily: FONT.mono,
          fontSize: 20,
          color: COLOR.textDim,
        }}
      >
        ↩ {reply}
      </div>
    ) : null}
  </div>
);

// ---------------------------------------------------------------- ① 规则写不动

const RULE_ROWS: (string | null)[] = [
  '-- 想拦住这条命令',
  'function check(params)',
  '  local cmd = params.cmd or ""',
  null,
  '  end',
  '  return "pass"',
  'end',
];

const RuleStage: React.FC<{l: number}> = ({l}) => {
  const flat = '$ ' + CMD_LINES.join('\n');
  const n = Math.floor(interpolate(l, [8, 52], [0, flat.length], clamp));

  const grow = Math.min(RULE_PATTERN.length, Math.floor(interpolate(l, [10, 76], [0, 8], clamp)));
  const pat = RULE_PATTERN.slice(0, grow).join('');
  const over = grow >= RULE_OVERFLOW;

  return (
    <>
      <Win file="zsh · ~/project/agent" style={{left: 90, top: 190, width: 880, height: 360}}>
        <div
          style={{
            padding: '28px 30px',
            fontFamily: FONT.mono,
            fontSize: 24,
            lineHeight: 1.75,
            color: COLOR.text,
            whiteSpace: 'pre',
          }}
        >
          {flat.slice(0, n)}
          <span style={{color: COLOR.accent}}>▌</span>
        </div>
      </Win>

      <Win
        file="block-build.lua"
        sub="黑名单策略"
        style={{left: 1010, top: 150, width: 810, height: 560}}
      >
        <div style={{padding: '18px 24px'}}>
          {RULE_ROWS.map((line, i) => {
            if (line === null) {
              return (
                <div
                  key={i}
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 20,
                    lineHeight: '42px',
                    whiteSpace: 'pre',
                    overflow: 'hidden',
                  }}
                >
                  {over ? (
                    <span style={{color: COLOR.accentRed}}>{RULE_HEAD + pat + RULE_TAIL}</span>
                  ) : (
                    tokenize(RULE_HEAD + pat + RULE_TAIL)
                  )}
                </div>
              );
            }
            return <CodeRow key={i} line={line} />;
          })}

          <div
            style={{
              marginTop: 16,
              padding: '14px 18px',
              borderRadius: 10,
              border: `1px solid ${COLOR.accentRed}`,
              background: rgba(COLOR.accentRed, 0.12),
              fontSize: 21,
              color: COLOR.text,
              opacity: over ? 1 : 0,
            }}
          >
            换个参数就得重写一遍正则 —— 根本写不出来
          </div>
        </div>
      </Win>
    </>
  );
};

// ---------------------------------------------------------------- ② 包装成简单参数

const PackStage: React.FC<{l: number}> = ({l}) => (
  <>
    <Win file="cargo_check.lua" style={{left: 100, top: 120, width: 980, height: 720}}>
      <div style={{padding: '18px 24px'}}>
        {PACK_SCRIPT.map((line, i) => (
          <CodeRow key={i} line={line} opacity={ease(l, 8 + i * 2, 22 + i * 2)} />
        ))}
      </div>
    </Win>

    <div style={{opacity: ease(l, 50, 70)}}>
      <ToolCard
        api={PACK_TOOL.api}
        zh={PACK_TOOL.zh}
        params={PACK_TOOL.params}
        style={{position: 'absolute', left: 1190, top: 300}}
      />
      <div
        style={{
          position: 'absolute',
          left: 1190,
          top: 490,
          width: 680,
          fontSize: 22,
          lineHeight: 1.6,
          color: COLOR.textDim,
        }}
      >
        那条长管道藏在脚本里，露出来的只有一个参数
      </div>
    </div>
  </>
);

// ---------------------------------------------------------------- ③ 多条命令合成一个

const CombineStage: React.FC<{l: number}> = ({l}) => {
  const gap = interpolate(l, [8, 38], [150, 0], clamp);
  const blocksOut = 1 - ease(l, 46, 60);
  const mergedIn = ease(l, 56, 72);

  return (
    <>
      <div style={{position: 'absolute', left: 0, right: 0, top: 300}}>
        <div
          style={{
            display: 'flex',
            justifyContent: 'center',
            gap,
            opacity: blocksOut,
          }}
        >
          {BROWSER_STEPS.map((b) => (
            <div
              key={b.api}
              style={{
                width: 340,
                height: 118,
                borderRadius: 12,
                border: `1px solid ${COLOR.border}`,
                background: COLOR.panel,
                display: 'flex',
                flexDirection: 'column',
                justifyContent: 'center',
                alignItems: 'center',
                gap: 8,
              }}
            >
              <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accent}}>
                {b.api}
              </span>
              <span style={{fontSize: 22, color: COLOR.text}}>{b.zh}</span>
            </div>
          ))}
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: '50%',
          top: 300,
          transform: 'translateX(-50%)',
          opacity: mergedIn,
        }}
      >
        <ToolCard
          api={BROWSER_TOOL.api}
          zh={BROWSER_TOOL.zh}
          params={BROWSER_TOOL.params}
          width={720}
        />
        <div
          style={{
            marginTop: 22,
            textAlign: 'center',
            fontSize: 22,
            color: COLOR.textDim,
          }}
        >
          四步写进同一个脚本，调用时只给一个 url
        </div>
      </div>
    </>
  );
};

// ---------------------------------------------------------------- ④ 模式里直接放行

const PassStage: React.FC<{l: number}> = ({l}) => (
  <div
    style={{
      position: 'absolute',
      left: 340,
      top: 170,
      width: 1240,
      borderRadius: 16,
      border: `1px solid ${COLOR.border}`,
      background: COLOR.bgSoft,
      overflow: 'hidden',
    }}
  >
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        padding: '18px 26px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.surface2,
      }}
    >
      <span style={{fontSize: 19, color: COLOR.textFaint}}>模式</span>
      <span
        style={{
          padding: '5px 16px',
          borderRadius: 8,
          border: `1px solid ${COLOR.accentPurple}`,
          background: rgba(COLOR.accentPurple, 0.14),
          fontSize: 20,
          color: COLOR.text,
        }}
      >
        自动开发
      </span>
      <span style={{marginLeft: 'auto', fontFamily: FONT.mono, fontSize: 17, color: COLOR.textFaint}}>
        lua_cargo_check · 已放行
      </span>
    </div>

    <div style={{padding: '26px 30px'}}>
      <div
        style={{
          alignSelf: 'flex-end',
          marginLeft: 'auto',
          width: 'fit-content',
          padding: '12px 20px',
          borderRadius: 12,
          background: COLOR.panel,
          border: `1px solid ${COLOR.border}`,
          fontSize: 24,
          color: COLOR.text,
          opacity: ease(l, 10, 30),
        }}
      >
        跑一下编译检查
      </div>

      <div style={{marginTop: 22, opacity: ease(l, 30, 50)}}>
        <ToolCard
          api={PASS_TOOL.api}
          zh={PASS_TOOL.zh}
          params={PASS_TOOL.params}
          badge="已通过 · 未弹审核"
          reply={PASS_TOOL.reply}
          width={760}
        />
      </div>

      <div
        style={{
          marginTop: 22,
          fontSize: 22,
          color: COLOR.textDim,
          opacity: ease(l, 70, 90),
        }}
      >
        包装好的安全调用，在模式里直接放行
      </div>
    </div>
  </div>
);

// ---------------------------------------------------------------- ⑤ 收尾

const OutroStage: React.FC<{l: number}> = ({l}) => (
  <div
    style={{
      position: 'absolute',
      inset: 0,
      display: 'flex',
      flexDirection: 'column',
      alignItems: 'center',
      justifyContent: 'center',
      gap: 20,
    }}
  >
    {OUTRO_LINES.map((line, i) => (
      <div
        key={line}
        style={{
          fontSize: i === 0 ? 62 : 78,
          color: i === 0 ? COLOR.textDim : COLOR.text,
          opacity: ease(l, 6 + i * 14, 30 + i * 14),
          transform: `translateY(${Math.round((1 - ease(l, 6 + i * 14, 30 + i * 14)) * 10)}px)`,
        }}
      >
        {line}
      </div>
    ))}
  </div>
);

export const LuaPack: React.FC<{state: LuaPackState; time: number}> = ({state, time}) => {
  const {step, since} = state;
  const l = Math.max(0, time - since);

  const a0 = alpha(STEP.rule, step, l);
  const a1 = alpha(STEP.pack, step, l);
  const a2 = alpha(STEP.combine, step, l);
  const a3 = alpha(STEP.pass, step, l);
  const a4 = alpha(STEP.outro, step, l);

  return (
    <div style={{position: 'absolute', inset: 0, fontFamily: FONT.family}}>
      {a0 > 0 ? (
        <div style={{position: 'absolute', inset: 0, opacity: a0}}>
          <RuleStage l={l} />
        </div>
      ) : null}
      {a1 > 0 ? (
        <div style={{position: 'absolute', inset: 0, opacity: a1}}>
          <PackStage l={l} />
        </div>
      ) : null}
      {a2 > 0 ? (
        <div style={{position: 'absolute', inset: 0, opacity: a2}}>
          <CombineStage l={l} />
        </div>
      ) : null}
      {a3 > 0 ? (
        <div style={{position: 'absolute', inset: 0, opacity: a3}}>
          <PassStage l={l} />
        </div>
      ) : null}
      {a4 > 0 ? (
        <div style={{position: 'absolute', inset: 0, opacity: a4}}>
          <OutroStage l={l} />
        </div>
      ) : null}
    </div>
  );
};
