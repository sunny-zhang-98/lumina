// 业务系统接入 AI —— 状态。
//
// 对应 DESIGN.md：
//   「你只需要给前端项目的所有表单和按钮 提供一份同等的工具注册」
//   「完全使用登录用户和当时操作页面的完全一致的能力」
//   「并能在你的系统里完成可视化的交互式审核和操作」
//
// 这套演示要说明的不是「一个表单能接」，而是「换个系统还是同一句话」，
// 所以屏幕全部由数据描述：加一个系统 = 往 APPS 里加一条，不写新组件。

export type Field = {
  label: string;
  /** AI 要填的值 */
  value: string;
  /** 空表单时显示的提示 */
  hint: string;
  kind?: 'text' | 'select';
};

export type App = {
  key: string;
  /** 系统名，如 OA 协同办公 */
  name: string;
  /** 顶部一句说明 */
  desc: string;
  /** 注册出来的工具名 */
  tool: string;
  /** 提交按钮文案 */
  submit: string;
  /** 配色，组件映射到 theme */
  accent: 'green' | 'blue' | 'warm';
  fields: Field[];
  /** 提交后的一句话结果 */
  done: string;
};

export const APPS: App[] = [
  {
    key: 'oa',
    name: 'OA 协同办公',
    desc: '请假 / 报销 / 用章',
    tool: 'oa.leave.create',
    submit: '提交申请',
    accent: 'green',
    done: 'OA-20240603-1024 已创建，流转至直属主管',
    fields: [
      {label: '请假类型', value: '年假', hint: '请选择', kind: 'select'},
      {label: '开始时间', value: '2024-06-03', hint: '请选择日期'},
      {label: '请假时长', value: '3 天', hint: '请输入'},
      {label: '请假理由', value: '回老家办事，已交接本周任务', hint: '请输入'},
    ],
  },
  {
    key: 'erp',
    name: 'ERP 供应链',
    desc: '采购 / 库存 / 供应商',
    tool: 'erp.purchase.create',
    submit: '创建采购单',
    accent: 'blue',
    done: 'PO-20240603-077 已创建，待采购主管审批',
    fields: [
      {label: '供应商', value: '华东电子', hint: '请选择', kind: 'select'},
      {label: '物料', value: 'SSD 1TB · SN-7742', hint: '请选择'},
      {label: '采购数量', value: '200', hint: '请输入'},
      {label: '期望交期', value: '2024-06-20', hint: '请选择日期'},
    ],
  },
  {
    key: 'crm',
    name: 'CRM 客户',
    desc: '线索 / 商机 / 跟进',
    tool: 'crm.followup.create',
    submit: '保存跟进',
    accent: 'warm',
    done: '远航科技的跟进记录已保存，下次提醒 06-05',
    fields: [
      {label: '客户', value: '远航科技', hint: '请选择', kind: 'select'},
      {label: '当前阶段', value: '方案确认', hint: '请选择', kind: 'select'},
      {label: '下次联系', value: '2024-06-05', hint: '请选择日期'},
      {label: '跟进备注', value: '等对方内部排期，周五再确认一次', hint: '请输入'},
    ],
  },
];

export const appOf = (key: string): App =>
  APPS.find((a) => a.key === key) ?? APPS[0];

/** 审核框的三种状态：等你点 / 已提交 / 已取消 */
export type Review = 'ask' | 'done' | 'cancel';

export type BridgeState = {
  app: string;
  /** 表单是否已经声明成工具 */
  bound: boolean;
  /** AI 传进来的参数，按字段顺序 */
  args: string[];
  /** 这次 call 的帧；组件拿它算「填到第几个字段」 */
  callAt?: number;
  review?: Review;
  /** 最近一次变化的帧，做淡入 */
  at: number;
};

export const EMPTY_BRIDGE: BridgeState = {
  app: 'oa',
  bound: false,
  args: [],
  at: 0,
};

export type BridgeAction =
  /** 给这个表单挂一句声明 */
  | {type: 'bind'}
  /** 换系统：连线保持着，内容全换 */
  | {type: 'switch'; app: string}
  /** AI 发调用，参数按字段顺序进来 */
  | {type: 'call'; args: string[]}
  /** 业务系统弹自己的审核框 */
  | {type: 'ask'}
  /** 在审核框里点提交 */
  | {type: 'confirm'}
  /** 在审核框里点取消 */
  | {type: 'cancel'};

export const reduce = (
  s: BridgeState,
  a: BridgeAction,
  at = 0,
): BridgeState => {
  switch (a.type) {
    case 'bind':
      return {...s, bound: true, at};

    case 'switch':
      // 换系统只换内容：注册还在，所以 bound 保留
      return {...EMPTY_BRIDGE, app: a.app, bound: true, at};

    case 'call':
      return {
        ...s,
        args: a.args,
        callAt: at,
        review: undefined,
        at,
      };

    case 'ask':
      return {...s, review: 'ask', at};

    case 'confirm':
      return {...s, review: 'done', at};

    case 'cancel':
      return {...s, review: 'cancel', args: [], at};
  }
};
