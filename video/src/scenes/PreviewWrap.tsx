// 预览 4/5：内置工具包装 —— 一串命令包成一个工具，一次放行。
//
// 左：裸命令行，4 步、4 次确认。
// 右：这个工具真正的 Lua 源码 —— 命令行全藏在脚本里，只露一个 date 参数，
//     模式里写一条放行规则就够。
//
// 颜色只从 theme.ts 出；动画只有 opacity + 整像素 translateY。

import React from 'react';
import {useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {hexA, PreviewShell, ease, rise} from '../components/PreviewShell';
import {tokenize} from '../components/codeColor';

export const PREVIEW_WRAP_FRAMES = 150;

const CMD = [
  'open_cli login --token $TOKEN',
  'open_cli order list --date 今天',
  'open_cli order detail <id>',
  'grep -o "总金额.*" detail.txt',
];

// 右边展示的 Lua 源码：就是左边 4 步被包进一个脚本的样子
const LUA = [
  '-- lua/order_report.lua',
  'local sh = function(c) return tool["fs.run_command"]({command = c}) end',
  '',
  'function run(input)',
  '  local date = input.date or "今天"       -- 唯一参数',
  '',
  '  sh("open_cli login --token $TOKEN")',
  '  local ids = sh("open_cli order list --date " .. date)',
  '',
  '  local rows, total = {}, 0',
  '  for id in ids:gmatch("%S+") do',
  '    local d = sh("open_cli order detail " .. id)',
  '    local amt = tonumber(d:match("总金额%s*([%d%.]+)")) or 0',
  '    total = total + amt',
  '    rows[#rows + 1] = id .. "  " .. amt',
  '  end',
  '  return date .. "：共 " .. #rows .. " 单，合计 " .. total',
  'end',
];

/** 代码窗：标题栏 + 内容，跟 LuaPack 里同一个长相 */
const Win: React.FC<{
  file: string;
  sub?: string;
  children: React.ReactNode;
}> = ({file, sub, children}) => (
  <div
    style={{
      borderRadius: 14,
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

// ---------------------------------------------------------------- 左：裸命令行

const LeftCol: React.FC<{d: number}> = ({d}) => {
  const a = ease(d / 16);
  return (
    <div style={{width: 620, opacity: a, transform: rise(a, 12)}}>
      <div style={{fontSize: 21, color: COLOR.textDim, marginBottom: 14, letterSpacing: 1}}>
        裸命令行
      </div>

      <Win file="zsh" sub="~/project">
        <div style={{padding: '10px 20px 14px'}}>
          {CMD.map((c, i) => (
            <div
              key={c}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 12,
                height: 58,
                opacity: ease((d - 6 - i * 6) / 14),
              }}
            >
              <span
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 16,
                  color: COLOR.text,
                  whiteSpace: 'pre',
                }}
              >
                {c}
              </span>
              <span
                style={{
                  marginLeft: 'auto',
                  fontSize: 15,
                  color: COLOR.accentWarm,
                  border: `1px solid ${hexA(COLOR.accentWarm, 0.5)}`,
                  background: hexA(COLOR.accentWarm, 0.12),
                  borderRadius: 6,
                  padding: '3px 10px',
                  whiteSpace: 'nowrap',
                }}
              >
                要确认
              </span>
            </div>
          ))}
        </div>
      </Win>

      <div
        style={{
          marginTop: 16,
          textAlign: 'center',
          fontSize: 20,
          color: COLOR.accentWarm,
          opacity: ease((d - 42) / 14),
        }}
      >
        4 步 · 4 次确认
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 箭头

const Arrow: React.FC<{d: number}> = ({d}) => {
  const a = ease((d - 48) / 14);
  return (
    <svg
      width={64}
      height={64}
      style={{flexShrink: 0, opacity: a, transform: `translateX(${Math.round((1 - a) * 8)}px)`}}
    >
      <path d="M 4 32 L 46 32" stroke={COLOR.accent} strokeWidth={3} />
      <path d="M 34 22 L 48 32 L 34 42" fill="none" stroke={COLOR.accent} strokeWidth={3} />
    </svg>
  );
};

// ---------------------------------------------------------------- 右：Lua 源码

const RightCol: React.FC<{d: number}> = ({d}) => {
  const a = ease((d - 54) / 16);
  const card = ease((d - 104) / 14);
  return (
    <div style={{width: 880, opacity: a, transform: rise(a, 12)}}>
      <div
        style={{
          display: 'flex',
          alignItems: 'baseline',
          gap: 12,
          marginBottom: 14,
        }}
      >
        <span style={{fontSize: 21, color: COLOR.accent, letterSpacing: 1}}>Lua 包装</span>
        <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>
          lua.order_report
        </span>
      </div>

      <Win file="lua/order_report.lua" sub="命令行藏在这里">
        <div style={{padding: '8px 18px 12px'}}>
          {LUA.map((line, i) => (
            <div
              key={i}
              style={{
                display: 'flex',
                gap: 14,
                fontFamily: FONT.mono,
                fontSize: 17,
                lineHeight: '30px',
                whiteSpace: 'pre',
                opacity: ease((d - 60 - i * 1.8) / 10),
              }}
            >
              <span
                style={{
                  width: 20,
                  textAlign: 'right',
                  fontSize: 13,
                  lineHeight: '30px',
                  color: COLOR.textFaint,
                }}
              >
                {i + 1}
              </span>
              <span>{tokenize(line)}</span>
            </div>
          ))}
        </div>
      </Win>

      {/* 参数 + 一次放行 */}
      <div
        style={{
          marginTop: 16,
          display: 'flex',
          alignItems: 'center',
          gap: 14,
          opacity: card,
          transform: rise(card, 8),
        }}
      >
        <span style={{fontSize: 19, color: COLOR.textDim}}>参数</span>
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 18,
            border: `1px solid ${COLOR.border}`,
            borderRadius: 8,
            padding: '6px 14px',
            color: COLOR.textDim,
            background: COLOR.panel,
          }}
        >
          date <span style={{color: COLOR.text}}>今天</span>
        </span>
        <span
          style={{
            marginLeft: 'auto',
            fontSize: 19,
            color: COLOR.accentGreen,
            border: `1px solid ${COLOR.accentGreen}`,
            background: hexA(COLOR.accentGreen, 0.12),
            borderRadius: 8,
            padding: '6px 16px',
          }}
        >
          一次放行 · 4 次确认 → 1 次
        </span>
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 场景

export const PreviewWrap: React.FC = () => {
  const frame = useCurrentFrame();
  const p = ease(frame / 14);
  const cap = ease((frame - 120) / 16);

  return (
    <PreviewShell
      title="内置工具包装"
      sub="4 步命令行包成一个 Lua 工具，脚本摊开就能看，模式里写一条规则放行。"
      p={p}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 24,
        }}
      >
        <div style={{display: 'flex', alignItems: 'center', gap: 44}}>
          <LeftCol d={frame} />
          <Arrow d={frame} />
          <RightCol d={frame} />
        </div>

        <div
          style={{
            fontSize: 21,
            color: COLOR.textDim,
            opacity: cap,
            transform: rise(cap, 8),
          }}
        >
          命令行藏在脚本里，露出来的只有一个参数 —— 策略只写一条规则
        </div>
      </div>
    </PreviewShell>
  );
};
