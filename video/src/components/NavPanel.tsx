import React, {useLayoutEffect, useRef} from 'react';
import {ctxVars} from './contextVars';
import './NavPanel.css';
import {
  type ContextMark,
  type ContextTurn,
  type MsgId,
  type TurnId,
  type MsgMarks,
  type Windows,
  turnDisposition,
} from './ContextCompare';
import {tokensOfTurn} from './contextActions';

// 消息导航列表 —— 照抄 frontend/src/components/MessageNav.vue 的展开态。
//
// 只按「轮」列用户消息（每轮的锚点），每行：序号 / 预览 / token / 状态 / 横条。
// 底部是窗口控制器。选中某轮后出现批量标记条。

/** MessageNav 的 bulkLabel 顺序：保留 / 简写 / 排除 */
const BULK_OPTIONS: {key: ContextMark; label: string}[] = [
  {key: 'keep', label: '保留'},
  {key: 'summarize', label: '简写'},
  {key: 'exclude', label: '排除'},
];

/** 状态标签文字，与 MessageNav 的 statusLabel 一致 */
const STATUS_LABEL: Record<string, string> = {
  original: '原文',
  keep: '保留',
  summarize: '简写',
  exclude: '排除',
};

export type NavPanelProps = {
  turns: ContextTurn[];
  marks: MsgMarks;
  windows: Windows;
  /** 当前选中的轮（轮 id） */
  selectedKey?: TurnId;
  /** 拖动多选中的轮，一起高亮 */
  bulkKeys?: TurnId[];
  hover?: {key?: TurnId; mark?: ContextMark};
  pressed?: {key?: TurnId; mark?: ContextMark};
  interactive?: boolean;
  /** 只显示会进上下文的消息（导航底部的「渲染视图」） */
  onlyInContext?: boolean;
  /** 当前帧：算「被排除的轮淡出」的进度用 */
  time?: number;
  /** 标记生效帧，同上 */
  markAt?: Record<MsgId, number>;
  /** 展开态（实际页面默认收起成窄横条，hover 展开） */
  expanded?: boolean;
  onSelect?: (key: TurnId) => void;
  onBulk?: (mark: ContextMark) => void;
  onToggleOnly?: () => void;
};

/** 一轮的状态：手动标记优先，否则按窗口判定 */
const statusOf = (
  turns: ContextTurn[],
  key: TurnId,
  marks: MsgMarks,
  windows: Windows,
): string => {
  const turn = turns.find((t) => t.id === key);
  if (!turn) return 'original';
  const mark = marks[turn.userId];
  if (mark === 'keep' || mark === 'exclude' || mark === 'summarize') {
    return mark;
  }
  switch (turnDisposition(marks[turn.userId], turn.no, windows)) {
    case 'exclude':
      return 'exclude';
    case 'brief':
      return 'summarize';
    default:
      return 'original';
  }
};

/** 每轮自身的 token 估算（视频用固定口径，不追求精确）。
 *  口径统一走 contextActions.tokensOfTurn —— 别在这儿另算一份 */
const tokensOf = (t: ContextTurn): number => tokensOfTurn(t);

