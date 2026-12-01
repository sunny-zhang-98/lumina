# Lumina

> 本文是 **Lumina** 的**设计与实现说明**（技术栈、数据约定、目录结构、API、工具系统、插件协议、部署）。
> 对外项目介绍见 [README.md](README.md)。

多角色 AI 智能体对话系统。每个角色可自定义 system prompt、工具白名单及工具自动运行策略。

## 技术栈

| 层 | 技术 |
|---|---|
| 后端 | Rust + Axum 0.8 + SeaORM（SQLite，sqlx 仅存量遗留，禁止新增） |
| 前端 | Vue 3 + TypeScript + Vite |
| LLM | DeepSeek (Anthropic 兼容 Messages API) |
| 数据库 | SQLite（`data/lumina.db`，单文件、单连接串行） |

### 数据访问：只用 SeaORM，禁止新增 sqlx

> **硬性规定：今后所有数据库访问一律用 SeaORM。禁止新增任何 sqlx 代码** ——
> 包括 `sqlx::query!` / `query_as!` / `query()` 手写 SQL、`sqlx::migrate!`，
> 以及新的 `migrations/*.sql`。新增表、新增字段、新增查询，全部走 SeaORM 实体 +
> SeaORM 迁移。

- **现状**：存量代码里还有 sqlx（roles / sessions / plugins 等），属于历史遗留，**只许改不许长**
  —— 碰到存量 sqlx 代码应顺手改成 SeaORM，而不是照着它的样子再写一份新的。
- **唯一例外**：连接池桥接（SeaORM 复用同一个 sqlx 连接池）不算数据访问逻辑。
- **迁移策略**：旧 `.sql` 迁移文件不再参与执行（仅作历史）。所有形状变更走 SeaORM 迁移
  （`src/migration/`，`seaql_migrations` 记账），**且必须是增量迁移**。
- **注意**：`m20261129_000001_initial.rs` 之外的迁移没有从零重建能力，只能叠加；
  所以任何变更都要写成可增量执行的形式，不能依赖「删库重来」。

### 数据安全：绝对禁止删库重建

> **硬性规定：任何情况下都不要删 `data/lumina.db` 重建。** 库里有真实对话与经验数据，
> 删掉不可恢复。迁移集合变了、形状对不上、`seaql_migrations` 记录不匹配 —— 都不是
> 删库的理由，写增量迁移解决。

- **加列**：`ALTER TABLE ... ADD COLUMN`，SQLite 原地改，不重建表。
- **改列名**：`ALTER TABLE ... RENAME COLUMN`（SQLite ≥ 3.25）。
- **加/删索引、改默认值**：原地 ALTER。
- **确实要重建表**（改类型、加约束等 SQLite 不支持的变更）：必须先
  `PRAGMA foreign_keys=OFF`，**且要在事务外执行**（事务内改这个 PRAGMA 无效）。
  否则 `DROP TABLE` 会顺着 `ON DELETE CASCADE` 把子表数据一起删光 ——
  项目历史上就出过一次，`messages` 被删空。
- 迁移写完先在**库副本**上跑一遍：`cp data/lumina.db data/lumina.db.bak`。

## 需求定义

### 消息结构

- 一次 LLM call = 一条 assistant 消息（content 包含 text / thinking / tool_use blocks）
- 工具执行结果（tool_result）**单独存一条 user 消息**，不塞进 assistant 消息
- Anthropic API 约束：tool_result 只能在 user 消息中
- 每轮 LLM call 发送 `message_start` 事件，前端据此创建新消息气泡
- 用户消息和 assistant 消息交替存储
- 加载消息时自动合并连续同 role 的 DB 行，保证 LLM API 合法性

### 字段命名（全栈统一）

| 含义 | DB / 后端 | 前端 SSE 事件名 |
|---|---|---|
| 工具调用 | `tool_use` | `tool_call` |
| 工具结果 | `tool_result` | `tool_result` |
| 审批请求 | — | `tool_approval_required` |

### 会话

- 会话（session）不绑定角色，角色通过 `session_roles` 表记录切换历史
- 会话标题 = 用户第一条消息（截取前 50 字）
- 消息持久化到 DB，`messages` 表关联 `session_id` 和 `role_id`
- 会话可切换、可同时多会话聊天

### 工具审批

