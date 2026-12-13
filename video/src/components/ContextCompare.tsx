import React, {useLayoutEffect, useRef} from 'react';
import {COLOR} from '../theme';
import {ctxVars} from './contextVars';
import {NavPanel} from './NavPanel';
import type {CursorState} from './ClickCursor';
import {
  bornFrames,
  doneBy,
  parseTarget,
  replay,
  type TimedAction,
} from './contextActions';
import './ContextCompare.css';

// 上下文对照组件：左 = 你看到的记录，右 = 实际发给 API 的 messages。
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
  /** 工具卡初始审核状态。缺省 = 已确认（历史记录里的调用早就放行了） */
  approval?: 'pending' | 'approve' | 'reject';
  /** 危险工具：待审核时额外挂一个警告标记（照抄 MessageItem.vue 的 danger） */
  danger?: boolean;
};

export type ContextTurn = {
  /** 第几轮，1-based。窗口按它算 */
  no: number;
  user: string;
  replies: ContextBlock[];
};

/** 消息键：`用户消息` 用 `u{轮号}`，助手消息用 `a{轮号}-{序号}` */
export type MsgKey = string;

export const userKey = (turn: number): MsgKey => `u${turn}`;
export const assistantKey = (turn: number, idx: number): MsgKey => `a${turn}-${idx}`;

/** 消息键 → 该轮的轮号 */
export const turnOfKey = (key: MsgKey): number => {
  const n = parseInt(key.replace(/^[ua]/, ''), 10);
  return Number.isFinite(n) ? n : 0;
};

/** 消息标记表：消息键 → 标记 */
export type MsgMarks = Record<MsgKey, ContextMark>;

export type Windows = {from: number; summarize: number};

export type ContextCompareProps = {
  /** 完整消息内容：所有文字都在这里 */
  msgs: ContextTurn[];
  /** 动作流：每条带生效帧，组件按 time 取前缀重放 */
  flow: TimedAction[];
  /** 当前帧。画面 = f(msgs, flow, time)，同一 time 永远同一帧 */
  time: number;

  /** 鼠标状态：只用来点亮悬停 / 按下的按钮 */
  cursor?: CursorState;
  /** 视频里按钮必须常显，否则观众看不到点的是什么 */
  alwaysShowActions?: boolean;
  /** 单条消息淡入的时长（帧），默认 14 */
  fadeFrames?: number;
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

// ---------------------------------------------------------------- 最终的处置判定

export type Disposition =
  | {kind: 'original'}
  | {kind: 'exclude'}
  | {kind: 'brief'; text: string};

/** 一轮的默认处置（无手动标记时），口径同前端 MessageNav / context.rs */
export const winDisposition = (turn: number, w: Windows): 'exclude' | 'brief' | 'keep' =>
  turn <= w.from ? 'exclude' : turn <= w.summarize ? 'brief' : 'keep';

/** 一轮的处置（context.rs 的 disposition）：只看锚点标记，没标记走窗口 */
export const turnDisposition = (
  anchorMark: ContextMark | undefined,
  turn: number,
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
      return winDisposition(turn, w);
  }
};

/**
 * 算一条消息最终怎么进上下文。
 *
 * 严格照抄 context.rs：
 * - `disposition`：只看**锚点（用户）**的标记；没标记按窗口（≤from 排除 / ≤summarize 简写）
 * - `render_keep`：整轮保留时，助手自己的 exclude/summarize 才逐条覆盖自身
 * - `render_exclude`：整轮排除时，助手自身的 `keep` 能自保
 * - 整轮简写：整轮压成一条合成文本，助手不单独存在
 */
export const resolveMessage = (
  turns: ContextTurn[],
  key: MsgKey,
  marks: MsgMarks,
  w: Windows,
): Disposition => {
  const turn = turnOfKey(key);
  const t = turns.find((x) => x.no === turn);
  if (!t) return {kind: 'exclude'};

  const isUser = key === userKey(turn);
  const own = marks[key];
  const kind = turnDisposition(marks[userKey(turn)], turn, w);

  if (isUser) {
    if (kind === 'exclude') return {kind: 'exclude'};
    if (kind === 'brief') return {kind: 'brief', text: briefOf(t)};
    return {kind: 'original'};
  }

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
  if (own === 'summarize') return {kind: 'brief', text: briefOf(t)};
  return {kind: 'original'};
};

