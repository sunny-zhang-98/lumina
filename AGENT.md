# AGENT.md

> 给**任何 AI 编码代理**（Claude Code、Cursor、Copilot、Codex、Gemini CLI…）看的入口文件。
> 人类请先读 [README.zh.md](README.zh.md) / [CONTRIBUTING.md](CONTRIBUTING.md)。
> 本文只放「必须知道」的内容，细节都在链接里 —— 不要凭本文猜，动手前先点开对应文档。

## 1. 这是什么

Lumina 是一个以人为核心的 Agent 框架。核心概念：

- **SOP**：场景化的作业规程流，六种节点（用户对话 / 场景 / 模式切换 / 指令 / 工具 / 清理）。**场景切换由人类决定，不由 AI 决策。**
- **模式（Mode）**：一组工具 + 一套放行策略。决定当前场景里 AI 能做什么。
- **插件（Plugin）**：反 MCP 的工具协议，工具提供端通过 WebSocket 长连接主动注册到 Lumina。
- **Lua 工具宏**：把重复的标准动作沉淀成脚本。
- **经验系统**：资本 / 灵感 / 目标 / 结论，目标是有向无环图。

技术栈：Rust（Axum 0.8 + SeaORM/SQLite）后端，Vue 3 + TS + Vite 前端。

## 2. 快速上手

```bash
cargo run                                 # 后端，自动 migration + seed
cd frontend && pnpm install && pnpm dev   # 前端 dev server
```

- Rust edition 2024，Node.js 20+
- 数据库固定 SQLite，首次启动自动建库
- 后端**无热重载**，改 `src/**` 或 `Cargo.toml` 必须重启 `cargo run`
- **不要读取或修改 `.env` / `.env.*`**，也不要把它写进文档、日志、提交

### 端口

| 用途 | 端口 |
|---|---|
| 开发 | 2666 |
| 正式 | 2663 |

### 数据目录

模型配置、数据库等运行时数据都在**数据目录**下，解析顺序（`src/config.rs::data_dir`）：

1. `LUMINA_DATA_DIR` 环境变量（便携部署 / 容器 / 测试）
2. 系统数据目录：Linux `~/.local/share/lumina`、macOS `~/Library/Application Support/lumina`、Windows `%APPDATA%\lumina`
3. 都拿不到 → 退回当前目录并打警告

> `~/.lumina/sops/` 是 **SOP 目录**，与数据目录不是一回事，别混。

### providers.yaml

- 位置：`<数据目录>/providers.yaml`
- 首次启动时用内置模板 `assets/providers.default.yaml` 自动生成，**不需要手动创建**
- 解析失败会备份原文件再重建，不会静默丢弃
- 日常改配置走界面（设置页），不要手改文件
- `api_key` 写 `${VAR_NAME}` 占位，运行时从**进程环境变量**展开；变量不存在则原样保留占位符，请求会失败
- 落盘保留占位符，不把 key 固化成明文
- 仓库根目录的 `providers.yaml` 不参与加载（真实配置在数据目录）

## 3. 目录地图

```
src/
├── main.rs           路由表 + AppState + 启动顺序（有强依赖，见 §6.3）
├── config.rs         模型 provider 配置
├── db.rs             连接池 + migration
├── models/           数据模型
├── repositories/     SeaORM CRUD —— 唯一 SQL 出口
├── migration/        SeaORM 迁移
├── agent/            agent loop、流解析、hub
├── tools/            内置工具：exp/ default/ policy/ luatool/ web/
├── plugins/          外部插件协议与连接（WebSocket）
├── sop/              SOP 加载 / 校验 / 写入 / 文件监听
├── flow/             流程引擎（跑 SOP 的节点）
├── api/              HTTP + WebSocket handler，按域拆文件
└── experience_*.rs   经验系统接口
```

**职责边界（越界改动基本都会出事）**

- `api/` 只做「解析请求 → 调下层 → 组装响应」，业务逻辑不许写在这里
- `repositories/` 是唯一 SQL 出口，`tools/` `agent/` `api/` 都通过它读写库
- `sop/` 管文件，`flow/` 管运行；流程引擎读 SOP 得到节点，不直接读 yaml
- `AppState` 是唯一全局共享点，加字段前先想清楚生命周期

## 4. 硬约定（违反即打回）

| 约定 | 原因 |
|---|---|
| **只用 SeaORM，禁止新增 sqlx** | 存量 sqlx 是历史遗留，只许迁走不许照抄 |
| **绝对禁止删库重建** | `data/lumina.db` 是真实数据，删了不可恢复 |
| **改表结构只写增量迁移** | 加列 `ADD COLUMN`、改列名 `RENAME COLUMN`；必须重建表时先 `PRAGMA foreign_keys=OFF` 且放在事务外 |
| **DB 是唯一状态源**（审批 / ���话） | 刷新、重启后从库恢复，没有内存 channel |
| **`~/.lumina/sops/` 是共享目录** | 外部编辑器随时能改，不做跨进程独占锁；冲突靠指纹 |
| **消息体走 POST body** | `EventSource` 只能 GET，长消息塞 URL 会 431/414 |
| **落盘 map 用 `IndexMap`** | `HashMap` 序列化顺序随机，会打乱用户排的顺序 |
| **工具名 `.` ↔ API 名 `_`** | 单射可逆，Registry 靠它还原。如 `fs.read_file` ↔ `fs_read_file` |
| **有 WebSocket 就禁止轮询** | 这是**全局约定，对所有功能都生效**：凡是后端已有 WebSocket 广播的状态变化，前端一律监听事件，不许写 `setInterval` / `setTimeout` 循环反复拉接口 |
| **不要重复造轮子** | 动手写任何「通用能力」（glob、解析器、日期、HTTP、校验…）之前，**先上网搜一下最新、最活跃的现成库**（crates.io / npm / GitHub，看下载量、最近提交、维护状态），能用就用、别手写。搜过还是不行才自己写，并在函数注释里写清为什么不引库、边界语义是什么 |

