# Lumina

**Lumina** is a minimal agent framework built for full transparency and end-to-end control. Each role is defined by a system prompt and a whitelist of tools; tools can run automatically or wait for human approval, and they can be built in, provided by external plugins, or composed on the fly with Lua.

[English](README.md) | [中文](README.zh.md)

## Philosophy

- **Transparent**: every LLM call, tool invocation, and result is persisted to the database — no in-memory state, no black box.
- **Controllable**: any tool can require human approval; Lua policies enforce allow/deny lists and risk checks, with test cases you run before deploying.
- **Minimal**: the framework ships no domain tools — it only orchestrates. Capabilities are plugged in as needed, and nothing unused gets in your way.

## Features

- **Multi-role**: each role gets its own system prompt and tool whitelist; every tool can be set to auto-run or require manual approval.
- **Tool approval**: tools with `auto_run: false` pause and wait for confirmation. The DB is the single source of truth, so a refresh or restart resumes cleanly.
- **External plugins**: programs in any language connect over a single WebSocket long connection to declare tools and state (a custom protocol, not MCP).
- **Lua soft tools**: compose existing tools into new ones with a script — no compilation.
- **Tool policies**: govern tool calls with Lua rules (allow/deny lists, risk checks) and test cases.
- **Experience system**: a research-decision loop (inspiration → direction → goal → action → conclusion) with a goal DAG.

## Tech Stack

| Layer | Technology |
|---|---|
| Backend | Rust · Axum 0.8 · SeaORM (SQLite) |
| Frontend | Vue 3 · TypeScript · Vite |
| LLM | Any Anthropic-compatible Messages API (DeepSeek by default) |

## Quick Start

```bash
cp .env.example .env      # fill in LLM_API_KEY
cargo run                 # backend: auto migration + seed
cd frontend && pnpm install && pnpm dev   # frontend
```

## Docs

| Doc | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Architecture and internals: data conventions, layout, API, tool system, plugin protocol |
| [doc/开发指南.md](doc/开发指南.md) | Developer guide: layering, adding a tool / API / WS event, pitfalls, self-check |
| [doc/工具系统.md](doc/工具系统.md) | Tools / Registry / naming / rendering |
| [doc/经验系统.md](doc/经验系统.md) | Experience system design |
| [plugin/README.md](plugin/README.md) | External plugins: protocol spec, JS / Python SDKs |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development and contribution guide |

## License

[MIT](LICENSE) © 2026 张晨阳 Sunny Zhang
