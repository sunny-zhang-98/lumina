import React from 'react';

export type NodeKind =
  | 'user'
  | 'scene'
  | 'mode'
  | 'instruction'
  | 'tool'
  | 'cleanup';

export const NODE_LABEL: Record<NodeKind, string> = {
  user: '用户对话',
  scene: '场景',
  mode: '模式切换',
  instruction: '指令',
  tool: '工具',
  cleanup: '清理',
};

/** SOP 节点卡片。被场景流图复用。 */
export const NodeCard: React.FC<{
  kind: NodeKind;
  label?: string;
  color: string;
  highlighted?: boolean;
  progress?: number; // 0..1，高亮描边进度
}> = ({kind, label, color, highlighted, progress = 1}) => (
  <div
    style={{
      padding: '20px 28px',
      borderRadius: 16,
      background: '#171B26',
      border: `2px solid ${highlighted ? color : '#262C3A'}`,
      boxShadow: highlighted ? `0 0 32px ${color}55` : 'none',
      color: '#E8EAF0',
      fontSize: 28,
      minWidth: 180,
      textAlign: 'center',
      opacity: 0.4 + progress * 0.6,
    }}
  >
    <div style={{fontSize: 16, color, letterSpacing: 2, marginBottom: 8}}>
      {NODE_LABEL[kind]}
    </div>
    {label ?? NODE_LABEL[kind]}
  </div>
);
