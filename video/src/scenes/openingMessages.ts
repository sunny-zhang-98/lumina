// 第 1 镜：从提需求到定方案。
//
// 这一段是「完整流程演示」的开头，要把 DESIGN 里的四行塞进 20 秒：
//   讲需求 → 调查 → N 轮沟通 → 确认方案
//
// 刻意不点任何按钮、不开导航：观众只需要看懂「对话在往前走，方案定了」。
// 节奏前快后慢，最后一步给满停顿，因为下一镜要接的就是这个「方案确认」。

import {EMPTY_STATE, reduce} from '../components/contextActions';
import type {Action, ContextState} from '../components/contextActions';
import {makeStory} from '../story';

export const OPENING_STORY = makeStory<ContextState, Action>(EMPTY_STATE, reduce, [
  // ① 用户提需求
  {
    dur: 40,
    action: {
      type: 'send',
      id: 't1',
      no: 1,
      userId: 'u1',
      user: '设置页想加一个深色模式开关，现在只能跟着系统走。',
    },
  },
  // ② 助手自己动手：读说明 → 查硬编码 → 改 → 跑测试。
  //    真实场景几百次调用，这里只演「它在自己干活」，不逐条画
  {
    dur: 120,
    action: {type: 'work', turnId: 't1', count: 137, span: 100},
  },
  // ③ 干完给结论，把问题交回用户
  {
    dur: 40,
    action: {
      type: 'reply',
      turnId: 't1',
      id: 'a1-0',
      block: {kind: 'text', lines: ['情况摸清了，能改。先定一件事：这个开关存哪？只存本地，还是登录用户要跟账号走？']},
    },
  },
  // ⑤ 第二轮：用户补充
  {
    dur: 35,
    action: {
      type: 'send',
      id: 't2',
      no: 2,
      userId: 'u2',
      user: '存 localStorage，登录的用户要同步到后端。',
    },
  },
  // ⑥ 助手反问：后端字段现在加吗
  {
    dur: 35,
    action: {
      type: 'reply',
      turnId: 't2',
      id: 'a2-0',
      block: {kind: 'text', lines: ['那后端得加一个字段，这次一起改？']},
    },
  },
  // ⑦ 第三轮：用户拍板范围
  {
    dur: 30,
    action: {
      type: 'send',
      id: 't3',
      no: 3,
      userId: 'u3',
      user: '先只做前端，后端下个版本再说。',
    },
  },
  // ⑧ 方案确认：这一镜的落点
  {
    dur: 50,
    action: {
      type: 'reply',
      turnId: 't3',
      id: 'a3-0',
      block: {
        kind: 'text',
        lines: [
          '方案：',
          '① 新增 useTheme，读系统偏好，可手动覆盖',
          '② 三处硬编码改成 CSS 变量',
          '③ localStorage 持久化',
          '④ 后端同步留 TODO，下个版本接',
        ],
      },
    },
  },
  // ⑨ 「开始开发」不在这里：它要等上下文清干净了才发，
  //    由 OpeningDemo 的时间轴在标记动作之后补上。
]);
