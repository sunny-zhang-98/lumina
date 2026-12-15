// 章节 id → 组件 的唯一映射，Root / Main 共用，避免两处重复维护。
// 新章节：在 scenes/ 下建文件，import 进来，往 SCENES 里加一条。

import type React from 'react';
import {BoardDemo} from './BoardDemo';
import {CompareDemo} from './CompareDemo';
import {ContextDemo} from './ContextDemo';
import {CurveLab} from './CurveLab';
import {EditorDemo} from './EditorDemo';
import {ExperienceDemo} from './ExperienceDemo';
import {LinkedDemo} from './LinkedDemo';
import {LuaPackDemo} from './LuaPackDemo';
import {ModeDemo} from './ModeDemo';
import {ModeFlowDemo} from './ModeFlowDemo';
import {OpeningDemo} from './OpeningDemo';
import {OpeningTitle} from './OpeningTitle';
import {OutroDemo} from './OutroDemo';
import {PolicyDemo} from './PolicyDemo';
import {SopDemo} from './SopDemo';
import {ToolSdkDemo} from './ToolSdkDemo';
import {TravelDemo} from './TravelDemo';
import {ToolMorphDemo} from './ToolMorphDemo';
import {ToolMorphReal} from './ToolMorphReal';
import {VSCodeDemo} from './VSCodeDemo';

export const SCENES: Record<string, React.FC> = {
  OpeningTitle,
  OpeningDemo,
  ModeFlowDemo,
  ContextDemo,
  ModeDemo,
  BoardDemo,
  PolicyDemo,
  EditorDemo,
  LinkedDemo,
  VSCodeDemo,
  ToolSdkDemo,
  LuaPackDemo,
  SopDemo,
  ExperienceDemo,
  CompareDemo,
  OutroDemo,
  TravelDemo,
  ToolMorphDemo,
  ToolMorphReal,
  CurveLab,
};
