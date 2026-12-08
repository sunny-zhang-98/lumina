<p align="center">
  <img src="logo.png" width="128" height="120">
</p>
# Lumina

**Lumina** is a human-centric agent framework.

Transparent and controllable, human decision-making, SOP experience, anti-MCP tool registration, Lua tool macros, personal growth system

> English | [中文](README.zh.md)

## Philosophy

### Humans control everything

Unlike most other harnesses, this project deliberately contains no AI self-evolution mechanism.

No **self-evolution**, no AI decision-making, and the AI never writes its own memory. You can, however, orchestrate your own evolution using the built-in SOP.

The agent loop is entirely steered by the user: you decide the direction, when to act, when to consolidate, what to remember, and which memory to use.

You see everything, and we lower the cognitive load of your work through other mechanisms.

Lumina's core is a streaming thought-guidance system. Each AI employee is represented by an SOP flow made of scene nodes and instruction-guidance nodes. You can switch freely between modes, and the flow suggests the next steps based on the current node — for example, moving from the write-code scene to the test or commit scene, where each scene is a set of tools or a thinking-guidance instruction.

You can think of this flow as Skill contextualization: instead of searching every Skill, we surface the Skills you may need next based on the current scene. Scene switching is entirely controlled by the human, not decided by the AI.

An SOP consists of six kinds of nodes: a **user-dialogue** node halts and waits for you to speak and manually choose the next step, while the other nodes advance automatically; a **scene** node switches the current scene; a **mode-switch** node swaps in that scene's tool pack and approval policy; an **instruction** node runs one LLM loop with a given prompt; a **tool** node executes a tool directly (e.g. load AGENT.md, run tests); and a **cleanup** node marks all messages in the current scene that are not flagged for keeping as deleted.

The core of SOP is not process formalization but four things: **scene** (what you are doing now), **capability** (which tools this scene allows), **guidance** (splitting a complex problem into steps with several instruction nodes), and **keeping key memories while forgetting process information**.

A mode provides a set of tools and an approval policy, letting you precisely control what the AI may execute in the current scene and what error message it gets when it steps out of bounds.

### Every tool is registered by an external plugin

We do not provide MCP; we offer a brand-new tool protocol instead.

Unlike MCP, the tool provider side actively registers itself with Lumina.

We provide libraries for JS, Python and other languages to help you quickly declare tool definitions in your own system's client and register them with the agent.

You do not need to modify your server or permissions — just define the tools on the client side, where humans operate.

### Powerful tool definitions

Besides the standard `invoke` implementation, a tool also provides the following:

- an HTML template that renders its parameters in the UI
- a `preview` method returning HTML that renders a post-execution result preview inside the agent
- where approval happens — the client can do its own previewing and approval, so you do not need to build a chat window for every business system

In other words, a tool has five parts, not just "parameters" and "execution":

```json
{
  "preview":       "pre-execution result: preview only, no side effects",
  "params_html":   "render the parameters into human-readable content in the conversation",
  "params_text":   "compress the key parameters into a one-line summary",
  "result_html":   "render the execution result",
  "approval_mode": "whether approval happens inside the agent or is handled by the tool provider"
}
```

Unlike other agents, we do not hand "which scene to enter next" to the AI: model decisions are slow and error-prone, whereas for a human who already understands the situation, the decision takes an instant. So after writing code, it is you who chooses whether to enter the test scene or the communication scene; the model only does the work inside the scene you selected.

### State interface

Things like the current working directory, the current git branch, the currently selected text, or arbitrary states of your business system can all be defined and exposed to the agent.

### Lua tool macros

The AI often repeats a set of standard actions. In this system you can consolidate them into a Lua script.

The AI then only needs to supply a few parameters to complete a standardized operation, and the approval policy becomes far simpler as a result.

### Manual context control

We take a fully manual approach: you must explicitly ask the AI to summarize, or turn summarization into an instruction node in the flow. You manually mark which rounds of messages are no longer needed and which should be kept; we also provide a window feature where you can select a round of messages and mark everything up to it for deletion.

And it is refined message by message, not an all-or-nothing cut: each message can be individually marked as **delete**, **simplify**, **compress**, or **keep**. The window position can be dragged manually, and you can directly see the rendered context that will actually be sent to the model for this round — not guess it.

Each role is defined by one system prompt and one tool whitelist; tools can be set to auto-run or require human approval, and can be built in, provided by external plugins, or composed on the fly with Lua.

### Experience system

I did not design AI self-evolution, but I designed an evolution system for myself — the experience system.

It mainly consists of capital, inspiration, goals and conclusions, to help us explore and grow.

Capital is for sorting out what I have now — and not just money.

Goals are for sorting out what we want to do; they form a directed acyclic graph where you can break down your ultimate life goals.

Conclusions are the experience gained while executing goals; you may find them useful in future goal actions.

## Quick Start

There is no bundled browser — just a server and embedded frontend code. No installation process: click and run.

Simply download the executable for your operating system and double-click it.

## Tech Stack

| Layer | Technology |
|---|---|
| Backend | Rust · Axum 0.8 · SeaORM (SQLite) |
| Frontend | Vue 3 · TypeScript · Vite |
| LLM | Any Anthropic-compatible Messages API (DeepSeek by default) |

## Quick Start

There is no bundled browser — just a server and embedded frontend code. No installation process: click and run.

Simply download the executable for your operating system and double-click it.

## Docs

### Getting started

| Doc | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Architecture and internals: data conventions, layout, API, tool system, plugin protocol |

### Development

| Doc | Contents |
|---|---|
| [doc/开发指南.md](doc/开发指南.md) | Developer guide: layering, adding a tool / API / WS event, hard conventions, pitfalls, pre-commit self-check |
| [doc/design/SOP.md](doc/design/SOP.md) | SOP (Standard Operating Procedure) design |
| [doc/design/policy-packs.md](doc/design/policy-packs.md) | Policy packs design |

### Writing plugins

| Doc | Contents |
|---|---|
| [plugin/README.md](plugin/README.md) | Plugin protocol spec overview |
| [plugin/js/README.md](plugin/js/README.md) | JS SDK: quick start / API / instances |
| [plugin/python/README.md](plugin/python/README.md) | Python SDK: quick start / API / instances |
| [plugin/python/examples/plugin-echo/README.md](plugin/python/examples/plugin-echo/README.md) | Example plugin: turn echo into your own plugin |

### Contributing

| Doc | Contents |
|---|---|
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development and contribution guide |
| [CHANGELOG.md](CHANGELOG.md) | Change log |

## License

[MIT](LICENSE) © 2026 张晨阳 Sunny Zhang