- `auto_run: false` 的工具：LLM 调用后暂停，等待用户确认或拒绝
- Agent loop 通过 `tokio::sync::Notify` 永久阻塞，**不超时**
- 一次 LLM call 的多个工具依次处理：auto_run 直接执行+持久化，审批工具发通知后阻塞
- `POST /api/chat/approve` 执行工具 + 写 DB + `notify_one()` 唤醒 agent loop
- 刷新页面 / 重启：新 SSE 连接进来 → 从 DB 加载消息 → 检测未处理的 tool_use → 注册 Notify 重新等待
- **DB 是唯一状态源**，无内存 channel、无超时

### 环境要求

- Rust (edition 2024)
- Node.js 20+
- pnpm
- PostgreSQL

### 配置

```bash
cp .env.example .env
```

`.env` 内容：

```env
LLM_API_KEY=sk-xxxxxxxx
LLM_BASE_URL=https://api.deepseek.com/anthropic
LLM_MODEL=deepseek-v4-pro

# 可选：开启外部插件接入。不设则 /api/plugin-ws 的握手返回 503（默认关闭）。
PLUGIN_REGISTER_TOKEN=

# 可选：联网搜索工具 web.tavily_search 的 API key。不设则该工具调用时报错。
TAVILY_API_KEY=
```

数据库不用配：固定是 SQLite 单文件 `data/lumina.db`，首次启动自动建库。

### 启动

```bash
# 1. 启动后端（自动 migration + seed）
cargo run

# 2. 启动前端 dev server
cd frontend && pnpm install && pnpm dev
```

打开 `http://localhost:5173`，左侧选角色，右侧对话。

## 项目结构

```
src/
├── main.rs                  # Axum 路由、handlers、启动入口、ok_or_sse! 宏
├── agent/
│   ├── mod.rs               # run_agent_loop、resolve_tool_uses、load_session_messages
│   └── stream.rs            # collect_stream（LLM SSE 流解析 + 前端推送）
├── db.rs                    # 数据库连接池、migration
├── models/
│   ├── agent_types.rs       # LlmClient、AnthropicMessage、ContentBlock、SseData/SseEvent、RoleConfig
│   ├── role.rs              # Role 数据模型 + ToolSetting
│   └── session.rs           # Session / Message / SessionRole 模型
├── repositories/
│   ├── role.rs              # Role CRUD + 种子数据
│   └── session.rs           # Session / Message / SessionRole CRUD
├── tools/                   # 工具系统（详见 doc/工具系统.md）
│   ├── mod.rs               # Tool trait、ToolDef、ToolRegistry、ToolRender（含 API↔内部名映射）
│   ├── exp/                 # exp.* 内置工具（经验系统）
│   ├── default/             # default.* 无固定分类的内置工具
│   ├── policy/              # policy.* 工具策略
│   └── luatool/             # lua.* 软工具 + luamgr.* 管理工具
├── plugins/                 # 外部插件协议（自定义 v2，WebSocket 长连接）
│   ├── protocol.rs          # 协议类型的权威定义（消息信封、hello/register/invoke/state.get）
│   ├── connection.rs        # 一条活的插件连接：握手鉴权、读写循环、待决请求配对
│   ├── tool.rs              # PluginTool：把插件工具包装成本系统的 Tool
│   ├── binding.rs           # 会话 → 实例的运行时绑定（含自动绑定与过期绑定覆盖）
│   ├── probe.rs             # 状态取值的共用规则：逐 key 优先级、截断、分类
│   └── manager.rs           # 活跃连接表 + 实例注册表 + 工具/状态重建
migrations/
├── 20250705000001_create_roles.sql
├── 20250705000002_rename_tools.sql
├── 20250706000001_create_sessions_messages.sql
└── 20261001000001_add_plugins.sql
plugin/                      # 外部插件：协议规范 + schema + SDK + 示例
├── protocol/                # 语言无关：v2 规范与机器可读 schema（v1 存档）
├── js/                      # JS/TS SDK（已发布为 @agent/plugin-sdk）
└── python/                  # Python SDK（已发布为 agent-plugin）
frontend/
└── src/
    ├── api/chat.ts          # API 类型、SSE 流、postMessage/openChatStream/approveTool
    ├── views/ChatView.vue   # 主界面
    └── views/skillist/      # 能力列表（/skillist）：能力树 + 编辑器 + 对话
doc/                         # 设计与需求文档（索引见下）
├── 开发指南.md              # 开发者上手：分层、怎么加工具/接口/WS 事件、坑、自检
├── 工具系统.md              # 工具概念：Tool/Registry/命名/执行链路/渲染
├── 经验系统.md              # 经验系统设计（灵感→…→结论 闭环）
├── 行动并入目标.md           # 行动并入目标的设计
├── 目标嵌套子图.md           # 目标 DAG 嵌套子图
├── TODO.md                  # 待办
├── demand/                  # 需求定义
│   ├── 流程化.md             # 流程（flow）：节点/引擎/接口 + 愿景（唯一文档）
│   ├── Lua组合工具.md        # 软工具（lua.* / luamgr.*）设计
│   ├── 工具策略.md           # 工具策略（policy.*）设计
│   ├── 工具策略-整改.md       # 工具策略整改
│   ├── 工具策略-助手提示词.md  # 工具策略助手提示词
│   ├── 会话实时切换.md        # 会话实时切换
│   └── 指令库.md             # 指令库
```

