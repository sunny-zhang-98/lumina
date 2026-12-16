import React, {useLayoutEffect, useRef} from 'react';
import {COLOR} from '../theme';
import {ctxVars, lerpScale} from './contextVars';
import {NavPanel} from './NavPanel';
import {ChatInput} from './ChatInput';
import {parseTarget} from './contextActions';
import {asChoice, branchChain, nextNodes, nodeOf} from './flowGraph';
import {briefTurnLines, paramsText, renderToolCall, workCall} from './toolBrief';
import type {ContextState} from './contextActions';
import './ContextCompare.css';

// 上下文手控组件：左边是你能看到的完整记录，右边浮着消息导航。
//
// 逻辑照抄前端真实实现：
// - 只有 user / assistant 能标记，tool_result 不参与（MessageItem.vue）
// - 同一项再点一次 = 清除（toggleAction）
// - 三个按钮顺序固定：保留 → 排除 → 简写（actionOptions）
// - 标记挂在**单条消息**上。用户消息是锚点，决定整轮；助手消息的标记只覆盖自己
//   （src/agent/context.rs 的 disposition() / render_keep / is_self_keep）
// - 窗口是默认值：轮次 ≤ win_from 排除，≤ win_summarize 简写，其余保留原文
// - 手动标记覆盖窗口

// ---------------------------------------------------------------- 类型

export type ContextMark = 'keep' | 'exclude' | 'summarize';

export type ContextBlock = {
  kind: 'text' | 'tool' | 'tool_result';
  lines: string[];
  /** 工具调用的 api 名（如 fs_read_file）。简写时按工具自己的模板渲染 */
  api?: string;
  /** 工具调用的参数。简写时喂给模板，不直接显示 */
  input?: Record<string, unknown>;
  /** 工具卡初始审核状态。缺省 = 已确认（历史记录里的调用早就放行了） */
  approval?: 'pending' | 'approve' | 'reject';
  /** 危险工具：待审核时额外挂一个警告标记（照抄 MessageItem.vue 的 danger） */
  danger?: boolean;
};

export type MsgId = string;
export type TurnId = string;

/** 一条消息：id 在 action 里定好，进 state 后就是它 */
export type ContextMsg = {
  id: MsgId;
  block: ContextBlock;
  /** 出生帧：消息通过 action 进来那一刻写入 */
  bornFrame: number;
};

export type ContextTurn = {
  /** 轮 id：窗口、整轮标记都用它指代这一轮 */
  id: TurnId;
  /** 第几轮，1-based。窗口比较大小用 */
  no: number;
  /** 用户消息 id：整轮标记落在它上面 */
  userId: MsgId;
  user: string;
  /** 轮自己的出生帧（用户消息进来那一刻） */
  bornFrame: number;
  replies: ContextMsg[];
  /**
   * 助手连续干活的区间：这中间不画具体消息，只画一条快速上滚的带子。
   * 真实场景里这段可能几百次工具调用，全画出来既不可能也没意义。
   */
  bulk?: {count: number; from: number; to: number};
};

/** 消息标记表：消息 id → 标记 */
export type MsgMarks = Record<MsgId, ContextMark>;

export type Windows = {from: number; summarize: number};

