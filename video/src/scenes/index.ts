// 章节 id → 组件 的唯一映射，Root / Main 共用，避免两处重复维护

import type React from 'react';
import {Intro} from './Intro';
import {Context} from './Context';
import {SceneAbility} from './SceneAbility';
import {ScenarioCompare} from './ScenarioCompare';
import {SopFlow} from './SopFlow';
import {ModeTool} from './ModeTool';
import {ToolFive} from './ToolFive';
import {ReverseMcp} from './ReverseMcp';
import {PolicyChain} from './PolicyChain';
import {ApprovalPersist} from './ApprovalPersist';
import {LuaMacro} from './LuaMacro';
import {Growth} from './Growth';
import {Ending} from './Ending';

export const SCENES: Record<string, React.FC> = {
  Intro,
  Context,
  SceneAbility,
  ScenarioCompare,
  SopFlow,
  ModeTool,
  ToolFive,
  ReverseMcp,
  PolicyChain,
  ApprovalPersist,
  LuaMacro,
  Growth,
  Ending,
};