## 5. 常见任务怎么做

### 5.1 新增内置工具

1. 在 `src/tools/<分类>/` 建文件，实现 `Tool` trait
2. 在该分类 `mod.rs` 的 `register_all(registry)` 里注册
3. 在 `src/tools/mod.rs` 的 `create_registry()` 里调用那个 `register_all`
4. 名字用 `.` 分隔并带分类前缀，注册时会校验，非法名直接拒

> 「内置」= 编译进二进制，跑在**服务端**。要跑在用户本机请写插件。

### 5.2 新增 HTTP 接口

1. `src/api/<域>.rs` 写 handler，返回 `Result<Json<T>, (StatusCode, String)>`
2. `src/main.rs` 路由表加 `.route("/api/…", get(handler))`
3. 需要新数据？先在 `repositories/<域>.rs` 加函数，**别在 handler 里拼 SeaORM**

### 5.3 新增外部插件

见 [plugin/README.md](plugin/README.md)，JS / Python SDK 与示例都在 `plugin/` 下。

### 5.4 改 SOP

内置 SOP 在 `sop/builtin/*.yaml`，用 `include_str!` 编进二进制，但 `ensure_seeded` **只补缺不覆盖** —— 改完必须：

```bash
rm -rf ~/.lumina/sops/<name>
cargo run
```

### 5.5 改代码前先查管理者清单

`doc/managers/*.yaml` 每个文件 = 一个功能域的管理者。改任何代码前先找对应清单：

- 清单把文件分四区：`core`（核心逻辑，人管，必须精简，别乱动）/ `storage` / `api` / `frontend`
- `rules.boundary / design / coupling` 写了这块的边界、设计决定、耦合关系，先读
- 统计行数：`bash scripts/manager-lines.sh <域>`（如 `sop`）
- 新增功能域 = 新建一个 yml，格式见 [doc/managers/README.md](doc/managers/README.md)

## 6. 容易踩的坑

### 6.1 改了 `sop/builtin/*.yaml` 不生效

见 §5.4。目录已存在就不会重写。

### 6.2 前端改了不刷新

- 确认 `frontend/src` 在 Vite 监听范围内（`vite.config.ts`）
- WebSocket 断了？控制台会有 `[ws] 看门狗超时`。后端 45 秒无帧断开，前端 20 秒 ping 一次
- 只读接口（`GET /api/sops/*`）每次现扫盘，与内存索引可能短暂不一致 —— 这是设计

### 6.3 启动顺序不能乱

`src/main.rs` 里这几步有依赖，调顺序会**静默出错**：

```
db::connect → run_migrations
  → ensure_seeded（内置 SOP 铺盘）
  → SopRegistry::load_from（扫盘进内存）
  → AppState 建好
  → sop::watch::spawn（文件监听）
```

监听必须**最后**起：`ensure_seeded` 会写文件，监听先起会收到一堆自己造成的写事件。

## 7. 提交前自检

```bash
cargo build                                 # 后端编译
cargo test                                  # 后端单测
cd frontend && pnpm type-check && pnpm test # 前端类型 + 单测
```

三条全绿再提交。**改了行为必须同步文档**，尤其是 `ARCHITECTURE.md` 和 [doc/开发指南.md](doc/开发指南.md)。

## 8. 文档地图

| 想了解 | 去哪 |
|---|---|
| 整体架构、API、数据约定 | [ARCHITECTURE.md](ARCHITECTURE.md) |
| 开发流程、分层、自检 | [doc/开发指南.md](doc/开发指南.md) |
| 工具 / Registry / 命名 / 渲染 | [ARCHITECTURE.md](ARCHITECTURE.md) 工具系统一节 |
| SOP 文件格式与热加载 | [doc/design/SOP.md](doc/design/SOP.md) |
| 策略包 | [doc/design/policy-packs.md](doc/design/policy-packs.md) |
| 外部插件协议 | [plugin/README.md](plugin/README.md) |
| 管理者清单（按域管文件、四区分级、统计行数） | [doc/managers/README.md](doc/managers/README.md) |
| 规范（前端） | [doc/standards/README.md](doc/standards/README.md) |
| 怎么提 PR | [CONTRIBUTING.md](CONTRIBUTING.md) |

## 9. 给 AI 代理的额外提醒

- **不要自作主张切换场景 / 改 SOP 结构**。这个项目的设计前提是「人类决策场景」，AI 只在当前场景里干活。
- **不要为了跑通而删数据、删迁移、注释掉校验**。宁可停下来问。
- **不确定就先读文档**，本文与 `ARCHITECTURE.md` 冲突时以 `ARCHITECTURE.md` 为准。
- 改动尽量小步，一次一个可验证的变更。
