// TravelDemo 的数据：五个区各一条动作流。
//
// 所有 at 都是全局帧，按节拍排好（一拍 96 帧，见 TravelDemo 的 SEGMENTS）：
// 镜头落到哪一块，那一块正好在变；没被看见的时候它也没停。
//
// 六拍：msg → policy → msg → ctx → msg → flow → msg（共 576 帧）

import type {TimedAction, Action, ContextState} from '../components/contextActions';
import {EMPTY_STATE, reduce as reduceContext} from '../components/contextActions';
import type {TimedFlowAction, FlowAction} from '../components/flowActions';
import {reduce as reduceFlow} from '../components/flowActions';
import type {FlowState} from '../components/FlowView';
import type {TimedModeAction, ModeAction} from '../components/modeActions';
import {EMPTY_MODES, reduce as reduceMode} from '../components/modeActions';
import type {ModeState} from '../components/ModeBar';
import type {TimedStackAction, StackAction} from '../components/contextStackActions';
import {reduce as reduceStack} from '../components/contextStackActions';
import type {StackState} from '../components/ContextStack';
import type {TimedPolicyAction, PolicyAction, PolicyState} from '../components/policyState';
import {EMPTY_POLICY, reduce as reducePolicy} from '../components/policyState';
import {makeStory, type Step} from '../story';

/** 镜头全长：6 拍 × 96 帧 */
export const TRAVEL_END = 576;

/** 每拍落在哪一帧（拍 n 的起点） */
const BEAT = 96;

// ---------------------------------------------------------------- 消息

export const MSG_FLOW: TimedAction[] = [
  // 第 1 拍：镜头在消息上，一轮对话长出来
  {at: 0, action: {type: 'send', id: 't1', no: 1, userId: 'u1', user: '把这个模块的登录态接一下'}},
  {
    at: 10,
    action: {
      type: 'reply',
      turnId: 't1',
      id: 'a1-0',
      block: {kind: 'tool', lines: ['read_file  src/router.ts']},
    },
  },
  {
    at: 22,
    action: {
      type: 'reply',
      turnId: 't1',
      id: 'r1-1',
      block: {kind: 'tool_result', lines: ['读取成功，42 行']},
    },
  },
  {
    at: 34,
    action: {
      type: 'reply',
      turnId: 't1',
      id: 'a1-2',
      block: {kind: 'text', lines: ['改完了，三处调用都换掉了。']},
    },
  },

  // 镜头飞向策略之前，把要过策略的那条调用先摆好
  {at: 46, action: {type: 'send', id: 't2', no: 2, userId: 'u2', user: '再看看鉴权中间件'}},
  {
    at: 56,
    action: {
      type: 'reply',
      turnId: 't2',
      id: 'a2-0',
      block: {kind: 'tool', lines: ['read_file  src/auth.ts']},
    },
  },
  {
    at: 66,
    action: {
      type: 'reply',
      turnId: 't2',
      id: 'r2-1',
      block: {kind: 'tool_result', lines: ['38 行，两个中间件']},
    },
  },
  {at: 78, action: {type: 'send', id: 't3', no: 3, userId: 'u3', user: '清掉旧的 dist'}},
  {
    at: 86,
    action: {
      type: 'reply',
      turnId: 't3',
      id: 'a3-0',
      block: {
        kind: 'tool',
        lines: ['run_command  rm -rf dist'],
        danger: true,
        approval: 'pending',
      },
    },
  },

  // 第 2 拍：裁决回来，落在消息下面
  {at: BEAT * 2, action: {type: 'review', id: 'a3-0', verdict: 'reject'}},
  {
    at: BEAT * 2 + 8,
    action: {
      type: 'reply',
      turnId: 't3',
      id: 'r3-1',
      block: {kind: 'tool_result', lines: ['已拒绝，没有执行']},
    },
  },
  {
    at: BEAT * 2 + 18,
    action: {
      type: 'reply',
      turnId: 't3',
      id: 'a3-2',
      block: {kind: 'text', lines: ['递归删除要你自己点一下。']},
    },
  },

  // 第 4 拍：压过头，整轮只剩一句
  {at: BEAT * 3 + 12, action: {type: 'markTurn', turnId: 't2', mark: 'summarize'}},
  {at: BEAT * 3 + 42, action: {type: 'render', on: true}},

  // 第 6 拍：流推进一格，又来一条
  {at: BEAT * 5 + 10, action: {type: 'send', id: 't4', no: 4, userId: 'u4', user: '继续，构建配置也看一下'}},
  {
    at: BEAT * 5 + 20,
    action: {
      type: 'reply',
      turnId: 't4',
      id: 'a4-0',
      block: {kind: 'text', lines: ['先看 vite.config.ts。']},
    },
  },
];

