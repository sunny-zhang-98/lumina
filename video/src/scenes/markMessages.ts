// 第 3 镜的数据：进入「渲染视图」后，一段攒了很多过程消息的对话。
//
// 消息本身照抄真实形状：用户一句话 / 助手一段回复 / 助手连跑几次工具。
// 关键不在文案，在于「过程消息很多」——这样才撑得起「视角拉远」那一段，
// 让人看到：真正进上下文的没几条，剩下全是过程。
//
// 铺完之后再停 SETTLE 帧才允许点击：点击目标必须先存在于 DOM 里，
// 否则 ClickCursor 取不到坐标，光标会直接僵在画面外（这个坑踩过）。

import {EMPTY_STATE, reduce, type Action} from '../components/contextActions';
import type {ContextState} from '../components/contextActions';

type Seed = {
  user: string;
  replies: (
    | {kind: 'text'; lines: string[]}
    | {kind: 'tool'; name: string; args: string; results?: string[]}
  )[];
};

const SEEDS: Seed[] = [
  // 1 需求
  {
    user: '设置页加个深色模式开关',
    replies: [
      {kind: 'text', lines: ['好，先看下现有的主题配置和设置页结构。']},
      {kind: 'tool', name: 'read', args: 'src/theme.css', results: ['248 行']},
      {kind: 'tool', name: 'read', args: 'src/views/Settings.vue', results: ['312 行']},
    ],
  },
  // 2 调查（纯过程）
  {
    user: '嗯',
    replies: [
      {kind: 'text', lines: ['主题是通过 CSS 变量注入的，先确认读写路径。']},
      {kind: 'tool', name: 'read', args: 'src/stores/config.ts', results: ['96 行']},
      {kind: 'tool', name: 'grep', args: '"--color-" src/', results: ['17 处']},
      {kind: 'tool', name: 'read', args: 'index.html', results: ['24 行']},
    ],
  },
  // 3 方案
  {
    user: '存 localStorage，另外要同步到后端',
    replies: [
      {
        kind: 'text',
        lines: ['两边都要动。方案：CSS 变量加 data-theme、config store 加字段、后端加 preferences 字段。'],
      },
    ],
  },
  // 4 边界问答（纯过程）
  {
    user: '后端这次先不动',
    replies: [
      {kind: 'text', lines: ['明白，这轮只做前端，后端字段先留着不读写。']},
      {kind: 'tool', name: 'edit', args: 'src/theme.css', results: ['+42 −0']},
      {kind: 'tool', name: 'edit', args: 'src/stores/config.ts', results: ['+18 −2']},
      {kind: 'tool', name: 'bash', args: 'npm run typecheck', results: ['通过']},
    ],
  },
  // 5 试错（纯过程）
  {
    user: '开关放哪了，我没找到',
    replies: [
      {kind: 'text', lines: ['放到了「外观」分组最上面。先看下分组是不是没渲染。']},
      {kind: 'tool', name: 'read', args: 'src/views/Settings.vue', results: ['312 行']},
      {kind: 'tool', name: 'edit', args: 'src/views/Settings.vue', results: ['+9 −1']},
    ],
  },
  // 6 排错
  {
    user: '还是没有',
    replies: [
      {kind: 'text', lines: ['分组条件写错了，user 为 null 时整块被跳过。修掉。']},
      {kind: 'tool', name: 'edit', args: 'src/views/Settings.vue', results: ['+2 −2']},
      {kind: 'tool', name: 'bash', args: 'npm run build', results: ['成功']},
    ],
  },
  // 7 试错（纯过程）
  {
    user: '有闪白',
    replies: [
      {kind: 'text', lines: ['首屏渲染前没读到 localStorage。改成在入口同步写一次。']},
      {kind: 'tool', name: 'edit', args: 'src/main.ts', results: ['+11 −0']},
      {kind: 'tool', name: 'bash', args: 'npm run dev', results: ['已启动']},
    ],
  },
  // 8 定稿
  {
    user: '好了，别的地方也别落下',
    replies: [
      {kind: 'text', lines: ['把三处硬编码的底色换成了变量，顺带清掉两个没用到的颜色。']},
      {kind: 'tool', name: 'grep', args: '"#fff" src/', results: ['5 处']},
      {kind: 'tool', name: 'edit', args: 'src/styles/base.css', results: ['+7 −7']},
    ],
  },
  // 9 收尾（纯过程）
  {
    user: '提交了吧',
    replies: [
      {kind: 'tool', name: 'bash', args: 'git diff --stat', results: ['6 files']},
      {kind: 'text', lines: ['6 个文件，改了主题变量、设置页、入口。提交了。']},
    ],
  },
  // 10 后续
  {
    user: '再加个跟随系统',
    replies: [
      {kind: 'text', lines: ['三态：浅色 / 深色 / 跟随系统。跟随系统走 prefers-color-scheme。']},
      {kind: 'tool', name: 'edit', args: 'src/stores/config.ts', results: ['+24 −4']},
    ],
  },
  // 11 试错（纯过程）
  {
    user: '系统切了它不跟着变',
    replies: [
      {kind: 'text', lines: ['监听器绑在了 computed 里，没有解绑也没有重新绑。']},
      {kind: 'tool', name: 'edit', args: 'src/stores/config.ts', results: ['+9 −3']},
      {kind: 'tool', name: 'bash', args: 'npm run typecheck', results: ['通过']},
    ],
  },
  // 12 完成
  {
    user: '可以，就这样',
    replies: [{kind: 'text', lines: ['三态开关完成。前端这轮结束，后端字段等下次。']}],
  },
];

