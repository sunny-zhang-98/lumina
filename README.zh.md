# Lumina

**Lumina** 是一个主打完全透明与全方位可控的极简 Agent 框架。

每个角色由一份 system prompt 和一组工具白名单定义，工具可设自动运行或人工审批；工具可以内置，也可以来自外部插件，或用 Lua 现场组合。

> [English](README.md) | 中文

## 设计理念

- **透明**：每一次 LLM 调用、每一次工具调用与结果都完整存进数据库，无内存中间态、无黑盒。
- **可控**：工具可逐个设人工审批；Lua 策略可对参数做黑/白名单与危险性判定，改前先跑测试用例。
- **极简**：框架本身不预置领域工具，只负责编排；具体能力按需接入，用不到的部分不会拖累你。

## 特性

- **多角色**：每个角色一套 system prompt + 工具白名单，工具可设自动运行或人工审批。
- **工具审批**：`auto_run: false` 的工具调用会暂停等待确认，DB 是唯一状态源，刷新/重启可恢复。
- **外部插件**：任何语言的程序都能通过一条 WebSocket 长连接接入，声明工具与状态（自定义协议，非 MCP）。
- **Lua 软工具**：用脚本把已有工具编排成新工具，无需编译。
- **工具策略**：用 Lua 规则控制工具调用（黑/白名单、危险判定），支持测试用例。
- **经验系统**：灵感 → 方向 → 目标 → 行动 → 结论 的闭环，带目标 DAG 图。

## 技术栈

| 层 | 技术 |
|---|---|
| 后端 | Rust · Axum 0.8 · SeaORM（PostgreSQL） |
| 前端 | Vue 3 · TypeScript · Vite |
| LLM | 任意 Anthropic 兼容 Messages API（默认 DeepSeek） |

## 快速开始

```bash
cp .env.example .env      # 填入 LLM_API_KEY 与 DATABASE_URL
cargo run                 # 后端：自动 migration + seed
cd frontend && pnpm install && pnpm dev   # 前端
```

## 文档

| 文档 | 内容 |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | 架构与实现：数据约定、目录结构、API、工具系统、插件协议 |
| [doc/工具系统.md](doc/工具系统.md) | 工具 / Registry / 命名 / 渲染 |
| [doc/经验系统.md](doc/经验系统.md) | 经验系统设计 |
| [plugin/README.md](plugin/README.md) | 外部插件：协议规范与 JS / Python SDK |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 开发与提交指南 |

## 许可证

[MIT](LICENSE) © 2026 张晨阳 Sunny Zhang