## 文档索引

顶层.md 多为**综述/设计**，`doc/demand/` 放**单一能力的原始需求**。关键文档：

| 文档 | 内容 |
|---|---|
| [`doc/开发指南.md`](doc/开发指南.md) | 开发者上手：分层、怎么加工具 / 接口 / WS 事件、坑、自检清单 |
| [`doc/工具系统.md`](doc/工具系统.md) | 工具系统综述：Tool / ToolDef / ToolRegistry / 命名 / 执行链路 / 渲染 |
| [`doc/经验系统.md`](doc/经验系统.md) | 经验系统设计 |

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 健康检查 |
| GET | `/api/tools` | 所有可用工具定义 |
| GET | `/api/roles` | 角色列表 |
| POST | `/api/roles` | 新建角色 |
| PUT | `/api/roles/:id` | 更新角色（prompt + tools） |
| GET | `/api/sessions` | 会话列表 |
| GET | `/api/sessions/:id` | 会话详情（含消息） |
| POST | `/api/sessions` | 新建会话 |
| DELETE | `/api/sessions/:id` | 删除会话 |
| POST | `/api/chat/message` | **发消息**：写入用户消息，返回 `session_id`（消息走 body） |
| GET | `/api/chat/stream` | SSE 流式对话（`session_id` 必填，只负责跑 agent loop） |
| POST | `/api/chat/approve` | 确认/拒绝待审批的工具调用 |
| GET | `/api/plugins` | 已注册的外部插件列表（只读，不返回 token） |
| DELETE | `/api/plugins/{plugin_id}` | 忘掉某个插件的注册记录（清 DB，与插件当前是否在线无关） |
| GET | `/api/plugin-ws` | **插件接入的唯一入口**。WebSocket 升级；握手鉴权见下 |

### 对话参数

**消息本体必须走 POST body，不能进 URL。** 流只能用 `EventSource` 开，而它只会发
GET —— 于是消息曾被塞进 query string。请求行有硬上限（Vite dev proxy 16 KiB、
hyper `MAX_URI_LEN` 65 534），中文百分号编码后一个字占 9 个字符，约 1 800 个汉字
就把请求撑爆：431/414 在 HTTP 解析层就被拒，**进不到 router**，表现为没有日志、
没有 SSE、消息也不落库。所以拆成两步：

```
POST /api/chat/message          # 消息走 body；省略 session_id 即新建会话
{"session_id": "xxx", "role_id": "xxx", "message": "很长的正文…"}
→ {"session_id": "xxx", "message_id": "xxx"}

GET /api/chat/stream?session_id=xxx&role_id=xxx&thinking_enabled=true&model_id=xxx
```

流上只允许短参数（id、开关）。`session_id` 必填 —— 会话和用户消息都由上面的 POST
备好；首次对话、以及刷新页面后重新接上（resume）走的是同一条流。

### 新建角色

```
POST /api/roles
Content-Type: application/json

{
  "name": "My Role",
  "system_prompt": "You are a helpful assistant.",
  "tools": [
    { "name": "fs.read_file", "auto_run": true },
    { "name": "fs.run_command", "auto_run": false }
  ]
}
```

### 工具审批

当 `auto_run: false` 的工具被 LLM 调用时，Agent 通过 SSE 发送 `tool_approval_required` 事件并阻塞等待。用户在前端点击「确认执行」或「拒绝」后：

```
POST /api/chat/approve
Content-Type: application/json

{ "session_id": "xxx", "message_id": "xxx", "tool_use_id": "toolu_xxx", "approved": true }

{ "session_id": "xxx", "message_id": "xxx", "tool_use_id": "toolu_xxx", "approved": false, "reason": "不想执行这个命令" }
```

