import {EMPTY_EDITOR} from './policyKinds';
import type {EditorPolicy, EditorState, PolicyKind} from './policyKinds';

// 策略编辑窗 —— 状态机。同 contextActions / flowActions：
// 展示只认 state，state 只有一条路能变：执行 action。

export type EditorAction =
  /** 打开：一次把工具的策略铺开 */
  | {
      type: 'open';
      tool: string;
      policies: EditorPolicy[];
      order: string[];
      tab?: PolicyKind;
      sel?: string;
    }
  /** 切左栏 tab */
  | {type: 'tab'; kind: PolicyKind}
  /** 右栏选中一条策略看脚本 */
  | {type: 'select'; name: string}
  /** 脚本里高亮某一行（0 基），讲代码用 */
  | {type: 'cursor'; line: number}
  /** 新建一条策略，先不挂 */
  | {type: 'create'; policy: Omit<EditorPolicy, 'bornFrame' | 'bound'>}
  /** 挂到这个工具 */
  | {type: 'bind'; name: string}
  /** 从链里摘掉（不删定义） */
  | {type: 'unbind'; name: string}
  /** 调整执行顺序 */
  | {type: 'move'; name: string; dir: 'up' | 'down'};

export const reduce = (
  s: EditorState,
  a: EditorAction,
  at = 0,
): EditorState => {
  switch (a.type) {
    case 'open':
      return {
        ...s,
        tool: a.tool,
        policies: a.policies,
        order: a.order,
        tab: a.tab ?? 'blacklist',
        sel: a.sel ?? a.order[0],
        cursorLine: undefined,
        openAt: at,
      };

    case 'tab': {
      // 切 tab 会顺手选中这个类型下的第一条
      const first = s.policies.find((p) => p.kind === a.kind);
      return {...s, tab: a.kind, sel: first?.name, cursorLine: undefined};
    }

    case 'select':
      return {...s, sel: a.name, cursorLine: undefined};

    case 'cursor':
      return {...s, cursorLine: a.line};

    case 'create':
      return {
        ...s,
        tab: a.policy.kind,
        sel: a.policy.name,
        cursorLine: 0,
        policies: [
          ...s.policies,
          {...a.policy, bound: false, bornFrame: at},
        ],
      };

    case 'bind':
      if (s.order.includes(a.name)) return s;
      return {
        ...s,
        order: [...s.order, a.name],
        policies: s.policies.map((p) =>
          p.name === a.name ? {...p, bound: true} : p,
        ),
      };

    case 'unbind':
      return {
        ...s,
        order: s.order.filter((n) => n !== a.name),
        policies: s.policies.map((p) =>
          p.name === a.name ? {...p, bound: false} : p,
        ),
      };

    case 'move': {
      const i = s.order.indexOf(a.name);
      if (i < 0) return s;
      const j = a.dir === 'up' ? i - 1 : i + 1;
      if (j < 0 || j >= s.order.length) return s;
      const order = [...s.order];
      const tmp = order[i];
      order[i] = order[j];
      order[j] = tmp;
      return {...s, order};
    }
  }
};


