// 章节 id → 组件 的唯一映射，Root / Main 共用，避免两处重复维护。
// 新章节：在 scenes/ 下建文件，import 进来，往 SCENES 里加一条。

import type React from 'react';
import {CompareDemo} from './CompareDemo';
import {ExperienceDemo} from './ExperienceDemo';
import {LuaPackDemo} from './LuaPackDemo';
import {ModeFlowDemo} from './ModeFlowDemo';
import {OpeningDemo} from './OpeningDemo';
import {OpeningTitle} from './OpeningTitle';
import {OutroDemo} from './OutroDemo';
import {SopDemo} from './SopDemo';
import {ToolSdkDemo} from './ToolSdkDemo';
import {VSCodeDemo} from './VSCodeDemo';

export const SCENES: Record<string, React.FC> = {
  OpeningTitle,
  OpeningDemo,
  ModeFlowDemo,
  ToolSdkDemo,
  LuaPackDemo,
  VSCodeDemo,
  SopDemo,
  ExperienceDemo,
  CompareDemo,
  OutroDemo,
};