export type ContextCompareProps = {
  /** 状态：由场景的时间轴算好，组件不自己 replay */
  state: ContextState;
  /** 当前帧。画面 = f(state, time)，同一 state+time 永远同一帧 */
  time: number;
  /** 单条消息淡入的时长（帧），默认 14 */
  fadeFrames?: number;
  /**
   * 消息列宽度（px）。不给就按有没有导航取默认：
   * 无导航 840（聚拢，适合单人镜头），有导航 1404（右侧要留 340 给浮层）。
   */
  width?: number;

  /**
   * 只画形状、不画正文。镜头拉远时用：
   * 整块被 scale 缩小时文字必然重采样发虚，与其糊着不如只留轮廓。
   */
  hideBody?: boolean;

  /**
   * 两套尺度之间的插值：0 = solo（导航关，消息独占），1 = withNav
   * （消息缩到 28px、导航放大到 24px）。数字全在 contextVars.ts 的 SCALES 里。
   */
  ratio?: number;

  /**
   * 镜头推近导航：0 = 原位，1 = 推到画面正中并放大 focusZoom 倍。
   *
   * 这一层**只动 transform，不动任何布局值** —— 镜头和布局是两层：
   * 组件多大、字号多少由 ratio/SCALES 决定，镜头只管从哪儿看、看多近。
   */
  focus?: number;

  /**
   * 镜头的放大倍率。别按宽度铺满算 —— 十轮导航放到 1920 宽，
   * 字号会到 85px、行高 230px，一屏只装得下四行，选不中最后几轮。
   * 1.5 → 字号 36px、行高约 97px，十行正好铺满高度。
   */
  focusZoom?: number;

  /**
   * 推近之后再往下挪一点（世界单位，正数朝下）。
   *
   * 推近是把导航中心对到画面正中，但导航的控件在最底下，放大后容易被裁出画面 ——
   * 要点的按钮看不见，光标也就取不到坐标。这个量由场景按帧喂，用于临时下移。
   * 和别的镜头量一样乘 focus：不推近时不产生任何位移。
   */
  panY?: number;

  /** 画布逻辑宽高，算镜头对准哪儿用 */
  canvasW?: number;
  canvasH?: number;

  /**
   * 输入区展开进度：0 = 完全收起，1 = 全部露出。
   * 和 ratio / focus 一样由场景按帧喂，组件不自己算时间。
   */
  inputOpen?: number;

  /**
   * 光标的落点：命中本行（data-click 前缀 === 本行 msgKey）时才显示动作按钮。
   * 由场景从 useClickCursor 取来喂，组件不自己算鼠标。
   */
  hoverTarget?: string;
  pressedTarget?: string;
};

// ---------------------------------------------------------------- 按钮定义

/** 顺序和文案照抄 MessageItem.vue 的 actionOptions */
export const ACTION_OPTIONS: {key: ContextMark; label: string; color: string}[] = [
  {key: 'keep', label: '保留', color: COLOR.accentGreen},
  {key: 'exclude', label: '排除', color: COLOR.accentRed},
  {key: 'summarize', label: '简写', color: COLOR.accentWarm},
];

const ACTION_COLOR: Record<ContextMark, string> = {
  keep: COLOR.accentGreen,
  exclude: COLOR.accentRed,
  summarize: COLOR.accentWarm,
};

/** 滚动滑过去的时长（帧）。太快像瞬移，太慢观众以为卡了 */
const SCROLL_FRAMES = 36;

// ---------------------------------------------------------------- 最终的处置判定

export type Disposition =
  | {kind: 'original'}
  | {kind: 'exclude'}
  /** 简写产物是多行：用户意图 / 调用清单 / 助手回复 */
  | {kind: 'brief'; lines: string[]};

/** 一轮的默认处置（无手动标记时），口径同前端 MessageNav / context.rs */
export const winDisposition = (no: number, w: Windows): 'exclude' | 'brief' | 'keep' =>
  no <= w.from ? 'exclude' : no <= w.summarize ? 'brief' : 'keep';

/** 一轮的处置（context.rs 的 disposition）：只看锚点标记，没标记走窗口 */
export const turnDisposition = (
  anchorMark: ContextMark | undefined,
  no: number,
  w: Windows,
): 'keep' | 'exclude' | 'brief' => {
  switch (anchorMark) {
    case 'keep':
      return 'keep';
    case 'exclude':
      return 'exclude';
    case 'summarize':
      return 'brief';
    default:
      return winDisposition(no, w);
  }
};

/**
 * 算一条消息最终怎么进上下文。msgId 是消息进 state 时定好的 id。
 *
 * 严格照抄 context.rs：
 * - `disposition`：只看**锚点（用户）**的标记；没标记按窗口（≤from 排除 / ≤summarize 简写）
 * - `render_keep`：整轮保留时，助手自己的 exclude/summarize 才逐条覆盖自身
 * - `render_exclude`：整轮排除时，助手自身的 `keep` 能自保
 * - 整轮简写：整轮压成一条合成文本，助手不单独存在
 */
