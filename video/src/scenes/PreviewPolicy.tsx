// 预览 2/5：工具放行策略化 —— 左边每次出现一个工具调用（JSON 参数），
// 右边是它的 Lua 放行脚本；调用「流向」脚本，脚本判定后给出放行 / 拒绝。
// 四次调用只换 content（1 / 3 / 5 / 20 行），一次一个轮流演。
// 关注点只有三个：参数 → 策略 → 结果（结果单独放两面板下方）。
// 最后一屏换成「策略列表」：12 条一次摊开（两列），逐条亮起，不滚动。

import React from 'react';
import {useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {hexA, PreviewShell, ease} from '../components/PreviewShell';

/** 最后一屏的策略列表：工具名 + 这条策略限制什么 */
const POLICIES = [
  {tool: 'fs.write_file', name: '限制 docs/ 下的文件 → 每次最多改 20 行'},
  {tool: 'fs.write_file', name: '限制 AGENT.md → 每次最多改 1 行'},
  {tool: 'fs.write_file', name: '限制 README.md → 每次最多改 1 行'},
  {tool: 'fs.write_file', name: '限制 memory/ 下的文件 → 每次最多改 20 行'},
  {tool: 'fs.write_file', name: '限制单次改动 → 超过 300 行必须人类确认'},
  {tool: 'run_command', name: '限制 rm -rf、curl | sh 等危险命令 → 必须人类确认'},
  {tool: 'fs.read_file', name: '限制 .env、密钥文件 → 禁止读取'},
  {tool: 'run_command', name: '放行 git status / git log / git diff 等 git 只读命令'},
  {tool: 'run_command', name: '放行 ls / cat / find / grep 等只读命令'},
  {tool: 'run_command', name: '放行 cargo check / pnpm test 等构建测试'},
  {tool: 'fs.write_file', name: '放行 notes/ 下 AI 自己的笔记 → 随便改'},
  {tool: 'fs.read_file', name: '放行源码、文档的读取'},
];

/** 同一份策略，四组不同的 content（行数不同） */
const CALLS = [
  {lines: 1, verdict: 'pass'},
  {lines: 3, verdict: 'ask'},
  {lines: 5, verdict: 'ask'},
  {lines: 20, verdict: 'ask'},
] as const;

const STAGE_H = 720;
const BOX_Y = 0;
const BOX_H = 570;
const BOX_W = 640;
const LEFT_X = 0;
const RIGHT_X = 880;
const CODE_BG = COLOR.surface2;

/* ── 时间轴（全部由这里算，别处不写绝对帧） ───────────────────────── */

const INTRO = 14; // 开场：标题 + 脚本入场
const SLOT = 42; // 一次调用的节奏
const LIST_IN = 14; // 策略列表淡入
const ROW_STAGGER = 4; // 每行晚 4 帧亮起
const LIST_HOLD = 90; // 摊开后停多久

const LIST_START = INTRO + CALLS.length * SLOT; // 最后一屏起点
const ROW_START = LIST_START + LIST_IN;

/* 策略列表版式：12 行分两列，一次摊开不滚动 */
const LIST_W = 1200;
const LIST_X = 180;
const LIST_TOP = 78;
const ROW_H = 74;
const PAD_X = 24;
const COL_GAP = 64;
const COL_W = (LIST_W - PAD_X * 2 - COL_GAP) / 2; // 524
const COL_ROWS = Math.ceil(POLICIES.length / 2); // 6
/* 工具名一栏的固定宽度：说明文字左端对齐到它后面 */
const TOOL_COL_W = 176;

export const PREVIEW_POLICY_FRAMES = ROW_START + POLICIES.length * ROW_STAGGER + LIST_HOLD;

const Panel: React.FC<{
  x: number;
  label: string;
  color: string;
  children: React.ReactNode;
}> = ({x, label, color, children}) => (
  <g>
    <rect x={x} y={BOX_Y} width={BOX_W} height={BOX_H} rx={14} fill={COLOR.panel} stroke={COLOR.border} />
    <rect x={x + 20} y={BOX_Y + 18} width={label.length * 15 + 32} height={36} rx={8} fill={hexA(color, 0.12)} />
    <text x={x + 36} y={BOX_Y + 43} fontFamily={FONT.family} fontSize={19} fill={color}>
      {label}
    </text>
    {children}
  </g>
);

const LUA_LINES: {t: string; c?: string}[] = [
  {t: 'function check(params)', c: COLOR.accent},
  {t: '  local p = params.path', c: COLOR.text},
  {t: '  local c = params.content', c: COLOR.text},
  {t: '  local n = select(2, c:gsub("\\n", ""))', c: COLOR.text},
  {t: '', c: COLOR.text},
  {t: '  if p == "docs/核心制度.md" then', c: COLOR.text},
  {t: '    if n > 1 then', c: COLOR.text},
  {t: '      return "ask"', c: COLOR.accentRed},
  {t: '    end', c: COLOR.text},
  {t: '  end', c: COLOR.text},
  {t: '  return "pass"', c: COLOR.accentGreen},
  {t: 'end', c: COLOR.accent},
];

export const PreviewPolicy: React.FC = () => {
  const frame = useCurrentFrame();
  const p = ease(frame / 14);

  // 前 14 帧脚本入场；之后 4 次调用，一次一个，各 42 帧；再后来换策略列表屏
  const dCall = frame;
  const codeIn = ease(dCall / 16);

  const SLOT = 42;
  const slot = Math.max(0, Math.min(CALLS.length - 1, Math.floor((frame - 14) / SLOT)));
  const inSlot = frame - 14 - slot * SLOT;

  // 一次调用的节奏：JSON 出现(8) → 流过去(12) → 出结论(14)
  const callIn = ease(inSlot / 8);
  const flowP = ease((inSlot - 8) / 10);
  const verdictP = ease((inSlot - 18) / 10);

  const active = CALLS[slot];

  // content 值渲染成多行字符串：<=5 行逐行写出，>5 行掐掉中间，打点标行数
  const contentRows =
    active.lines <= 5
      ? Array.from({length: active.lines}, (_, i) => `第 ${i + 1} 行`)
      : ['第 1 行', '第 2 行', `⋯（共 ${active.lines} 行）`, `第 ${active.lines} 行`];

  // 第二屏：策略列表，从这一帧开始淡入，逐条亮起（不滚动）
  const LIST_START = 14 + CALLS.length * SLOT;
  const listIn = ease((frame - LIST_START) / 14);

  return (
    <PreviewShell
      title="工具放行 · 策略化"
      sub="策略完全由你自己定义，你可以根据你的业务场景精细化的为AI设置限制和反馈"
      p={p}
    >
      <svg width={1560} height={STAGE_H}>
        {/* 第一屏：参数 → 策略 → 结果 */}
        <g opacity={1 - ease((frame - (LIST_START - 8)) / 8)}>
        {/* 左：一次一个工具调用，换 content 重来 */}
        <Panel x={LEFT_X} label="工具调用" color={COLOR.accent}>
          <rect x={LEFT_X + 26} y={BOX_Y + 74} width={BOX_W - 52} height={420} rx={10} fill={CODE_BG} />
          <g opacity={callIn}>
            <text x={LEFT_X + 50} y={BOX_Y + 120} fontFamily={FONT.mono} fontSize={19} fill={COLOR.textFaint}>
              fs.write_file
            </text>
            <text x={LEFT_X + 50} y={BOX_Y + 158} fontFamily={FONT.mono} fontSize={22} fill={COLOR.text}>
              {'{'}
            </text>
            <text x={LEFT_X + 74} y={BOX_Y + 192} fontFamily={FONT.mono} fontSize={22} fill={COLOR.accent}>
              "path"
              <tspan fill={COLOR.textFaint}>{': '}</tspan>
              <tspan fill={COLOR.accentWarm}>"docs/核心制度.md"</tspan>
              <tspan fill={COLOR.textFaint}>,</tspan>
            </text>
            <text x={LEFT_X + 74} y={BOX_Y + 226} fontFamily={FONT.mono} fontSize={22} fill={COLOR.accent}>
              "content"
              <tspan fill={COLOR.textFaint}>{': '}</tspan>
              <tspan fill={COLOR.accentWarm}>
                {contentRows.length === 1 ? `"${contentRows[0]}"` : `"${contentRows[0]}`}
              </tspan>
            </text>
            {contentRows.slice(1).map((r, i) => (
              <text
                key={i}
                x={LEFT_X + 128}
                y={BOX_Y + 260 + i * 34}
                fontFamily={FONT.mono}
                fontSize={22}
                fill={r.startsWith('⋯') ? COLOR.textFaint : COLOR.accentWarm}
              >
                {i === contentRows.length - 2 ? `${r}"` : r}
              </text>
            ))}
            <text
              x={LEFT_X + 50}
              y={BOX_Y + 274 + (contentRows.length - 1) * 34}
              fontFamily={FONT.mono}
              fontSize={22}
              fill={COLOR.text}
            >
              {'}'}
            </text>
          </g>
        </Panel>

        {/* 右：放行脚本 */}
        <Panel x={RIGHT_X} label="放行策略 · policy.lua" color={COLOR.accentPurple}>
          <g opacity={codeIn}>
            <rect
              x={RIGHT_X + 26}
              y={BOX_Y + 74}
              width={BOX_W - 52}
              height={470}
              rx={10}
              fill={CODE_BG}
            />
            {LUA_LINES.map((ln, i) => {
              const lp = ease((dCall - 4 - i * 2) / 12);
              const indent = ln.t.length - ln.t.replace(/^ */, '').length;
              return (
                <text
                  key={i}
                  x={RIGHT_X + 50 + indent * 12}
                  y={BOX_Y + 114 + i * 34}
                  fontFamily={FONT.mono}
                  fontSize={22}
                  fill={ln.c ?? COLOR.text}
                  opacity={lp}
                >
                  {ln.t}
                </text>
              );
            })}
            {/* 这次调用跑完的返回值 —— 已挪到两面板下方，是唯一的结果标识 */}
          </g>
        </Panel>

        {/* 结果：唯一的结果标识，放两面板下方居中 */}
        <g opacity={verdictP}>
          <rect
            x={760 - 210}
            y={BOX_Y + BOX_H + 26}
            width={420}
            height={64}
            rx={12}
            fill={hexA(active.verdict === 'pass' ? COLOR.accentGreen : COLOR.accentRed, 0.12)}
            stroke={active.verdict === 'pass' ? COLOR.accentGreen : COLOR.accentRed}
          />
          <text
            x={760}
            y={BOX_Y + BOX_H + 68}
            textAnchor="middle"
            fontFamily={FONT.mono}
            fontSize={28}
            fill={active.verdict === 'pass' ? COLOR.accentGreen : COLOR.accentRed}
          >
            {`check() -> "${active.verdict}"`}
          </text>
        </g>

        {/* 流线：调用 → 脚本 */}
        <g>
          <line
            x1={LEFT_X + BOX_W}
            y1={BOX_Y + 226}
            x2={LEFT_X + BOX_W + (RIGHT_X - LEFT_X - BOX_W) * flowP}
            y2={BOX_Y + 226}
            stroke={COLOR.accent}
            strokeWidth={3}
            strokeLinecap="round"
          />
          {flowP > 0.03 && flowP < 1 && (
            <g opacity={Math.min(1, flowP * 3)}>
              <circle
                cx={LEFT_X + BOX_W + (RIGHT_X - LEFT_X - BOX_W) * flowP}
                cy={BOX_Y + 226}
                r={9}
                fill={COLOR.accent}
              />
              <polygon
                points={`${LEFT_X + BOX_W + 24 + (RIGHT_X - LEFT_X - BOX_W) * flowP},${BOX_Y + 226} ${LEFT_X + BOX_W + 4 + (RIGHT_X - LEFT_X - BOX_W) * flowP},${BOX_Y + 226 - 11} ${LEFT_X + BOX_W + 4 + (RIGHT_X - LEFT_X - BOX_W) * flowP},${BOX_Y + 226 + 11}`}
                fill={COLOR.accent}
              />
            </g>
          )}
        </g>
        </g>

        {/* 第二屏：策略列表，12 条一次摊开（两列），逐条亮起，不滚动 */}
        <g opacity={listIn}>
          <rect x={LIST_X} y={0} width={LIST_W} height={BOX_H} rx={14} fill={COLOR.panel} stroke={COLOR.border} />
          <rect x={LIST_X + 20} y={20} width={150} height={36} rx={8} fill={hexA(COLOR.accentPurple, 0.12)} />
          <text x={LIST_X + 38} y={45} fontFamily={FONT.family} fontSize={19} fill={COLOR.accentPurple}>
            策略列表
          </text>
          {POLICIES.map((it, i) => {
            const col = Math.floor(i / COL_ROWS);
            const row = i % COL_ROWS;
            const x = LIST_X + PAD_X + col * (COL_W + COL_GAP);
            const y = LIST_TOP + row * ROW_H;
            // 逐条亮起：每行晚 ROW_STAGGER 帧
            const a = ease((frame - ROW_START - i * ROW_STAGGER) / 12);
            return (
              <g key={i} opacity={a}>
                <rect
                  x={x}
                  y={y}
                  width={COL_W}
                  height={ROW_H}
                  rx={8}
                  fill={row % 2 ? COLOR.surface2 : 'none'}
                />
                <text x={x + 16} y={y + 46} fontFamily={FONT.mono} fontSize={19} fill={COLOR.accent}>
                  {it.tool}
                </text>
                <text x={x + TOOL_COL_W} y={y + 46} fontFamily={FONT.family} fontSize={17} fill={COLOR.text}>
                  {it.name}
                </text>
              </g>
            );
          })}
        </g>
      </svg>
    </PreviewShell>
  );
};