// ---------------------------------------------------------------- 生成时间轴

/** 一轮和下一轮之间 */
const TURN_GAP = 16;
/** 用户消息之后、第一条回复之前 */
const REPLY_GAP = 12;
/** 回复与回复之间 */
const REPLY_STEP = 12;

const build = () => {
  const flow: {at: number; action: Action}[] = [];
  let at = 0;

  // 本镜全程在渲染视图下操作（DESIGN 第 12 行）
  flow.push({at, action: {type: 'render', on: true}});
  at += 8;

  SEEDS.forEach((seed, i) => {
    const no = i + 1;
    const turnId = `t${no}`;
    const userId = `u${no}`;

    flow.push({at, action: {type: 'send', id: turnId, no, userId, user: seed.user}});
    at += REPLY_GAP;

    seed.replies.forEach((r, j) => {
      const id = `a${no}-${j}`;
      if (r.kind === 'text') {
        flow.push({
          at,
          action: {type: 'reply', turnId, id, block: {kind: 'text', lines: r.lines}},
        });
      } else {
        const line = `${r.name}  ${r.args}`;
        const lines = r.results?.length
          ? [line, ...r.results.map((x) => `↩ ${x}`)]
          : [line];
        flow.push({
          at,
          action: {type: 'reply', turnId, id, block: {kind: 'tool', lines}},
        });
      }
      at += REPLY_STEP;
    });

    at += TURN_GAP;
  });

  return {flow, end: at};
};

export const MARK_STORY = (() => {
  const {flow, end} = build();
  const state = (time: number): ContextState =>
    flow.reduce<ContextState>(
      (s, e) => (e.at <= time ? reduce(s, e.action, e.at) : s),
      EMPTY_STATE,
    );
  return {flow, frames: end, state};
})();

/** 12 轮里哪几轮是纯过程——拉远那一段要数的就是它们 */
export const PROC_TURNS = ['t2', 't4', 't5', 't6', 't7', 't9', 't11'];

/** 本镜要点的地方：都必须先于点击存在（第 12 轮铺完后才开始操作） */
export const MARK_TARGETS = {
  /** 助手回复：单条简写 */
  oneSummarize: 'a2-0-summarize',
  /** 助手消息：删除 */
  oneExclude: 'a5-0-exclude',
  /** 用户消息：整轮简写 */
  turnSummarize: 'u6-summarize',
  /** 用户消息：整轮删除 */
  turnExclude: 'u9-exclude',
};