审批 API 执行/拒绝后写 DB 并唤醒 agent loop，SSE 不间断继续流式输出。

## 角色

首次启动自动导入 5 个预设角色：

| 角色 | 工具 |
|---|---|
| General Assistant | fs.read_file, fs.list_dir, fs.run_command, web.search |
| Code Expert | fs.read_file, fs.list_dir, fs.run_command |
| File Explorer | fs.read_file, fs.list_dir |
| System Operator | fs.run_command, fs.read_file, fs.list_dir |
| Web Researcher | web.search, fs.read_file |

每个工具可设置 `auto_run`：
- **自动运行**（`true`）：LLM 调用后直接执行，结果实时持久化
- **手动确认**（`false`）：LLM 调用后暂停，等待用户在页面上确认或拒绝。`fs.run_command` 默认手动。

前端支持**新建角色**：点击角色列表右上角的「+ 新建」按钮，填写名称、系统提示词并选择工具。

## 添加工具

在 `src/tools/<category>/` 下新建文件，实现 `Tool` trait：

```rust
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;
use crate::tools::{Tool, ToolDef};

fn def() -> ToolDef {
    ToolDef {
        name: "fs.my_tool".into(),
        chinese_name: "我的工具".into(),
        description: "工具描述".into(),
        parameters: serde_json::json!({"type":"object","properties":{}}),
        params_html: "".into(),
        result_html: "".into(),
    }
}

pub struct MyTool;

#[async_trait]
impl Tool for MyTool {
    fn def(&self) -> &ToolDef { static DEF: LazyLock<ToolDef> = LazyLock::new(def); &DEF }
    async fn execute(&self, input: Value) -> Result<String, String> { Ok("done".into()) }
}
```

然后在对应 `mod.rs` 的 `register_all(registry: &ToolRegistry)` 里注册，最后在 `tools/mod.rs` 的 `create_registry()` 中调用。

> **注意**：工具内部名用 `.` 分隔（如 `fs.read_file`），转换到 API 名时点号变下划线（`fs_read_file`）。因为命名空间不允许含 `_`，这个转换是单射的，`ToolRegistry` 的反向映射表能唯一还原。注册时会校验名字，非法名会被拒绝而不是静默接受。

## 工具系统

工具（Tool）、ToolDef、ToolRegistry、命名转换、执行链路、参数/结果渲染，以及
工具的三类来源（内置 / 插件 / 软工具）的整体概念与设计，详见
[`doc/工具系统.md`](doc/工具系统.md)。

## 消息选择器 / 上下文视图

会话级上下文裁剪：按「轮」手动选择保留 / 排除 / 压缩 / 简写，存成多份视图并可切换。

## 经验系统

灵感 → 方向 → 目标 → 行动 → 结论 的研究决策闭环，附目标 DAG 图（vue-flow + elkjs），
数据访问全量走 SeaORM。详见 [`doc/经验系统.md`](doc/经验系统.md)。

## 外部插件

外部程序可以把自己注册进本系统，提供**工具**和**状态**供模型使用 —— 插件通过一条
**WebSocket 长连接**接入，连上后在自己的连接上声明能力、接收调用。
系统不需要插件「能被访问到」，所以插件在 NAT 后面、在内网、跑在浏览器里都能工作。
协议是**自定义的**（不是 MCP）。

```bash
# 系统侧：开启插件接入（不设则 /api/plugin-ws 的握手返回 503）
export PLUGIN_REGISTER_TOKEN="$(openssl rand -hex 24)"

# 插件侧：跑一个现成的示例（JS 与 Python 两个 SDK 都已发布）
export AGENT_PLUGIN_TOKEN="刚才那个值"

cd plugin/js && pnpm install && pnpm build
node --experimental-strip-types example/editor-plugin.ts

# 或者 Python：
pip install agent-plugin && python3 plugin/python/examples/plugin-echo/echo_plugin.py
```

注册成功只代表工具进了「可用工具池」，还要在角色面板里勾选它，LLM 才看得见。
状态同理，勾选后每轮自动注入上下文（不进对话历史）。

