import React from 'react';
import {MODES} from './contextActions';
import type {FlowChoice, FlowNode, ModeId} from './contextActions';
import './ChatInput.css';

// 输入区 —— 照抄 frontend/src/views/ChatView.vue 的 .flow-bar + .input-box，
// 只取视频要的两层：
//   上：流程这一行。行首是编辑按钮（.flow-edit，点开 SOP 流程弹窗），后面两种形态二选一：
//       · 停在 user_talk 节点 → 「流程待选：」+ 一排卡片（左边框按节点类型分色）
//       · 停在其它节点 → 后续链路 a → b → c，走一格亮一格，直到撞上下一个 user_talk
//   下：输入框（只有 textarea 和 placeholder，不做图片 / 语音 / 发送 / 控件栏）
//
// 默认不出现：状态里的 inputBar 关着就整个不渲染；展开由场景按帧喂 open，
// 高度由外层裁，这里只负责内部这几块的形状。

/** 输入框没内容时的提示，同 ChatView 的 inputPlaceholder 默认值 */
const PLACEHOLDER = '输入消息，Enter 发送（# 调指令）...';

/** 待选卡片每张错开几帧（对应真实里的 animationDelay: i * 60ms） */
const CARD_STEP = 3;
/** 单张卡片淡入走几帧 */
const CARD_FADE = 8;

/** 链路上一个节点亮起来走几帧 */
const CHAIN_FADE = 8;
/** 链路只露当前前后这么几格：整条流太长，一屏摆不下 */
const CHAIN_WINDOW = 3;

export type ChatInputProps = {
  /** 流程待选卡片。停 user_talk 节点时给，空数组 = 不画 */
  choices: FlowChoice[];
  /** 待选给出的帧：卡片按它依次进场 */
  choicesAt?: number;
  /** 后续链路。停非 user_talk 节点时给，空数组 = 不画 */
  chain: FlowNode[];
  /** 每一格走到的那一帧；没走到的没有（undefined） */
  chainAt: (number | undefined)[];
  /** 当前节点在 chain 里的位置 */
  cur: number;
  /** 当前帧 */
  time: number;
  /** 光标悬停 / 按下的 data-click 值（原始字符串，卡片自己比） */
  hoverTarget?: string;
  pressedTarget?: string;
  /** 输入框下面那行工具栏。默认不出现，只有讲模式那段才开 */
  toolbar?: boolean;
  /** 当前模式。流程走到 switch_mode 节点自己切，人不点 */
  mode?: ModeId;
};

export const ChatInput: React.FC<ChatInputProps> = ({
  choices,
  choicesAt,
  chain,
  chainAt,
  cur,
  time,
  hoverTarget,
  pressedTarget,
  toolbar = false,
  mode,
}) => {
  // 整条流太长：只露当前这一格前后几格，两头用省略号
  const from = Math.max(0, cur - 1);
  const shown = chain.slice(from, cur + CHAIN_WINDOW);
  // 整条链进场用分支头那一格的帧：后面几格还没走到，但要先淡淡地摆出来
  const born = Math.min(1, Math.max(0, (time - (chainAt[0] ?? 0)) / CHAIN_FADE));

  const editHover = hoverTarget === 'flow-edit';
  const editPress = pressedTarget === 'flow-edit';

  // 模式 = 工具集。当前那个的名字就显示在工具栏上（没走到 switch_mode 节点时是空的）
  const modeName = MODES.find((m) => m.id === mode)?.name ?? '—';

  return (
    <div className="ctx-input">
      {/* 流程这一行常驻：编辑按钮在行首，后面才是待选 / 链路 */}
      <div className="ctx-flowbar">
        <span
          data-click="flow-edit"
          title="编辑当前 SOP 的流程（f）"
          className={[
            'ctx-flowedit',
            editHover ? 'ctx-flowedit--hover' : '',
            editPress ? 'ctx-flowedit--pressed' : '',
          ].join(' ')}
        >
          <svg
            width={34}
            height={34}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={2}
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <path d="M12 20h9" />
            <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" />
          </svg>
        </span>

        {chain.length ? (
          <>
            <span className="ctx-flowhint">流程：</span>
            {from > 0 ? <span className="ctx-arrow">…</span> : null}
            {shown.map((n, i) => {
              const idx = from + i;
              const at = chainAt[idx];
              const p = at === undefined ? 0 : Math.min(1, Math.max(0, (time - at) / CHAIN_FADE));
              const st = idx < cur ? 'done' : idx === cur ? 'now' : 'todo';
              return (
                <React.Fragment key={n.id}>
                  {idx > from ? <span className="ctx-arrow">→</span> : null}
                  <span
                    className={`ctx-chainnode ctx-chainnode--${st}`}
                    style={{opacity: idx <= cur ? p : 0.45 * born}}
                  >
                    {idx < cur ? '✓ ' : ''}
                    {n.label}
                  </span>
                </React.Fragment>
              );
            })}
            {cur + CHAIN_WINDOW < chain.length ? <span className="ctx-arrow">…</span> : null}
          </>
        ) : choices.length ? (
          <>
            <span className="ctx-flowhint">流程待选：</span>
            {choices.map((c, i) => {
              // 错开进场：真实靠 CSS animation + delay 重播，这里按帧算才确定
              const at = (choicesAt ?? 0) + i * CARD_STEP;
              const p = Math.min(1, Math.max(0, (time - at) / CARD_FADE));
              const click = `choice-${c.id}`;
              const isHover = hoverTarget === click;
              const isPress = pressedTarget === click;
              return (
                <span
                  key={c.id}
                  data-click={click}
                  className={[
                    'ctx-flowchoice',
                    `ctx-flowchoice--${c.type}`,
                    isHover ? 'ctx-flowchoice--hover' : '',
                    isPress ? 'ctx-flowchoice--pressed' : '',
                  ].join(' ')}
                  style={{
                    opacity: p,
                    // 只做整像素位移，不做 scale / blur
                    transform: `translateY(${Math.round((1 - p) * 8)}px)`,
                  }}
                >
                  {c.label}
                </span>
              );
            })}
          </>
        ) : null}
      </div>

      <div className="ctx-inputbox">
        <textarea readOnly rows={1} placeholder={PLACEHOLDER} />
      </div>

      {/* 输入框下面那行工具栏：只画四样 —— 思考 / 模式 / 模型 / 项目路径。
          默认不出现，只有讲模式那段（ModeFlowDemo）才开 */}
      {toolbar ? (
        <div className="ctx-tools">
          <span className="ctx-tool ctx-tool--think">
            <span className="ctx-tool__label">思考</span>
            <span className="ctx-switch">
              <span className="ctx-switch__knob" />
            </span>
          </span>

          {/* 模式：只是显示，点不动 —— 它是流程走到 switch_mode 节点自己切的 */}
          <span className="ctx-tool ctx-tool--mode">
            <svg
              width={30}
              height={30}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M12 20h9" />
              <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" />
            </svg>
            <span className="ctx-tool__label">模式</span>
            <span className="ctx-tool__value">{modeName}</span>
          </span>

          <span className="ctx-tool ctx-tool--model">
            <span className="ctx-tool__value">DeepSeek Flash</span>
            <svg
              width={24}
              height={24}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M6 9l6 6 6-6" />
            </svg>
          </span>

          <span className="ctx-tool ctx-tool--path">
            <svg
              width={28}
              height={28}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
            </svg>
            <span className="ctx-tool__value">/home/sunny/project/agent</span>
            <span className="ctx-tool__x">×</span>
          </span>
        </div>
      ) : null}
    </div>
  );
};