export const resolveMessage = (
  turn: ContextTurn,
  msgId: MsgId,
  marks: MsgMarks,
  w: Windows,
): Disposition => {
  const kind = turnDisposition(marks[turn.userId], turn.no, w);
  const isUser = msgId === turn.userId;

  if (isUser) {
    if (kind === 'exclude') return {kind: 'exclude'};
    if (kind === 'brief') return {kind: 'brief', lines: briefTurnLines(turn)};
    return {kind: 'original'};
  }

  const own = marks[msgId];

  // ── 助手消息 ──
  // 整轮排除：只有自己的 keep 能自保
  if (kind === 'exclude') {
    return own === 'keep' ? {kind: 'original'} : {kind: 'exclude'};
  }
  // 整轮简写：合成成一条，助手不单独存在
  if (kind === 'brief') {
    return {kind: 'exclude'};
  }
  // 整轮保留：逐条覆盖
  if (own === 'exclude') return {kind: 'exclude'};
  if (own === 'summarize') {
    const ownBlock = turn.replies.find((m) => m.id === msgId)?.block;
    return {kind: 'brief', lines: ownBlock ? [briefBlock(ownBlock)] : []};
  }
  return {kind: 'original'};
};

/** 单条消息的简写：工具调用按工具模板压成一行 */
export const briefBlock = (b: ContextBlock): string => {
  if (b.kind === 'tool') return renderToolCall(b.api ?? '', b.input) || b.lines[0] || '';
  const text = b.lines.join('');
  return text.length > 26 ? `${text.slice(0, 26)}…` : text;
};

// ---------------------------------------------------------------- 内部：一条消息

