import React from 'react';
import {COLOR} from '../theme';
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
/** 流程正在跑（停在链路上的节点）时，输入框交给流程接管 */
const PLACEHOLDER_FLOW = '流程正在接管中…';

/** 待选卡片每张错开几帧（对应真实里的 animationDelay: i * 60ms） */
const CARD_STEP = 3;
/** 单张卡片淡入走几帧 */
const CARD_FADE = 8;

/** 链路上一个节点亮起来走几帧 */
const CHAIN_FADE = 8;
/**
 * 推进分两步：
 *   ① 新节点变亮 + 旧节点恢复常色并打 ✓，同时进行，走 CHAIN_FADE 帧
 *   ② 等 CHAIN_EXIT_DELAY 帧后，最左边那格连箭头一起退场（重新对齐）
 */
const CHAIN_PROMOTE_DELAY = 0;
const CHAIN_EXIT_DELAY = CHAIN_FADE;
/** 退场淡出走几帧 */
const CHAIN_EXIT_FADE = 10;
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
  /** 正在打的一条消息全文；undefined = 没在打 */
  typingText?: string;
  /** 开始打的那一帧；undefined = 没在打 */
  typingAt?: number;
  /** 当前模式。流程走到 switch_mode 节点自己切，人不点 */
  mode?: ModeId;
  /** 模式刚被切了多久（帧）。undefined = 没切过 / 不在 switch_mode 节点上 */
  modeAge?: number;
  /** 上一个模式：切换时它要往上飘走 */
  modePrev?: ModeId;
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
  typingText,
  typingAt,
  mode,
  modePrev,
  modeAge,
}) => {
  // 整条流太长：只露当前这一格前后几格，两头用省略号
  // 多留左边一格：推进后刚走完的那格还要淡出（见下面的三步动画）
  const from = Math.max(0, cur - 2);
  const shown = chain.slice(from, cur + CHAIN_WINDOW);
  // 整条链进场用分支头那一格的帧：后面几格还没走到，但要先淡淡地摆出来
  const born = Math.min(1, Math.max(0, (time - (chainAt[0] ?? 0)) / CHAIN_FADE));

  const editHover = hoverTarget === 'flow-edit';
  const editPress = pressedTarget === 'flow-edit';

  // ── 打字机：从 typingAt 开始逐字出现，每字 TYPE_CPF 帧。
  // 打完（send 清除 typing）后 textarea 回到 placeholder。
  const TYPE_CPF = 2;
  const typedChars =
    typingText !== undefined && typingAt !== undefined
      ? Math.min(typingText.length, Math.floor((time - typingAt) / TYPE_CPF))
      : 0;
  const typingActive =
    typingText !== undefined && typingAt !== undefined && typedChars < typingText.length;
  const typingValue = typingText !== undefined ? typingText.slice(0, typedChars) : '';
  // 光标 15 帧闪一下，只打在「还在打」的时候
  const caret = typingActive && Math.floor(time / 15) % 2 === 0 ? '|' : '';
  const inputValue = typingText !== undefined ? `${typingValue}${caret}` : '';

  // 模式 = 工具集。当前那个的名字就显示在工具栏上（没走到 switch_mode 节点时是空的）
  // modeAge < 0 = 刚走到 switch_mode 节点、翻牌还没开始 —— 这时仍显示旧名字
  const pending = modeAge !== undefined && modeAge < 0;
  const modeName =
    MODES.find((m) => m.id === (pending ? modePrev : mode))?.name ?? '—';

  // 切模式：记分牌翻牌。
  // 旧名字从中间往上弹一步，停在顶部 20 帧，再淡出消失；
  // 新名字从下面往上落到卡片位置。两个名字各挪一步，方向相反。
  const RISE_FRAMES = 18;   // 两个名字各挪一步（旧：中→上，新：下→中）
  const HOLD_FRAMES = 20;   // 旧名字在顶部停住
  const FADE_FRAMES = 18;    // 旧名字淡出
  const POP_FRAMES = RISE_FRAMES + HOLD_FRAMES + FADE_FRAMES;
  const POP_DY = 60;        // 一步的高度（px）
  const modePopped = modeAge !== undefined && modeAge >= 0 && modeAge < POP_FRAMES;
  // 上升进度：EASE.out，起步快、收尾慢
  const riseRaw = modePopped ? Math.min(1, modeAge / RISE_FRAMES) : 0;
  const riseE = 1 - (1 - riseRaw) * (1 - riseRaw);
  // 旧名字停住之后才开始淡出
  const fadeP = modePopped
    ? Math.max(0, Math.min(1, (modeAge - RISE_FRAMES - HOLD_FRAMES) / FADE_FRAMES))
    : 0;
  // 框震一下：前 10 帧抖，振幅按帧衰减
  const shake = modePopped && modeAge < 10 ? Math.sin(modeAge * 2.6) * (1 - modeAge / 10) * 4 : 0;
  const modePrevName = modePrev ? (MODES.find((m) => m.id === modePrev)?.name ?? '—') : undefined;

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
              // 推进三步：新节点先亮 → 旧节点恢复常色 → 最左那格才退场
              const nextAt = idx < cur ? (chainAt[idx + 1] ?? at ?? 0) : (at ?? 0);
              const sinceNext = time - nextAt;
              // ① 变亮：走到这一格的时刻起 CHAIN_FADE 帧
              const lit =
                at === undefined ? 0 : Math.min(1, Math.max(0, (time - at) / CHAIN_FADE));
              // ② 刚离开的那一格：新节点亮完之后才开始「恢复常色」+ 打勾
              const back = Math.min(1, Math.max(0, (sinceNext - CHAIN_PROMOTE_DELAY) / CHAIN_FADE));
              // ③ 再等一拍，最左边那一格连同它右边那个箭头一起退场
              const leaving = idx < cur && idx === from;
              const exit = leaving
                ? Math.min(1, Math.max(0, (sinceNext - CHAIN_EXIT_DELAY) / CHAIN_EXIT_FADE))
                : 0;

              const st = idx < cur ? (back >= 1 ? 'done' : 'now') : idx === cur ? 'now' : 'todo';
              const op = idx <= cur ? lit : 0.45 * born;
              // 退场两步：先淡出一半，等彻底走完（exit>=1）就直接从布局里摘掉，
              // 让后面的节点和箭头自然顶上来 —— 不用 max-width 收缩，那会留空洞。
              const gone = exit >= 1;
              if (gone) {
                // 箭头渲染在节点左边，节点没了箭头也不能留；
                // 直接 return null，前后节点自然靠拢。
                return null;
              }
              const dim = 1 - exit;

              return (
                <React.Fragment key={n.id}>
                  {idx > from ? (
                    <span className="ctx-arrow" style={{opacity: dim}}>
                      →
                    </span>
                  ) : null}
                  <span
                    className={`ctx-chainnode ctx-chainnode--${st}`}
                    style={{opacity: op * dim}}
                  >
                    {idx < cur && back >= 1 ? '✓ ' : ''}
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
        <textarea
          readOnly
          rows={1}
          value={inputValue}
          placeholder={chain.length ? PLACEHOLDER_FLOW : PLACEHOLDER}
        />
      </div>

      {/* 输入框下面那行工具栏：只画四样 —— 思考 / 模式 / 模型 / 项目路径。
          默认不出现，只有讲模式那段（ModeFlowDemo）才开 */}
      {toolbar ? (
        <div
          className="ctx-tools"
          style={shake ? {transform: `translateY(${shake.toFixed(2)}px)`} : undefined}
        >
          <span className="ctx-tool ctx-tool--think">
            <span className="ctx-tool__label">思考</span>
            <span className="ctx-switch">
              <span className="ctx-switch__knob" />
            </span>
          </span>

          {/* 模式：只是显示，点不动 —— 它是流程走到 switch_mode 节点自己切的。
              切的那一下：旧名字往上蹦、变淡消失，新名字从下面顶上来 */}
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
            <span className="ctx-tool__value" style={{position: 'relative', display: 'inline-block'}}>
              {modePopped && modePrevName ? (
                // 旧名字：从中间往上弹一步，停在顶部，再淡出
                <span
                  style={{
                    position: 'absolute',
                    left: 0,
                    top: 0,
                    whiteSpace: 'nowrap',
                    display: 'inline-block',
                    opacity: 1 - fadeP,
                    transform: `translateY(${-Math.round(riseE * POP_DY)}px)`,
                  }}
                >
                  {modePrevName}
                </span>
              ) : null}
              {/* 新名字：从下面往上落到卡片位置 */}
              <span
                style={{
                  whiteSpace: 'nowrap',
                  display: 'inline-block',
                  transform: modePopped
                    ? `translateY(${Math.round((1 - riseE) * POP_DY)}px)`
                    : undefined,
                  opacity: modePopped ? Math.min(1, riseRaw * 1.5) : 1,
                }}
              >
                {modeName}
              </span>
            </span>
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