| 文档 | 内容 |
|---|---|
| [`plugin/README.md`](plugin/README.md) | 插件总览：从哪开始 |
| [`plugin/protocol/plugin-quickstart.md`](plugin/protocol/plugin-quickstart.md) | 5 分钟跑通一个插件 |
| [`plugin/protocol/plugin-protocol-v2.md`](plugin/protocol/plugin-protocol-v2.md) | 完整协议规范（字段、错误语义、沙箱视图契约） |
| [`plugin/protocol/schema/v2/messages.json`](plugin/protocol/schema/v2/messages.json) | 机器可读的 JSON Schema |
| [`plugin/js/README.md`](plugin/js/README.md) | JS/TS SDK 的 API 与设计说明 |
| [`plugin/python/README.md`](plugin/python/README.md) | Python SDK 的 API 与设计说明 |
| [`plugin/tests/smoke_ws.py`](plugin/tests/smoke_ws.py) | 协议回归测试（对着真服务端跑） |

**安全边界**：插件接入是全项目唯一需要鉴权的入口 —— 没有它，任何能访问本端口的
进程都能注册工具，让系统去执行任意代码。插件提供的 HTML
只在 `sandbox="allow-scripts"` 的 iframe 里渲染（**不加 `allow-same-origin`**，
CSP 含 `connect-src 'none'`），绝不进主文档。

## host-tools 客户端发布

`clients/host-tools` 是把文件 / 命令 / 搜索工具跑在**你本机**的命令行客户端
（详见该 crate 的 `src/main.rs` 头注释）。它不随主工程一起启动，需单独编译、部署、运行。

> 下文命令里的 `$INSTALL_DIR` 指你自己选定的部署目录（仅作示例，请按需替换），
> 例如 `~/app/host-tools`。

**关键点**：工具清单是**编译进二进制**的 —— hub 上看到的工具来自客户端进程
连上时上报的那份。所以**改了工具（新增 / 删除 / 改签名）后，必须重新编译并
替换正在跑的二进制、再重启进程**，否则 hub 侧看到的还是旧工具集。

### 发布步骤

核心思路：**先在不停进程的情况下把新二进制拷成 `.new`，再停进程、用 `.new` 覆盖。**
这样拷贝（可能耗时、占 IO）和停机解耦，停机窗口只剩一次 `mv` —— 停机时
间最短，而且不会因为「以为停了其实没停」而在 `cp` 上卡住。

```bash
# 1. 编译（在仓库根目录）
cargo build --manifest-path clients/host-tools/Cargo.toml
#    产出：target/debug/host-tools   （发布用 --release，产出 target/release/host-tools）

# 2. 拷成 .new 中转（**不停进程**也能做；覆盖 .new 不影响正在跑的旧二进制）
cp target/debug/host-tools $INSTALL_DIR/host-tools.new

# 3.（可选）先校验 .new 里确实带上了新工具，别等覆盖完才发现拷错文件
grep -c "move_lines" $INSTALL_DIR/host-tools.new   # 期望非 0

# 4. 停掉正在运行的客户端
pkill -f '$INSTALL_DIR/host-tools'
#    或手动在跑着它的那个终端按 Ctrl-C

# 5. 用 .new 覆盖（进程已停，这一步不会遇到“文本文件忙”）
cp $INSTALL_DIR/host-tools.new $INSTALL_DIR/host-tools
#    想留个回滚点就先备份旧的：
#    cp $INSTALL_DIR/host-tools $INSTALL_DIR/host-tools.bak-$(date +%Y%m%d)

# 6. 重新启动（用原来的命令 / 原来的 token，见 README「外部插件」）
$INSTALL_DIR/host-tools --token <PLUGIN_REGISTER_TOKEN>
```

> **为什么先拷 `.new` 而不是直接覆盖。** 正在运行的进程会占住二进制文件，
> 直接 `cp` 覆盖会报 `文本文件忙 / Text file busy`。拷到 `.new` 是另写一个新
> 文件，不碰被占用的旧文件，所以**停机前就能完成**。真正需要停机的只剩
> 「把 `.new` 改名 / 覆盖成正式名字」那一下。

### 验证工具已更新

```bash
# 二进制的最后修改时间应是刚覆盖的时间
ls -la $INSTALL_DIR/host-tools

# 直接确认字符串在不在（例如新加的工具名）
grep -c "move_lines" $INSTALL_DIR/host-tools   # 期望非 0

# 更可靠：重启客户端后看它的启动日志里列出的工具，或在 hub 前端工具面板里确认
```

## 许可证

本项目采用 [MIT License](LICENSE) 开源。

Copyright (c) 2025 张晨阳 Sunny Zhang

## 贡献

欢迎提交 Issue 和 Pull Request。请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。
