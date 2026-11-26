# 外部插件

外部程序可以把自己注册进 Agent 系统，提供**工具**和**状态**供模型使用。

接入方式是**一条 WebSocket 长连接**（协议 v2）：插件启动时主动连上系统，在同一条
连接上声明自己的能力、接收调用、推送状态。系统不去扫描或发现插件，也**不需要插件
自己能被人连上**。

协议是**自定义的**（不是 MCP）。MCP 将来可以作为一层适配器接进来，但它不是原生形态。

```
┌──────────────────────┐                          ┌──────────────────────┐
│   外部插件（你的进程） │                          │      本系统 (Agent)   │
└──────────────────────┘                          └──────────────────────┘
          │  ① WS /api/plugin-ws?token=…（握手鉴权一次）      │
          ├──────────────────────────────────────────────────►│
          │  ② hello / register（报备工具与状态，幂等）        │
          │              ── 连接保持 ──                        │
          │◄──────── invoke（用户对话触发工具调用）────────────┤
          │────────► {ok, result, render?}                    │
          │◄──────── state.get（每轮 LLM 调用前拉取）──────────┤
          │────────► state.update（插件主动推快照）────────────┤
```

v1 的形态（插件是一个独立部署的 HTTP 服务，系统按 `base_url` 回调）**已经删除**，
服务端不再有那条路径。存档的规范在 [`protocol/plugin-protocol-v1.md`](protocol/plugin-protocol-v1.md)，
读它不会帮你在今天接入系统。

---

## 从哪开始

**用 JS/TS 写**（SDK 已发布）：

1. [`js/README.md`](js/README.md) —— SDK 的完整 API 与设计说明
2. [`js/example/editor-plugin.ts`](js/example/editor-plugin.ts) —— 完整可运行的例子

```sh
pnpm add @agent/plugin-sdk      # definePlugin({…}).connect({…})
```

**用 Python 写**（SDK 已发布）：

1. [`python/README.md`](python/README.md) —— SDK 的完整 API 与设计说明
2. [`python/examples/plugin-echo/`](python/examples/plugin-echo/) —— 完整可运行的例子

```sh
pip install agent-plugin        # @plugin.tool / @plugin.state 装饰器
```

**用别的语言写**（Go / Rust / …）：

读 [`protocol/plugin-protocol-v2.md`](protocol/plugin-protocol-v2.md) 手写一个 WebSocket
客户端。机器可读的 JSON Schema 在
[`protocol/schema/v2/messages.json`](protocol/schema/v2/messages.json)。
两个 SDK 都只是其中一种实现，不含任何该语言独有的东西。

先跑通最短路径的话，看 [`protocol/plugin-quickstart.md`](protocol/plugin-quickstart.md)。

---

## 目录

```
plugin/
├── README.md                  # 本文件
├── protocol/                  # 语言无关
│   ├── plugin-protocol-v2.md  #   ✅ 完整规范：当前有效的协议
│   ├── plugin-protocol-v1.md  #   📦 存档：已废弃的 HTTP 形态
│   ├── plugin-quickstart.md   #   5 分钟跑通
│   └── schema/
│       ├── v2/messages.json   #   机器可读定义（2020-12），全部消息按 $defs 分节
│       └── v1/                #   存档
├── js/                        # JS/TS SDK（已发布为 @agent/plugin-sdk）
│   ├── README.md              #   SDK 文档
│   ├── example/               #   可运行示例
│   └── test/e2e.mjs           #   SDK 端到端测试
├── python/                    # Python SDK（已发布为 agent-plugin）
│   ├── README.md              #   SDK 文档
│   ├── pyproject.toml         #   hatchling，单模块
│   └── examples/plugin-echo/  #   可运行示例
└── tests/
    ├── smoke_ws.py            # 协议回归测试（手写 WS，不经 SDK）
    └── e2e_py_sdk.py          # Python SDK 端到端测试（e2e.mjs 的对等物）
```

---

## 先记住四条

1. **握手要鉴权。** 系统侧必须先设 `PLUGIN_REGISTER_TOKEN`，否则 `/api/plugin-ws`
   返回 `503`（**默认关闭，而非默认开放**）。token 不匹配则是 `401`。
   没有这道锁，任何能访问本端口的进程都能注册工具，让系统去执行任意代码 ——
   实打实的 RCE 入口。

2. **命名有硬约束。** `plugin_id` 只能 `^[a-z0-9][a-z0-9-]*$`（**禁下划线、禁点号**），
   工具 `name` / 状态 `key` 只能 `^[a-zA-Z0-9_-]+$`（**禁点号**）。
   禁下划线不是洁癖：系统内部用点号命名、发给 LLM 时转下划线，命名空间含下划线会让
   这个转换不再唯一。理由与反例见[规范第 0 节](protocol/plugin-protocol-v2.md#0-给编写注册逻辑的-agent先读这一节)。

3. **工具和状态是两种东西，不要搞混。** 工具是**动作**（模型主动调、结果进对话历史），
   状态是**观察**（用户勾选、每轮自动注入上下文、不进历史）。「读光标位置」应该是状态
   而不是工具 —— 做成工具的话模型得先想起来调它，每调一次烧一轮往返。

4. **插件提供的 HTML 只能在沙箱 iframe 里渲染。**
   协议里没有「把 HTML 注入主文档」的通道 —— 那是 XSS。视图数据经
   `window.__AGENT_DATA` 注入，沙箱内不能发网络请求（CSP `connect-src 'none'`）。

注册成功只代表工具进了「可用工具池」，还要在**角色面板里勾选**它，LLM 才看得见、调得动。
状态同理，勾选存在角色上，会话里可以另行覆盖。
