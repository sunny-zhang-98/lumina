# 管理者清单（doc/managers）

每个 yml = 一个功能域的管理者。文件名 = 域 id（如 `sop.yaml`）。

## 格式

```yaml
name: sop                  # 域 id，与文件名一致
title: SOP 功能            # 人类可读名
owner: human               # human = 人管核心，其余交 AI；ai = 全交 AI

description: |
  像 AGENT.md 一样的记忆：这块是干什么的、核心不变量。

rules:                     # 规则分区，统一规范（未来扩展）
  boundary: |
    功能边界：只管什么、不碰什么。
  design: |
    设计需求：内部的关键设计决定。
  coupling: |
    耦合：上游依赖谁、下游谁依赖我、跨区注意什么。

files:                     # 管理目标清单，四区固定，必须放文件最后
  core:                    # 核心逻辑 —— 人管，必须精简
    - src/foo/mod.rs
  storage:                 # 存储逻辑
    - src/models/foo.rs
  api:                     # 接口逻辑
    - src/api/foo.rs
  frontend:                # 前端逻辑
    - frontend/src/api/foo.ts
```

## 四区定义

| 区 | 内容 | 负责人 |
|---|---|---|
| `core` | 引擎 / 校验 / 裁决 / 加载等核心逻辑 | 人（精简、不出错） |
| `storage` | models / repositories / migration | AI |
| `api` | HTTP handler | AI |
| `frontend` | Vue / TS | AI |

## 约定

1. `files` 段必须是文件**最后一个顶层键**。
2. 路径相对仓库根，每行一条，缩进 4 空格 `- path`。
3. 统计脚本只数这些清单里的文件行数。

## 统计

```bash
bash scripts/manager-lines.sh sop            # 四区汇总 + 合计
bash scripts/manager-lines.sh sop core       # 只看核心区，逐文件列出
bash scripts/manager-lines.sh sop all -v     # 全部逐文件列出
```
