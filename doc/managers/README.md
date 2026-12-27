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

interfaces:                # 对外接口：我对外提供什么能力
  http:
    - path: "GET /api/example"
      desc: "一句话"
      caller: "前端某某页"
  event:
    - channel: "example_tx"
      desc: "一句话"
      payload: "key1, key2"
  rust:
    - symbol: "Example::run"
      desc: "一句话"
      caller: "api::example"

dependencies:              # 依赖外部：我靠谁
  - type: module
    name: "other::Module"
    usage: "一句话"
  - type: db
    name: "some_table"
    usage: "一句话"
  - type: file
    name: "<data_dir>/xxx.yaml"
    usage: "一句话"
  - type: external
    name: "SQLite"
    usage: "一句话"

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

## interfaces 标准

三个固定分类，按实际有的写，没有就空列表：

| 分类 | 字段 | 必填 | 说明 |
|---|---|---|---|
| `http` | `path` | ✅ | `"POST /api/example"`，方法 + 路径 |
| | `desc` | ✅ | 一句话：这接口干什么 |
| | `caller` | 可选 | 主要调用方 |
| `event` | `channel` | ✅ | 广播频道，如 `flow_state_tx` |
| | `desc` | ✅ | 一句话 |
| | `payload` | 可选 | 关键字段，不用列全 |
| `rust` | `symbol` | ✅ | `Example::run` |
| | `desc` | ✅ | 一句话 |
| | `caller` | 可选 | 主要调用方 |

## dependencies 标准

一个列表，每项固定三个字段：

| 字段 | 必填 | 说明 |
|---|---|---|
| `type` | ✅ | `module` / `db` / `file` / `external` |
| `name` | ✅ | 模块路径、表名、文件路径、外部系统名 |
| `usage` | ✅ | 一句话：我拿它来干什么 |

`type` 取值：

- `module`：Rust 模块 / 结构体 / trait
- `db`：数据库表 / 列
- `file`：文件 / 目录
- `external`：进程外服务或运行时

## 约定

1. `interfaces` 和 `dependencies` 放在 `rules` 之后、`files` 之前。
2. `files` 段必须是文件**最后一个顶层键**。
3. `interfaces` / `dependencies` 只写事实，不写实现细节；每项说明控制在 20 字内。
4. 路径相对仓库根，每行一条，缩进 4 空格 `- path`。
5. 统计脚本只数 `files` 清单里的文件行数。

## 统计

```bash
bash scripts/manager-lines.sh sop            # 四区汇总 + 合计
bash scripts/manager-lines.sh sop core       # 只看核心区，逐文件列出
bash scripts/manager-lines.sh sop all -v     # 全部逐文件列出
```