const MessageRow: React.FC<{
  turn: ContextTurn;
  msgKey: MsgId;
  role: 'user' | 'assistant';
  lines: string[];
  tool?: boolean;
  mark?: ContextMark;
  hover?: ContextMark;
  pressed?: ContextMark;
  progress: number;
  /** 被排除：整条压暗 */
  dim?: boolean;
  /** 被简写：气泡换成虚线框的一行简述 */
  brief?: boolean;
  /** 这条消息最终的处置：原样 / 排除 / 简写。按钮亮哪个看它，不看手动标记 */
  disposition?: 'original' | 'exclude' | 'brief';
  /** 工具调用：初始审核状态（来自数据） */
  approval?: 'pending' | 'approve' | 'reject';
  /** 工具调用：这一帧的审核结果（来自 action，优先级更高） */
  review?: 'approve' | 'reject';
  /** 危险工具：待审核时挂警告标记 */
  danger?: boolean;
  interactive: boolean;
  onToggle?: (key: MsgId, mark: ContextMark) => void;
}> = ({
  msgKey,
  role,
  lines,
  tool,
  mark,
  hover,
  pressed,
  dim,
  brief,
  disposition,
  approval,
  review,
  danger,
  interactive,
  progress,
  onToggle,
}) => {
  const accent = role === 'user' ? COLOR.accentWarm : COLOR.accent;
  const markColor = mark ? ACTION_COLOR[mark] : undefined;

  // 工具卡的审核状态：action 优先，其次数据里的初始值，最后默认已确认
  const verdict = review ?? approval ?? 'approve';
  const badgeText =
    verdict === 'approve' ? '已确认' : verdict === 'reject' ? '已拒绝' : '需要确认';

  // 工具卡：首行是「工具名  参数」，其余是结果
  const toolLine = tool ? lines[0] ?? '' : '';
  const sep = toolLine.indexOf('  ');
  const toolName = sep > 0 ? toolLine.slice(0, sep) : toolLine;
  const toolArgs = sep > 0 ? toolLine.slice(sep).trim() : '';
  const toolResults = tool ? lines.slice(1).map((l) => l.replace(/^↩\s*/, '')) : [];

  // 动作按钮：默认隐藏，只有 hover 才显示（照抄 MessageItem.vue）。
  // 不按「有没有标记」常驻——打过标记的消息一直挂着按钮，画面就成了工具栏。
  const showActions = hover !== undefined || pressed !== undefined;

  return (
    <div
      data-msg={msgKey}
      className={`ctx-msg ${role === 'user' ? 'ctx-msg--user' : 'ctx-msg--assistant'}${tool || brief ? ' ctx-msg--wide' : ''}`}
      style={{
        opacity: progress * (dim ? 0.42 : 1),
        transform: `translateY(${Math.round((1 - progress) * 10)}px)`,
      }}
    >
      {/* role-label 行：你 / Agent + 时间 + 标记按钮（实际页面在气泡外） */}
      <div className="ctx-msg__head">
          <span className="ctx-msg__icon">
            <svg
              width={12}
              height={12}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
            >
              {role === 'user' ? (
                <>
                  <circle cx="12" cy="8" r="4" />
                  <path d="M4 21v-1a8 8 0 0 1 16 0v1" />
                </>
              ) : (
                <>
                  <rect x="4" y="7" width="16" height="12" rx="3" />
                  <path d="M9 3v4M15 3v4" />
                </>
              )}
            </svg>
          </span>
          <span className="ctx-msg__role" style={{color: accent}}>
            {role === 'user' ? '你' : 'Agent'}
          </span>
          {tool ? (
            <span
              className="ctx-tag"
              style={{
                background: `${COLOR.accent}1F`,
                borderColor: `${COLOR.accent}55`,
                color: COLOR.accent,
              }}
            >
              tool_use
            </span>
          ) : null}
          <span className="ctx-msg__time">12:31</span>

          {/* 标记按钮：始终显示（视频需要），真实 UI 是 hover 才出 */}
          <span className="ctx-actions" style={{opacity: showActions ? 1 : 0}}>
            {ACTION_OPTIONS.map((opt) => {
              // 亮哪个按钮看「这条消息最终的处置」，不看手动标记：
              //   original（原样）→ keep 亮；exclude → 排除亮；brief → 简写亮
              const active = disposition
                ? (disposition === 'original' ? 'keep' : disposition) === opt.key
                : mark === opt.key;
              const isHover = hover === opt.key;
              const isPress = pressed === opt.key;
              return (
                <span
                  key={opt.key}
                  data-click={`${msgKey}-${opt.key}`}
                  onClick={interactive && onToggle ? () => onToggle(msgKey, opt.key) : undefined}
                  className={[
                    'ctx-chip',
                    active ? 'ctx-chip--active' : '',
                    isHover ? 'ctx-chip--hover' : '',
                    isPress ? 'ctx-chip--pressed' : '',
                    interactive ? 'ctx-chip--interactive' : '',
                  ].join(' ')}
                  style={{'--ctx-mark': opt.color} as React.CSSProperties}
                >
                  {opt.label}
                </span>
              );
            })}

            {role === 'user' ? (
              <span className="ctx-chip ctx-chip--fork">⤴ 分叉</span>
            ) : null}
          </span>
      </div>

      <div
        className={[
          'ctx-msg__bubble',
          role === 'user' ? 'ctx-msg__bubble--user' : '',
          brief ? 'ctx-msg__bubble--brief' : '',
        ].join(' ')}
      >
        {tool ? (
          <div
            className={[
              'ctx-tool-card',
              verdict === 'reject' ? 'ctx-tool-card--rejected' : '',
              danger && verdict === 'pending' ? 'ctx-tool-card--danger' : '',
            ].join(' ')}
          >
            <div className="ctx-tool-head">
              {/* 危险工具在待审核时，徽标位置只挂「⚠ 危险操作」——
                  两个都挂，加上确认/拒绝按钮就是四个标记，太挤 */}
              {danger && verdict === 'pending' ? (
                <span className="ctx-tool-danger">⚠ 危险操作</span>
              ) : (
                <span className={`ctx-tool-badge ctx-tool-badge--${verdict}`}>
                  {badgeText}
                </span>
              )}
              <code className="ctx-tool-name">{toolName}</code>
              <span className="ctx-tool-args">{toolArgs}</span>
            </div>
            {/* 回执：工具的结果 / 被拒的理由。
                拒绝也得有 —— 自动拒绝时那一行就是错误信息 */}
            {toolResults.map((r, i) => (
              <div key={i} className="ctx-tool-result">
                {r}
              </div>
            ))}
            {/* 待确认：卡片底部给确认 / 拒绝 */}
            {verdict === 'pending' ? (
              <div className="ctx-tool-actions">
                <span
                  className="ctx-tool-btn ctx-tool-btn--ok"
                  data-click={`${msgKey}-approve`}
                >
                  确认执行
                </span>
                <span
                  className="ctx-tool-btn ctx-tool-btn--no"
                  data-click={`${msgKey}-reject`}
                >
                  拒绝
                </span>
              </div>
            ) : null}
          </div>
        ) : (
          lines.map((l, i) => (
            <div key={i} className="ctx-msg__line">
              {l}
            </div>
          ))
        )}
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 连续干活带子

/**
 * work 动作的画法：不画具体消息，画一条一直往上滚的工具卡带子，
 * 右上角计数从 1 涨到 count。跑完收成一行「已执行 N 次调用」。
 * 目的是让人感到「它自己干了很多」，而不是逐条看清每一个调用。
 */
/** 一次 work 往消息流里塞多少张模拟工具卡。几百次不可能全画，这些够把屏幕顶满 */
const WORK_ROWS = 24;

/** 走到 switch_mode 节点后，延迟这么多帧才开始切模式的翻牌动画 */
const MODE_SWITCH_DELAY = 24;

/**
 * work 的画法：不画带框的滚动条，而是往消息流里**真的塞一串工具卡**，
 * 一张张冒出来、把上面的顶出视野 —— 就像真实对话里连跑几百次调用那样。
 * 生成条数固定（WORK_ROWS），只在 span 这段时间里逐条出现，不会撑起几百个 DOM。
 */
const WorkStream: React.FC<{bulk: {count: number; from: number; to: number}; time: number}> = ({
  bulk,
  time,
}) => {
  const span = Math.max(1, bulk.to - bulk.from);
  const nodes: React.ReactNode[] = [];

  for (let i = 0; i < WORK_ROWS; i++) {
    const born = bulk.from + (span * i) / WORK_ROWS;
    if (time < born) break;
    const p = Math.min(1, (time - born) / 8);
    const call = workCall(i);
    nodes.push(
      <div
        key={`work-${i}`}
        className="ctx-msg ctx-msg--assistant ctx-msg--wide"
        style={{opacity: p, transform: `translateY(${Math.round((1 - p) * 10)}px)`}}
      >
        <div className="ctx-tool-card">
          <div className="ctx-tool-head">
            <span className="ctx-tool-badge ctx-tool-badge--approve">已执行</span>
            <code className="ctx-tool-name">{call.api}</code>
            <span className="ctx-tool-args">{paramsText(call.api, call.input)}</span>
          </div>
        </div>
      </div>,
    );
  }

  // 全部跑完，末尾补一行汇总，别让人以为还在跑
  if (time >= bulk.to) {
    nodes.push(
      <div key="work-done" className="ctx-msg ctx-msg--assistant" style={{opacity: 1}}>
        <div
          className="ctx-msg__bubble"
          style={{fontFamily: 'var(--ctx-mono)', fontSize: 39, color: 'var(--ctx-text)'}}
        >
          ✓ 已执行 {bulk.count} 次工具调用
        </div>
      </div>,
    );
  }

  return <>{nodes}</>;
};

// ---------------------------------------------------------------- 主组件

export const ContextCompare: React.FC<ContextCompareProps> = ({
  state,
  time,
  fadeFrames = 14,
  width,
  hideBody = false,
  ratio = 0,
  focus = 0,
  focusZoom = 1.5,
  panY = 0,
  canvasW = 1920,
  canvasH = 1080,
  inputOpen = 0,
  hoverTarget,
  pressedTarget,
}) => {
  const {
    turns,
    marks,
    markAt,
    windows,
    selectedKey,
    bulkKeys,
    onlyInContext,
    scrollTo,
    scrollAt,
    stick,
    reviews,
    nav,
    inputBar,
    typing,
    toolbar,
    mode,
    modePrev,
    current,
    nodeAt,
  } = state;

  // ── 流程这一块：状态里只有「当前停在哪个节点」，显示什么由节点类型决定。
  // 图是唯一数据源（flowGraph）—— 待选卡片就是出边，链路就是这条分支还没走的节点，
  // 这里不另存一份，不会和图上对不上
  const curNode = nodeOf(current);
  const isTalk = curNode?.type === 'user_talk';
  const flowChoices = isTalk ? nextNodes(current).map(asChoice) : [];
  const flowChain = isTalk ? [] : branchChain(current).map(asChoice);
  const chainCur = Math.max(
    0,
    flowChain.findIndex((n) => n.id === current),
  );
  const chainAt = flowChain.map((n) => nodeAt[n.id]);
  const choicesAt = nodeAt[current];

  // 模式刚被切了多久（帧）：停在 switch_mode 节点时才有值。
  // 切模式是流程走到的，不是人点的 —— 输入框下面那个「模式」要因此亮一下
  // 走到 switch_mode 节点后先停一下再翻牌：MODE_SWITCH_DELAY 帧里名字还是旧的
  const modeAge =
    curNode?.type === 'switch_mode' && nodeAt[current] !== undefined
      ? time - nodeAt[current] - MODE_SWITCH_DELAY
      : undefined;

  // ── 布局层：三段尺度之间插值。尺寸数字只住在 SCALES 里，这里不出现 px
  // ratio = 走到 withNav；inputOpen = 再走到 withInput（输入区占位，整屏收一档）
  const sc = lerpScale(ratio, inputOpen);
  const navFont = sc.navFont;
  const navWidth = sc.navWidth;
  // 消息列 + 导航当一整块居中。三段的 colW / navWidth 都是连续变的，
  // 居中量跟着连续变，不会横跳（正文不切换对齐方式那条规矩仍然守着）。
  // 导航贴在消息列右边，不贴画布右边 —— 贴画布的话缩小后中间会空一条。
  const colW = (width ?? sc.msgWidth) * sc.msgZoom;
  const totalW = colW + (nav ? 30 + navWidth : 0);
  const colLeft = Math.max(0, (canvasW - totalW) / 2);
  const navLeft = colLeft + colW + 30;

  const boxH = canvasH;
  // ── 镜头层：纯 transform，不改上面任何一个布局值。
  // 屏标 = world * s + t。想让导航中心 (ncx, ncy) 落在画面正中，t = 画布中心 - ncx*s。
  // 但 t 也要乘 focus —— 否则 focus=0、s=1 时 t 还等于「对准导航」那个偏移量，
  // 画面会被整体推走半个屏幕。乘上 focus，焦点外就退回恒等变换。
  const s = 1 + (focusZoom - 1) * focus;
  const ncx = navLeft + navWidth / 2;
  const camX = (canvasW / 2 - ncx * s) * focus;
  // panY 是推近之后的追加下移：同样乘 focus，焦点外一点不动
  const camY = ((boxH / 2) * (1 - s) + panY) * focus;

  // Studio 里直接点：状态只能由 action 改，这里不接回调
  const interactive = false;
  const onToggle = undefined;

  // 每条消息的出生帧在它进 state 时写好了；这里按 id 查
  const bornAt = (id: MsgId): number | undefined => {
    for (const t of turns) {
      if (t.userId === id) return t.bornFrame;
      const m = t.replies.find((r) => r.id === id);
      if (m) return m.bornFrame;
    }
    return undefined;
  };
  const prog = (id: MsgId) => {
    const at = bornAt(id);
    if (at === undefined) return 1;
    const p = (time - at) / fadeFrames;
    return p <= 0 ? 0 : p >= 1 ? 1 : p;
  };

  const leftRef = useRef<HTMLDivElement>(null);

  // 滚动动画：目标变了就从当前位置滑过去，不瞬间跳。
  // scrollTo 是 state 给的，起始帧记在 scrollAt 上。
  const animRef = useRef<{key: string; startTop: number; at: number} | null>(null);

  useLayoutEffect(() => {
    const el = leftRef.current;
    if (!el) return;
    if (!stick && !scrollTo) {
      animRef.current = null;
      el.scrollTop = el.scrollHeight;
      return;
    }
    // 目标：吸底 = 最底；否则 = 那条消息的顶部（减去上边 padding）
    let targetTop: number;
    if (stick) {
      targetTop = Math.max(0, el.scrollHeight - el.clientHeight);
    } else {
      const msg = el.querySelector<HTMLElement>(`[data-msg="${scrollTo}"]`);
      // offsetTop 与 el.offsetTop 同参考系（外层 positioned wrapper），相减即内容坐标
      targetTop = msg ? Math.max(0, msg.offsetTop - el.offsetTop - 36) : el.scrollHeight;
    }

    const key = stick ? 'stick' : `${scrollTo}@${scrollAt ?? -1}`;
    if (!animRef.current || animRef.current.key !== key) {
      animRef.current = {key, startTop: el.scrollTop, at: time};
    }
    const a = animRef.current;
    const p = Math.min(1, Math.max(0, (time - a.at) / SCROLL_FRAMES));
    const e = p < 0.5 ? 2 * p * p : 1 - ((-2 * p + 2) * (-2 * p + 2)) / 2;
    el.scrollTop = a.startTop + (targetTop - a.startTop) * e;
  });

  // —— 左栏：每条消息
  const leftNodes: React.ReactNode[] = [];

  // 光标落在哪条消息上：data-click 的前缀就是 msgKey（u1-summarize → u1）
  const rowOf = (t?: string) => (t ? t.split('-')[0] : undefined);
  const hoverRow = rowOf(hoverTarget);
  const pressedRow = rowOf(pressedTarget);
  for (const t of turns) {
    const uk = t.userId;
    const uMark = marks[uk];

    const disp = resolveMessage(t, uk, marks, windows);

    // 渲染视图下整轮简写：塌成一条多行简写块，助手不再单独出现
    if (onlyInContext && disp.kind === 'brief') {
      leftNodes.push(
        <MessageRow
          key={uk}
          turn={t}
          msgKey={uk}
          role="user"
          lines={disp.lines}
          brief
          disposition="brief"
          hover={hoverRow === uk ? 'keep' : undefined}
          pressed={pressedRow === uk ? 'keep' : undefined}
          interactive={false}
          progress={prog(uk)}
        />,
      );
      continue;
    }

    // 渲染视图下整轮排除：用户锚点不画，只留自保的助手
    if (!(onlyInContext && disp.kind === 'exclude')) {
      leftNodes.push(
        <MessageRow
          key={uk}
          turn={t}
          msgKey={uk}
          role="user"
          lines={[t.user]}
          disposition={disp.kind}
          hover={hoverRow === uk ? 'keep' : undefined}
          pressed={pressedRow === uk ? 'keep' : undefined}
          mark={uMark}
          interactive={onlyInContext ? false : interactive}
          progress={prog(uk)}
          onToggle={onToggle}
        />,
      );
    }

    // 助手连续干活的区间：不画消息，画一条快速上滚的带子
    // 助手连续干活的区间：往流里塞一串工具卡，一张张冒出来
    if (t.bulk && time >= t.bulk.from) {
      leftNodes.push(<WorkStream key={`${t.id}-work`} bulk={t.bulk} time={time} />);
    }

    // tool_result 在界面上并回所属 tool 气泡（MessageItem.vue 的 messageShape），
    // 不单独成气泡。先归并成一项一项，再渲染。
    const items: {msg: ContextMsg; results: string[]}[] = [];
    for (const m of t.replies) {
      if (m.block.kind === 'tool_result') {
        const last = items[items.length - 1];
        if (last) last.results.push(...m.block.lines);
        continue;
      }
      items.push({msg: m, results: []});
    }

    for (const {msg: m, results} of items) {
      const ak = m.id;
      // 渲染视图下被排除的 assistant 不显示
      if (onlyInContext && resolveMessage(t, ak, marks, windows).kind === 'exclude') {
        continue;
      }
      const aMark = marks[ak];
      const isBrief = aMark === 'summarize';
      const isDim = aMark === 'exclude';
      // 最终处置（和上面那个「渲染视图下跳过」用的是同一个函数）
      const aDisp = resolveMessage(t, ak, marks, windows).kind;
      const lines = isBrief
        ? [briefBlock(m.block)]
        : results.length
          ? [...m.block.lines, ...results.map((x) => `↩ ${x}`)]
          : m.block.lines;

      leftNodes.push(
        <MessageRow
          key={ak}
          turn={t}
          msgKey={ak}
          hover={hoverRow === ak ? 'keep' : undefined}
          pressed={pressedRow === ak ? 'keep' : undefined}
          role="assistant"
          lines={lines}
          tool={isBrief ? false : m.block.kind === 'tool'}
          mark={aMark}
          brief={isBrief}
          disposition={aDisp}
          dim={isDim}
          review={m.block.kind === 'tool' ? reviews[ak] : undefined}
          approval={m.block.kind === 'tool' ? m.block.approval : undefined}
          danger={m.block.kind === 'tool' ? m.block.danger : undefined}
          interactive={onlyInContext ? false : interactive}
          progress={prog(ak)}
          onToggle={onToggle}
        />,
      );
    }
  }

  return (
    // 画布：镜头这一层只负责「从哪儿看」。外面再套一层 overflow:hidden，
    // 推近时超出画面的部分自然裁掉，不影响里面的布局
    <div style={{position: 'absolute', inset: 0, overflow: 'hidden'}}>
      <div
        className={`ctx-root${hideBody ? ' ctx-root--shapes' : ''}`}
        style={{
          ...ctxVars,
          position: 'relative',
          width: canvasW,
          height: boxH,
          // 一律靠左：导航开没开都别再切换对齐方式，
          // 否则导航一出现消息列会横向跳一下
          justifyContent: 'flex-start',
          // 镜头：平移 + 等比放大，不动任何布局值。
          // 缩放必然重采样，但这是镜头语言（看近一点），不是排版手段
          transform: `translate(${camX}px, ${camY}px) scale(${s})`,
          transformOrigin: '0 0',
        }}
      >
      {/* 主体：消息列表。宽度由 SCALES 给，缩放由 SCALES.msgZoom 给 ——
          换尺度只改那一处数字，这里不出现 px。导航浮层是 absolute，
          位置自己算，不再靠 padding-right 给它腾地方 */}
      <div
        className="ctx-col"
        style={{
          width: width ?? sc.msgWidth,
          flexShrink: 0,
          // 居中量是世界单位 —— ctx-col 自己带 zoom，外边距会被一起缩
          marginLeft: colLeft / sc.msgZoom,
          // 消息列整体缩放：字号、间距、气泡一起走，不用逐个改 CSS
          zoom: sc.msgZoom,
        }}
      >
        {/* 滚动区盒子：上下留白在盒子外，内容怎么滚都贴不到边 */}
        <div
          style={{
            position: 'relative',
            flex: 1,
            minHeight: 0,
            display: 'flex',
            margin: '40px 0',
          }}
        >
          <div
            className="ctx-panel ctx-panel--left"
            ref={leftRef}
            style={{flex: 1, minHeight: 0}}
          >
            <div className="ctx-panel__inner">{leftNodes}</div>
          </div>

          {/* 取消吸底后浮一个回底箭头，点了恢复吸底 */}
          {!stick ? (
            <div className="ctx-scroll-bottom" data-click="scroll-bottom">
              <svg
                width={16}
                height={16}
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth={2}
                strokeLinecap="round"
                strokeLinejoin="round"
              >
                <path d="M12 5v13M6 12l6 6 6-6" />
              </svg>
            </div>
          ) : null}
        </div>

        {/* 输入区：默认不出现。展开用 grid-template-rows 0fr → 1fr ——
            内容多高就长多高，不写死像素；上面滚动盒子 flex:1 自动让位，
            吸底逻辑一个字不用改。进度由场景喂，和导航那套 ratio 一个路子 */}
        {inputBar ? (
          <div
            style={{
              display: 'grid',
              gridTemplateRows: `${inputOpen}fr`,
              flexShrink: 0,
            }}
          >
            <div style={{overflow: 'hidden', minHeight: 0}}>
              <div style={{opacity: inputOpen}}>
                <ChatInput
                  choices={flowChoices}
                  choicesAt={choicesAt}
                  chain={flowChain}
                  chainAt={chainAt}
                  cur={chainCur}
                  time={time}
                  toolbar={toolbar}
                  mode={mode}
                  modePrev={modePrev}
                  modeAge={modeAge}
                  typingText={typing?.text}
                  typingAt={typing?.at}
                />
              </div>
            </div>
          </div>
        ) : null}
      </div>

      {/* 消息导航：absolute 浮在消息区右侧（照抄 MessageNav 的定位）。
          默认不显示，讲导航时才用 nav(true) 打开。
          位置和宽度由 ratio / focus 算出来 —— 推近时它自己挪到中间并铺满 */}
      {nav ? (
        <div
          style={{
            position: 'absolute',
            top: 0,
            bottom: 0,
            left: navLeft,
            width: navWidth,
            // 字号基准：NavPanel.css 里所有 em 都相对它
            fontSize: navFont,
            display: 'flex',
            flexDirection: 'column',
            minHeight: 0,
          }}
        >
          <div
            className="ctx-col__title"
            style={{fontSize: navFont * 0.86, marginBottom: navFont * 0.5}}
          >
            消息导航
          </div>
          <NavPanel
            turns={turns}
            marks={marks}
            windows={windows}
            selectedKey={selectedKey}
            bulkKeys={bulkKeys}
            interactive={interactive}
            onlyInContext={onlyInContext}
            time={time}
            markAt={markAt}
          />
        </div>
      ) : null}
      </div>
    </div>
  );
};
