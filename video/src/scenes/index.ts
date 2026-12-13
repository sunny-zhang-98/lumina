// 章节 id → 组件 的唯一映射，Root / Main 共用，避免两处重复维护。
// 新章节：在 scenes/ 下建文件，import 进来，往 SCENES 里加一条。

import type React from 'react';
import {ContextDemo} from './ContextDemo';

export const SCENES: Record<string, React.FC> = {
  ContextDemo,
};