// ---------------------------------------------------------------- 流

const MA = 80;
const BR = 780;

export const FLOW_FLOW: TimedFlowAction[] = [
  // 图先摆在那儿 —— 流一直在，只是镜头没来
  {at: 0, action: {type: 'add', node: {id: 'm1', kind: 'mode', label: '进入只读模式', x: MA, y: 0}}},
  {
    at: 0,
    action: {
      type: 'add',
      node: {id: 't1', kind: 'tool', label: '读 README.md / AGENT.md', x: MA, y: 116},
    },
  },
  {
    at: 0,
    action: {
      type: 'add',
      node: {id: 'u1', kind: 'user', label: '对话', sub: '默认停在这里，可无限轮', x: MA, y: 232},
    },
  },
  {
    at: 0,
    action: {type: 'add', node: {id: 'i1', kind: 'instruction', label: '总结用户需求', x: MA, y: 348}},
  },
  {
    at: 0,
    action: {type: 'add', node: {id: 'i2', kind: 'instruction', label: '最终方案', x: MA, y: 464}},
  },
  {
    at: 0,
    action: {
      type: 'add',
      node: {
        id: 'i3',
        kind: 'instruction',
        label: '列调查清单',
        sub: '另一条路，这次不走',
        x: BR,
        y: 348,
      },
    },
  },
  {
    at: 0,
    action: {
      type: 'add',
      node: {
        id: 'c1',
        kind: 'cleanup',
        label: '收紧删除窗口',
        sub: '窗口拉到本轮之前',
        x: MA,
        y: 580,
      },
    },
  },

  {at: 0, action: {type: 'edge', id: 'e1', from: 'm1', to: 't1'}},
  {at: 0, action: {type: 'edge', id: 'e2', from: 't1', to: 'u1'}},
  {at: 0, action: {type: 'edge', id: 'e3', from: 'u1', to: 'i1'}},
  {at: 0, action: {type: 'edge', id: 'e4', from: 'u1', to: 'i3'}},
  {at: 0, action: {type: 'edge', id: 'e5', from: 'i1', to: 'i2'}},
  {at: 0, action: {type: 'edge', id: 'e6', from: 'i2', to: 'c1'}},

  // 镜头追上来的这一拍，才沿边走
  {at: BEAT * 5 + 10, action: {type: 'walk', to: 'u1'}},
  {at: BEAT * 5 + 50, action: {type: 'walk', to: 'i1'}},
];

// ---------------------------------------------------------------- 模式

const MODES = [
  {
    id: 'ro',
    name: '只读调查',
    note: '只看不改，问什么查什么',
    tools: ['read_file', 'grep', 'glob', 'git_log'],
  },
  {
    id: 'edit',
    name: '审核编辑',
    note: '每次改动都等你点一下',
    tools: ['edit_file', 'apply_patch', 'run_command'],
  },
  {
    id: 'auto',
    name: '自动开发',
    note: '放行构建与测试，危险操作仍然拦',
    tools: ['edit_file', 'run_command', 'run_test', 'fetch'],
  },
  {
    id: 'sink',
    name: '沉淀流程',
    note: '把爱用的命令包装成 lua',
    tools: ['lua_add', 'lua_edit', 'lua_list'],
  },
];

export const MODE_FLOW: TimedModeAction[] = [
  ...MODES.map((m) => ({at: 0, action: {type: 'add' as const, mode: m}})),
  {at: 60, action: {type: 'activate', id: 'edit'}},
  {at: BEAT * 2, action: {type: 'activate', id: 'auto'}},
  {at: BEAT * 4, action: {type: 'activate', id: 'ro'}},
];

// ---------------------------------------------------------------- 上下文栈

