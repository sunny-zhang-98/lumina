import React from 'react';
import {ctxVars} from './contextVars';
import './NavPanel.css';
import {
  type ContextMark,
  type ContextTurn,
  type TurnId,
  type MsgMarks,
  type Windows,
  turnDisposition,
} from './ContextCompare';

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

/** 每轮自身的 token 估算（视频用固定口径，不追求精确） */
const tokensOf = (t: ContextTurn): number => t.user.length * 3 + t.replies.length * 240 + 60;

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
  expanded = true,
  onSelect,
  onBulk,
  onToggleOnly,
}) => {
  return (
    <div className={['nav-panel', expanded ? 'expanded' : ''].join(' ')} style={ctxVars}>
      <div className="nav-list">
        {turns.map((t, i) => {
          const key = t.id;
          const status = statusOf(turns, key, marks, windows);
          const selected = selectedKey === key || bulkKeys?.includes(key);
          const isHover = hover?.key === key;
          const isPress = pressed?.key === key;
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

      {selectedKey ? (
        <div className="nav-bulk">
          <span className="bulk-count">已选 1 轮</span>
          <div className="bulk-btns">
            {BULK_OPTIONS.map((opt) => (
              <span
                key={opt.key}
                data-click={`bulk-${opt.key}`}
                onClick={interactive && onBulk ? () => onBulk(opt.key) : undefined}
                className={[
                  'action-chip',
                  `chip-${opt.key}`,
                  hover?.mark === opt.key && hover?.key === selectedKey
                    ? 'action-chip--hover'
                    : '',
                ].join(' ')}
              >
                {opt.label}
              </span>
            ))}
            <span className="action-chip">清除</span>
            <span className="action-chip">取消选择</span>
          </div>
        </div>
      ) : null}

      <div className="nav-controls">
        <span className="ctrl-total">
          <b>{windows.from}</b> 前排除 ／ 简写止 <b>{windows.summarize}</b> ／ 共{' '}
          <b>{turns.length}</b> 轮
        </span>
        <div className="bulk-btns">
          <span className="action-chip chip-exclude" data-click="win-from">
            排除至此
          </span>
          <span className="action-chip chip-summarize" data-click="win-brief">
            简写至此
          </span>
        </div>
        <span
          data-click="toggle-only"
          onClick={interactive && onToggleOnly ? onToggleOnly : undefined}
          className={['only-toggle', onlyInContext ? 'active' : ''].join(' ')}
        >
          {onlyInContext ? '全部' : '渲染视图'}
        </span>
      </div>
    </div>
  );
};