/** 简写产物：纯规则，不调模型（context.rs 的 summarize_turn） */
export const briefOf = (t: ContextTurn): string => {
  const tools = t.replies
    .filter((r) => r.kind === 'tool')
    .flatMap((r) => r.lines)
    .join(' / ');
  const reply = t.replies.find((r) => r.kind === 'text')?.lines[0] ?? '';
  return `用户：${t.user}${tools ? `  调用：${tools}` : ''} 助手：${reply}…`;
};

/** 单条消息的简写：工具调用压成一行「调用了什么」 */
export const briefBlock = (b: ContextBlock): string => {
  if (b.kind === 'tool') return `调用 ${b.lines[0] ?? ''}`;
  const text = b.lines.join('');
  return text.length > 26 ? `${text.slice(0, 26)}…` : text;
};

// ---------------------------------------------------------------- 内部：一条消息

const MessageRow: React.FC<{
  turn: ContextTurn;
  msgKey: MsgKey;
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
  /** 工具调用：初始审核状态（来自数据） */
  approval?: 'pending' | 'approve' | 'reject';
  /** 工具调用：这一帧的审核结果（来自 action，优先级更高） */
  review?: 'approve' | 'reject';
  /** 危险工具：待审核时挂警告标记 */
  danger?: boolean;
  alwaysShow: boolean;
  interactive: boolean;
  onToggle?: (key: MsgKey, mark: ContextMark) => void;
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
  approval,
  review,
  danger,
  alwaysShow,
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

  // 动作按钮：默认隐藏，hover 或已有标记时显示（照抄 MessageItem.vue）
  const showActions =
    alwaysShow || mark !== undefined || hover !== undefined || pressed !== undefined;

  return (
    <div
      data-msg={msgKey}
      className={`ctx-msg ${role === 'user' ? 'ctx-msg--user' : 'ctx-msg--assistant'}${tool ? ' ctx-msg--wide' : ''}`}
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
              const active = mark === opt.key;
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
              <span className={`ctx-tool-badge ctx-tool-badge--${verdict}`}>
                {badgeText}
              </span>
              {/* 危险工具在待审核时要显眼，已处理完就不用再吓人 */}
              {danger && verdict === 'pending' ? (
                <span className="ctx-tool-danger">⚠ 危险操作</span>
              ) : null}
              <code className="ctx-tool-name">{toolName}</code>
              <span className="ctx-tool-args">{toolArgs}</span>
            </div>
            {/* 拒绝之后没有结果可看 */}
            {verdict === 'reject'
              ? null
              : toolResults.map((r, i) => (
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

// ---------------------------------------------------------------- 内部：右侧一行

const PayloadRow: React.FC<{
  turn: number;
  role: 'user' | 'assistant';
  parts: string[];
  progress: number;
  color: string;
}> = ({turn, role, parts, progress, color}) => (
  <div
    className="ctx-row"
    style={{
      opacity: progress,
      transform: `translateY(${Math.round((1 - progress) * 10)}px)`,
      ['--ctx-mark' as string]: color,
    }}
  >
    <span className="ctx-row__turn">T{turn}</span>
    <span className={`ctx-row__role ctx-row__role--${role}`}>{role}</span>
    <span className="ctx-row__text">{parts.join(' · ')}</span>
  </div>
);

// ---------------------------------------------------------------- 主组件

export const ContextCompare: React.FC<ContextCompareProps> = ({
  msgs,
  flow,
  time,
  cursor,
  alwaysShowActions = true,
  fadeFrames = 14,
}) => {
  // 前缀切片 → 重放 → 状态。没有内部 state
  const {
    turns,
    marks,
    windows,
    selectedKey,
    bulkKeys,
    onlyInContext,
    scrollTo,
    stick,
    reviews,
  } = replay(
    msgs,
    doneBy(flow, time).map((e) => e.action),
  );

  // 鼠标只影响高亮，不改状态
  const hover = parseTarget(cursor?.hoverTarget);
  const pressed = parseTarget(cursor?.pressedTarget);

  // Studio 里直接点：状态只能由 action 改，这里不接回调
  const interactive = false;
  const onToggle = undefined;

  // 每条消息的出现进度：按出生帧算，跳帧倒放都对
  const born = bornFrames(flow);
  const prog = (key: MsgKey) => {
    const at = born[key];
    if (at === undefined) return 1;
    const p = (time - at) / fadeFrames;
    return p <= 0 ? 0 : p >= 1 ? 1 : p;
  };

  const leftRef = useRef<HTMLDivElement>(null);

  // 吸底：每帧滚到最底（新消息进来自然跟着走）
  // 滚到某条：把那条对齐到列表顶部
  useLayoutEffect(() => {
    const el = leftRef.current;
    if (!el) return;
    if (stick || !scrollTo) {
      el.scrollTop = el.scrollHeight;
      return;
    }
    const msg = el.querySelector<HTMLElement>(`[data-msg="${scrollTo}"]`);
    // offsetTop 与 el.offsetTop 同参考系（外层 positioned wrapper），相减即内容坐标
    el.scrollTop = msg ? Math.max(0, msg.offsetTop - el.offsetTop - 12) : el.scrollHeight;
  });

  // —— 左栏：每条消息
  const leftNodes: React.ReactNode[] = [];
  for (const t of turns) {
    const uk = userKey(t.no);
    const uMark = marks[uk];
    const uHover = hover?.key === uk ? hover.mark : undefined;
    const uPress = pressed?.key === uk ? pressed.mark : undefined;

    // 渲染视图：只显示会进上下文的消息（口径同后端 context_entries）
    if (onlyInContext) {
      const anchorDisp = resolveMessage(turns, uk, marks, windows);

      // 整轮排除：只留自保的 assistant
      if (anchorDisp.kind === 'exclude') {
        t.replies.forEach((r, i) => {
          if (r.kind === 'tool_result') return;
          const ak = assistantKey(t.no, i);
          if (resolveMessage(turns, ak, marks, windows).kind === 'exclude') return;
          leftNodes.push(
            <MessageRow
              key={ak}
              turn={t}
              msgKey={ak}
              role="assistant"
              lines={r.lines}
              tool={r.kind === 'tool'}
              alwaysShow={false}
              interactive={false}
              progress={prog(ak)}
            />,
          );
        });
        continue;
      }

      // 简写：整轮塌成一条合成消息
      if (anchorDisp.kind === 'brief') {
        leftNodes.push(
          <MessageRow
            key={uk}
            turn={t}
            msgKey={uk}
            role="user"
            lines={[anchorDisp.text]}
            alwaysShow={false}
            interactive={false}
            progress={prog(uk)}
          />,
        );
        continue;
      }
    }

    leftNodes.push(
      <MessageRow
        key={uk}
        turn={t}
        msgKey={uk}
        role="user"
        lines={[t.user]}
        mark={uMark}
        hover={uHover}
        pressed={uPress}
        alwaysShow={onlyInContext ? false : alwaysShowActions}
        interactive={onlyInContext ? false : interactive}
        progress={prog(uk)}
        onToggle={onToggle}
      />,
    );

    // tool_result 在界面上并回所属 tool 气泡（MessageItem.vue 的 messageShape），
    // 不单独成气泡。先归并成一项一项，再渲染。
    const items: {block: ContextBlock; index: number; results: string[]}[] = [];
    t.replies.forEach((r, i) => {
      if (r.kind === 'tool_result') {
        const last = items[items.length - 1];
        if (last) last.results.push(...r.lines);
        return;
      }
      items.push({block: r, index: i, results: []});
    });

    for (const {block: r, index: i, results} of items) {
      const ak = assistantKey(t.no, i);
      // 渲染视图下被排除的 assistant 不显示
      if (onlyInContext && resolveMessage(turns, ak, marks, windows).kind === 'exclude') {
        continue;
      }
      const aMark = marks[ak];
      const aHover = hover?.key === ak ? hover.mark : undefined;
      const aPress = pressed?.key === ak ? pressed.mark : undefined;
      const isBrief = aMark === 'summarize';
      const isDim = aMark === 'exclude';
      const lines = isBrief
        ? [briefBlock(r)]
        : results.length
          ? [...r.lines, ...results.map((x) => `↩ ${x}`)]
          : r.lines;

      leftNodes.push(
        <MessageRow
          key={ak}
          turn={t}
          msgKey={ak}
          role="assistant"
          lines={lines}
          tool={isBrief ? false : r.kind === 'tool'}
          mark={aMark}
          hover={aHover}
          pressed={aPress}
          brief={isBrief}
          dim={isDim}
          review={r.kind === 'tool' ? reviews[ak] : undefined}
          approval={r.kind === 'tool' ? r.approval : undefined}
          danger={r.kind === 'tool' ? r.danger : undefined}
          alwaysShow={onlyInContext ? false : alwaysShowActions}
          interactive={onlyInContext ? false : interactive}
          progress={prog(ak)}
          onToggle={onToggle}
        />,
      );
    }
  }

  // —— 右栏：真实 messages[]（逐条 DB 消息，再按 convert_messages 合并连续同 role）
  type PayloadLine = {
    turn: number;
    role: 'user' | 'assistant';
    parts: string[];
    color: string;
  };
  const lines: PayloadLine[] = [];

  const pushLine = (turn: number, role: 'user' | 'assistant', part: string, color: string) => {
    const last = lines[lines.length - 1];
    if (last && last.role === role) {
      // 两条相邻 assistant 文本会合并成一条 assistant
      last.parts.push(part);
    } else {
      lines.push({turn, role, parts: [part], color});
    }
  };

  for (const t of turns) {
    const uk = userKey(t.no);
    const anchor = resolveMessage(turns, uk, marks, windows);
    if (anchor.kind === 'exclude') {
      // 整轮排除，只有助手 keep 能自保；tool_result 不参与标记，不可能自保
      t.replies.forEach((r, i) => {
        if (r.kind === 'tool_result') return;
        const ak = assistantKey(t.no, i);
        const d = resolveMessage(turns, ak, marks, windows);
        if (d.kind !== 'exclude') {
          pushLine(t.no, 'assistant', 'self_keep', COLOR.accentGreen);
        }
      });
      continue;
    }
    if (anchor.kind === 'brief') {
      pushLine(t.no, 'user', anchor.text, COLOR.accentWarm);
      continue;
    }
    // 原文：逐条渲染；tool_result 是独立的 user 消息（界面上却并回 assistant 气泡）
    pushLine(t.no, 'user', t.user, COLOR.accentWarm);
    t.replies.forEach((r, i) => {
      const ak = assistantKey(t.no, i);
      const d = resolveMessage(turns, ak, marks, windows);
      if (d.kind === 'exclude') return;
      if (r.kind === 'tool_result') {
        pushLine(t.no, 'user', `tool_result: ${r.lines[0] ?? ''}`, COLOR.accentGreen);
      } else if (r.kind === 'tool') {
        pushLine(t.no, 'assistant', `tool_use: ${r.lines[0] ?? ''}`, COLOR.accent);
      } else {
        pushLine(t.no, 'assistant', r.lines.join(' '), COLOR.accent);
      }
    });
  }

  const totalMsgs = lines.length;

  // 未处置时 messages[] 的条数（用户锚点 + 合并后的回复）
  const baseMsgs = turns.reduce((n, t) => {
    let lastRole = 'user';
    let count = 1; // 用户锚点
    for (const r of t.replies) {
      const role = r.kind === 'tool_result' ? 'user' : 'assistant';
      if (role !== lastRole) count += 1;
      lastRole = role;
    }
    return n + count;
  }, 0);

  return (
    <div className="ctx-root" style={{...ctxVars, position: 'relative'}}>
      {/* 主体：消息列表。宽度写死，不随容器伸缩 —— 气泡的 85% 才稳定。
          右侧留出导航宽度（实际页面 padding-right:76 给收起态横条，
          视频里导航展开，留白加大到 340，避免压住气泡） */}
      <div
        className="ctx-col"
        style={{width: 1404, flexShrink: 0, paddingRight: 340}}
      >
        <div className="ctx-col__title">你看到的记录 · 每条消息可标</div>
        <div style={{position: 'relative', flex: 1, minHeight: 0, display: 'flex'}}>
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
      </div>

      {/* 消息导航：absolute 浮在消息区右侧（照抄 MessageNav 的定位） */}
      <div
        style={{
          position: 'absolute',
          top: 0,
          bottom: 0,
          right: 10,
          width: 320,
          display: 'flex',
          flexDirection: 'column',
          minHeight: 0,
        }}
      >
        <div className="ctx-col__title">消息导航</div>
        <NavPanel
          turns={turns}
          marks={marks}
          windows={windows}
          selectedKey={selectedKey}
          bulkKeys={bulkKeys}
          hover={hover}
          pressed={pressed}
          interactive={interactive}
          onlyInContext={onlyInContext}
        />
      </div>
    </div>
  );
};