export const CTX_FLOW: TimedStackAction[] = [
  {at: 0, action: {type: 'add', block: {id: 'need', label: '说需求', meta: '1 轮', value: '目标与边界'}}},
  {
    at: 0,
    action: {
      type: 'add',
      block: {id: 'probe', label: '调查项目', meta: '9 轮 · 12 次工具', value: '事实依据'},
    },
  },
  {at: 0, action: {type: 'add', block: {id: 'talk', label: '来回沟通', meta: '6 轮', value: '细节澄清'}}},
  {
    at: 0,
    action: {type: 'add', block: {id: 'misc', label: '试错与推翻', meta: '4 轮', value: '曾经的方向'}},
  },
  {at: 0, action: {type: 'add', block: {id: 'plan', label: '确认方案', meta: '2 轮', value: '最终结论'}}},
  {
    at: 0,
    action: {type: 'add', block: {id: 'build', label: '开始开发', meta: '进行中', value: '当前任务'}},
  },

  // 镜头落上来的这一拍：往后开发了，前面几块用不到
  {
    at: BEAT * 3 + 12,
    action: {
      type: 'compress',
      ids: ['probe', 'talk'],
      doc: {id: 'doc1', label: '压缩文档', meta: '2 块 → 1 段概要点', value: '只剩概要点'},
    },
  },
  {at: BEAT * 3 + 52, action: {type: 'flag', id: 'doc1', note: '约束、例外、否决理由会丢'}},
];

// ---------------------------------------------------------------- 策略

const CALL = {tool: 'fs.run_command', args: '$ rm -rf dist', autoRun: false};

const DANGER = [
  {policy: 'rm-rf', snippet: 'if cmd:match("rm%s+%-rf") then return "risky: 递归删除" end'},
];

const WHITELIST = [
  {policy: 'build-test', snippet: 'if cmd:match("^cargo ") then return "pass" end'},
  {policy: 'src-guard', snippet: 'if cmd:match("^git ") then return "pass" end'},
];

export const POLICY_FLOW: TimedPolicyAction[] = [
  {
    // 落地前就开始跑，镜头到的时候已经在链上了
    at: 30,
    action: {
      type: 'run',
      run: {
        call: CALL,
        danger: DANGER,
        chain: WHITELIST,
        side: 'whitelist',
        steps: [
          {kind: 'enter', at: 0},
          {kind: 'fork', at: 20, autoRun: false},
          {
            kind: 'danger',
            at: 46,
            policy: 'rm-rf',
            verdict: 'risky',
            reason: '递归删除',
            stop: true,
          },
          {
            kind: 'chain',
            at: 90,
            side: 'whitelist',
            policy: 'build-test',
            verdict: 'pass',
            stops: true,
          },
          {
            kind: 'merge',
            at: 130,
            decision: 'ask',
            danger: true,
            reason: '白名单 pass 本可执行，但 danger 命中 —— 升级为危险询问',
          },
        ],
      },
    },
  },
];

// ---------------------------------------------------------------- 时间轴

/**
 * 上面这些流是按「全局帧」手写的（镜头走到第几拍就换哪儿）。
 * 这里只做一件事：把绝对帧翻成 Story —— 全片只有这一种时间轴。
 * hold: 0，因为帧位置已经和镜头节拍对齐，不能再插停顿。
 */
const stepsOf = <A,>(
  flow: {at: number; action: A; target?: string; dragTo?: string}[],
  end: number,
): Step<A>[] =>
  flow.map((e, i) => ({
    dur: (flow[i + 1]?.at ?? end) - e.at,
    action: e.action,
    target: e.target,
    dragTo: e.dragTo,
    hold: 0,
  }));

export const MSG_STORY = makeStory<ContextState, Action>(
  EMPTY_STATE,
  reduceContext,
  stepsOf(MSG_FLOW, TRAVEL_END),
);

export const FLOW_STORY = makeStory<FlowState, FlowAction>(
  {nodes: [], edges: []},
  reduceFlow,
  stepsOf(FLOW_FLOW, TRAVEL_END),
);

export const MODE_STORY = makeStory<ModeState, ModeAction>(
  EMPTY_MODES,
  reduceMode,
  stepsOf(MODE_FLOW, TRAVEL_END),
);

export const CTX_STORY = makeStory<StackState, StackAction>(
  {blocks: []},
  reduceStack,
  stepsOf(CTX_FLOW, TRAVEL_END),
);

export const POLICY_STORY = makeStory<PolicyState, PolicyAction>(
  EMPTY_POLICY,
  reducePolicy,
  stepsOf(POLICY_FLOW, TRAVEL_END),
);
