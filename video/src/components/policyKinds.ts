// 策略编辑窗 —— 状态机。照着 frontend/src/components/policy/SopPolicyDialog.vue：
// 左栏三 tab / 候选列表 / 执行顺序链，右栏 Lua 脚本。
//
// 模型照后端：
//   - 策略用名字标识，没有 id，存在 sop.yaml 里，全局复用
//   - 黑 / 白名单按工具绑定，顺序即执行顺序
//   - danger 不参与绑定，所以它的 tab 里没有「执行顺序」

import {COLOR} from '../theme';

export type PolicyKind = 'danger' | 'blacklist' | 'whitelist';

export type EditorPolicy = {
  name: string;
  kind: PolicyKind;
  /** 脚本按行给，方便逐行高亮 */
  script: string[];
  /** 是否挂在这个工具上 */
  bound: boolean;
  bornFrame: number;
};

export type EditorState = {
  /** 正在编辑哪个工具 */
  tool: string;
  tab: PolicyKind;
  /** 右栏选中的策略名 */
  sel?: string;
  policies: EditorPolicy[];
  /** 绑定顺序，只有黑 / 白名单有意义 */
  order: string[];
  /** 脚本里高亮到第几行（0 基） */
  cursorLine?: number;
  /** 窗口打开的时刻 */
  openAt?: number;
};

export const KIND_LABEL: Record<PolicyKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
};

export const KIND_HINT: Record<PolicyKind, string> = {
  danger: '按策略自身的 tool 命中即生效，不参与绑定。返回 safe / risky。',
  blacklist: '按工具绑定。任意一条 deny 就拦，全部 pass 才放行。',
  whitelist: '按工具绑定。任意一条 pass 就放行，否则转人工确认。',
};

export const KIND_COLOR: Record<PolicyKind, string> = {
  danger: COLOR.accentRed,
  blacklist: COLOR.accentWarm,
  whitelist: COLOR.accentGreen,
};

export const EMPTY_EDITOR: EditorState = {
  tool: '',
  tab: 'blacklist',
  policies: [],
  order: [],
};