export const NavPanel: React.FC<NavPanelProps> = ({
  turns,
  marks,
  windows,
  selectedKey,
  bulkKeys,
  hover,
  pressed,
  interactive = false,
  onlyInContext = false,
  time = 0,
  markAt,
  expanded = true,
  onSelect,
  onBulk,
  onToggleOnly,
}) => {
  // 选中时把「最后选中的那一轮」滚进视野 —— 轮次多，列表装不下，
  // 不然拖到后面几行时光标会跑出面板外。
  // 跟着选中的数量走：拖动过程中一行行加进来，列表就一行行让位。
  const picked = bulkKeys?.length ?? (selectedKey ? 1 : 0);
  const lastKey = bulkKeys?.[bulkKeys.length - 1] ?? selectedKey;
  const listRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = listRef.current;
    if (!el || !lastKey) return;
    const row = el.querySelector<HTMLElement>(`[data-click="nav-${lastKey}"]`);
    if (!row) return;
    const over = row.getBoundingClientRect().bottom - el.getBoundingClientRect().bottom;
    if (over > 0) el.scrollTop += over + 8;
  }, [lastKey, picked]);

  return (
    <div className={['nav-panel', expanded ? 'expanded' : ''].join(' ')} style={ctxVars}>
      <div className="nav-list" ref={listRef}>
        {turns.map((t, i) => {
          const key = t.id;
          const status = statusOf(turns, key, marks, windows);
          const selected = selectedKey === key || bulkKeys?.includes(key);
          const isHover = hover?.key === key;
          const isPress = pressed?.key === key;
          // 渲染视图下被排除的那一轮要从列表里消失 —— 按帧淡出并收起行高。
          // 起点是标记生效帧，所以是「点了排除，它慢慢退场」而不是瞬间不见
          const goneAt = markAt?.[t.userId];
          const gone =
            onlyInContext && status === 'exclude' && goneAt !== undefined
              ? Math.min(1, Math.max(0, (time - goneAt) / 14))
              : 0;
          return (
            <div
              key={key}
              data-click={`nav-${key}`}
              onClick={interactive && onSelect ? () => onSelect(key) : undefined}
              className={[
                'nav-item',
                selected ? 'selected' : '',
                isHover ? 'nav-item--hover' : '',
                isPress ? 'nav-item--pressed' : '',
                interactive ? 'nav-item--interactive' : '',
              ].join(' ')}
              style={
                gone >= 1
                  ? // 淡完直接摘掉，让下面几行补上来。不做高度收缩 ——
                    // 那会把这一行的字裁成一条，看着像被压扁
                    {display: 'none'}
                  : gone > 0
                    ? {opacity: 1 - gone, pointerEvents: 'none'}
                    : undefined
              }
            >
              <span className="nav-main">
                <span
                  className={[
                    'nav-index',
                    i + 1 <= windows.from ? 'idx-exclude' : '',
                    i + 1 > windows.from && i + 1 <= windows.summarize ? 'idx-summary' : '',
                  ].join(' ')}
                >
                  {i + 1}
                </span>
                <span className="nav-preview">{t.user}</span>
                <span className="nav-tokens">{tokensOf(t)}</span>
                {status ? (
                  <span className={`nav-status ${status}`}>{STATUS_LABEL[status]}</span>
                ) : null}
              </span>
              <span className={`nav-bar ${status || 'original'}`} />
            </div>
          );
        })}
      </div>

      {/* 批量标记条常驻：不浮动、也不随选中出现／消失。
          它一走一留就会把上面的列表压低又抬高，正在选的那几轮跟着跳；
          常驻之后列表高度恒定，选中只是高亮，位置不动 */}
      <div className="nav-bulk">
        <div className="bulk-head">
          <span className="bulk-count">
            已选 <b>{picked}</b> 轮
          </span>
          <span className="action-chip action-chip--idle">清除</span>
          <span className="action-chip action-chip--idle">取消选择</span>
        </div>
        <div className="bulk-btns">
          {BULK_OPTIONS.map((opt) => (
            <span
              key={opt.key}
              data-click={`bulk-${opt.key}`}
              onClick={interactive && onBulk ? () => onBulk(opt.key) : undefined}
              className={[
                'action-chip',
                `chip-${opt.key}`,
                picked === 0 ? 'action-chip--idle' : '',
                hover?.mark === opt.key && hover?.key === 'bulk'
                  ? 'action-chip--hover'
                  : '',
              ].join(' ')}
            >
              {opt.label}
            </span>
          ))}
        </div>
      </div>

      <div className="nav-controls">
        <span className="ctrl-total">
          <b>{windows.from}</b> 前排除 ／ 简写止 <b>{windows.summarize}</b> ／ 共{' '}
          <b>{turns.length}</b> 轮
        </span>
        {/* 渲染视图是个开关，不是按钮：开关管「看哪些」，右边两个管「窗口挪到哪」 */}
        <div className="ctrl-row">
          <span
            data-click="toggle-only"
            onClick={interactive && onToggleOnly ? onToggleOnly : undefined}
            className={['view-switch', onlyInContext ? 'on' : ''].join(' ')}
          >
            视图
            <span className="view-switch__track">
              <span className="view-switch__knob" />
            </span>
          </span>
          <div className="ctrl-pair">
            <span className="action-chip chip-exclude" data-click="win-from">
              排除至
            </span>
            <span className="action-chip chip-summarize" data-click="win-brief">
              简写至
            </span>
          </div>
        </div>
      </div>
    </div>
  );
};
