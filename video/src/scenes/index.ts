// 章节 id → 组件 的唯一映射，Root / Main 共用，避免两处重复维护。
// 新章节：在 scenes/ 下建文件，import 进来，往 SCENES 里加一条。

import type React from 'react';
import {CompareDemo} from './CompareDemo';
import {LuaPackDemo} from './LuaPackDemo';
import {ModeFlowDemo} from './ModeFlowDemo';
import {OpeningDemo} from './OpeningDemo';
import {OpeningTitle} from './OpeningTitle';
import {OutroDemo} from './OutroDemo';
import {PreviewContext} from './PreviewContext';
import {PreviewPolicy} from './PreviewPolicy';
import {PreviewRegistry} from './PreviewRegistry';
import {PreviewSop} from './PreviewSop';
import {PreviewWrap} from './PreviewWrap';
import {SopDemo} from './SopDemo';
import {ToolSdkDemo} from './ToolSdkDemo';

export const SCENES: Record<string, React.FC> = {
  OpeningTitle,
  PreviewSop,
  PreviewPolicy,
  PreviewRegistry,
  PreviewWrap,
  PreviewContext,
  OpeningDemo,
  ModeFlowDemo,
  ToolSdkDemo,
  LuaPackDemo,
  SopDemo,
  CompareDemo,
  OutroDemo,
};
