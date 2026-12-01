# SOP（Standard Operating Procedure / 作业规程）开发方案

> 状态：**方案待评审**，未开工。
> **存储形态：纯文件。** SOP 的全部定义存在文件里，DB 只存「会话状态」。
> **同期一并做：把 `fs.*` 文件工具从插件搬回内置**（§13）。

---

## 1. 一句话

**文件是 SOP 的定义源，DB 只存跑过的痕迹；能力沉在进程内，不再靠外部插件。**

用大白话说：以前「一条流长什么样」（有几个节点、怎么连、提示词写什么）存在数据库里；现在改成存成一个文件夹里的 `sop.yaml`，可以像普通文件一样拷走、改、版本管理。数据库只留“谁跑到哪了”这种运行时痕迹。

| 存哪 | 存什么 |
|---|---|
| **文件** | 节点、连线、提示词、放行策略、脚本、起点、工具白名单 |
| **DB** | `sessions` / `messages` / `flow_frames` / `roles`（只剩身份壳） |
| **删掉** | `flow_steps` / `flow_connects` / `work_modes` |

`lua_tools` **保留**——那是用户临时建的工具，不归 SOP 管。SOP 带的脚本另走一套注册（§4.4）。

---

## 2. 关键决策

### D1. 节点 / 模式 / 角色的 id 在文件里就是 UUID

`sop.yaml` 里 `node.id`、`modes` 的 key、`entry`、`next[].target` 全部是 UUID。

**`sop.yaml` 是程序产物，不作为手写入口。** 人改 SOP 一律走 UI，节点 UUID 由 UI 新建节点时分配。

**收益**：`flow_frames.step_id`、`roles.start_step_id`、`sessions.mode_id` 本来就吃 `uuid`，直接对得上，表结构一项不改。

**代价**：文件内容不可手工维护；diff 可读性差（全是 UUID）。

### D2. 乐观模式：找不到就回开头，不报错

会话不钉版本。每次都按**当前文件**解析，节点 id 找得到就接着跑，找不到就回落。规则见 §6。

### D3. 本系统独占 SOP 目录

进程启动时在 SOP 根目录写 `.lumina.lock`（含 pid + 启动时间）：

- 已存在且 pid 还活着 → **拒绝启动**，提示目录被占用
- 已存在但 pid 已死 → 视为残留，覆盖
- 运行期间对外部修改无感知，改完调 `POST /api/sops/reload`

保证「同一时刻只有一个写者」，很多问题从根上就没了。

### D4. 界面编辑 = 写文件，原子替换

前端画布的增删改**保留**，落地从写 DB 改成重写 `sop.yaml`：

```
取写锁 → 校验外部改动 → 改内存 spec → 全量重验 → 写 .tmp → fsync → rename
```

### D5. 提示词沿用现有装配，不改功能

**本方案不定义新的提示词分层，也不改装配代码。** 现有机制已固定，SOP 只做数据源替换。

现有装配（`src/agent/loop.rs`，每轮 LLM 调用前现取）：

```
system_blocks[0] = role_config.system_prompt   // 静态，来自 roles.system_prompt
system_blocks[1] = injector.collect(...)       // 动态环境状态，恒在最后
```

`SystemBlock`（`src/models/agent_types.rs`）注释已说明：静态块在前、状态块在后，是为将来开 prompt caching 时只需在静态块尾部打标记。**这是已有实现，本方案不动。**

SOP 唯一要做的：`sop.yaml` 的 `prompt.layout` 提供原先 `roles.system_prompt` 的那段文本，送进现有的第一个 `SystemBlock`。动态状态块仍由 `injector.collect` 产出，与 SOP 无关。

字段映射：`roles.system_prompt` → `sop.yaml` 的 `prompt.layout`（单段文本，原样搬运）。

不变量：**不改动任何提示词装配、渲染、拼接代码**。若将来需要节点级提示词或模板渲染，那是独立的功能变更，不在本次数据迁移范围内。

### D6. 脚本工具支持 Lua

工具内部名受「只能一个点」约束（`fs.read_file` → API 名 `fs_read_file`，段内不许 `_`）。
所以 SOP 脚本的工具名不能带 `_`，注册时直接用脚本名，**不进 `lua_tools` 表**，直接从注册表挂到 `ToolRegistry`。

一次对话只绑定一个 SOP，所以工具名不需要跨 SOP 防撞，只要求本 SOP 内唯一。

### D7. `fs.*` 内置，不再依赖插件进程

个人用户场景下，hub 和工具跑在同一台机器，「下沉到客户端」当初的唯一实质理由（工具跑在另一台机器）已不存在。
详见 §13。

### D8. 外部脚本包成工具，不靠模型拼命令行

脚本（Python / Node / shell / 可执行文件）在 `sop.yaml` 里声明成带 JSON Schema 的工具（§4.5），
而不是让模型自己拼 `bash python3 scripts/x.py`。理由：拼命令行等于参数无校验、直接走 shell，是命令注入面。
代价：这是 Agent Skills 标准之外的扩展，跨框架不可移植。

### D9. 两级目录，应用级同名覆盖全局

SOP 分全局层与应用层（§3.1），同名时**应用级整目录覆盖全局**，不合并、不报错、不并列（§3.2）。
注意这与 Agent Skills 主流实现不一致（Claude Code 是全局盖项目），是**本项目自己的规则**，不要拿标准去套。

---

## 3. 目录与文件

### 3.1 两级目录

SOP 照 Agent Skills （agentskills.io）的两级约定，分**全局**和**应用级**：

| 级别 | 路径 | 作用域 |
|---|---|---|
| 全局 | `<SOP_ROOT_GLOBAL>/<sop-name>/` | 所有应用共享 |
| 应用级 | `<APP_ROOT>/.sops/<sop-name>/` | 仅该应用目录下的对话可见 |

`<APP_ROOT>` 就是对话时候选的那个应用目录。**对话时只能选一个应用目录**，全局那层始终可见。

### 3.2 同名规则：应用级覆盖全局

**同名（目录名相同）时，应用级整目录覆盖全局，不合并、不报错、不并列。**

- 覆盖粒度是**目录级全有全无**：应用级里有一个 `onboarding/`，全局的 `onboarding/` 就整个不加载，
  应用级目录里没写的 `prompts/` / `scripts/` 文件**不继承**全局版本。
- 理由：SOP 是图，节点间有引用关系。目录级混合会让「这个节点到底来自哪份文件」无法回答，
  日志和 `flow_frames` 也没法归因。
- 加载期在日志里记一条 `sop \`onboarding\` shadowed global` ，方便排查「改了全局为什么不生效」。

与 Agent Skills 的差异（必须知道）：标准里 Claude Code 是**全局盖项目**，
Copilot 是两个都列出来，嵌套场景用前缀限定名。**三者都不是这里的规则**，不要拿标准去套实现。

### 3.3 目录结构

一句话看懂：一个 SOP 就是一个文件夹，文件夹里必须有一个 `sop.yaml`（说明文件），其他子文件夹都是可选的“配件”。

```
<root>/
├── .lumina.lock              # 独占锁（全局层写，应用层不写）
└── onboarding/
    ├── sop.yaml              # 核心文件：唯一入口
    ├── prompts/
    │   └── layout.md
    ├── scripts/
    │   └── fetch_price.lua
    └── assets/
```

**一个 SOP 一个目录，`sop.yaml` 是唯一入口和核心文件。** 目录名 = `sop.name`。
其余子目录 (`prompts/` / `scripts/` / `assets/`) 全部可选，由 `sop.yaml` 按名字引用。
脚本路径一律相对这个目录，不许跳到目录外面。

### sop.yaml

```yaml
apiVersion: 1
kind: Sop
name: onboarding
version: 0.3.0
title: 新手引导
description: 面向新注册用户的引导流程

prompt:
  # 提示词就写在这一项里，原样当作角色的系统提示词。
  # 不支持模板变量——内容直接使用，不做渲染。
  layout: |
    你是「新手引导」的作业助手。
    跟用户说话请简洁、直接，先确认来意再给建议。

tools:
  # 允许模型用哪些工具；auto_run 表示“要不要用户点头才执行”。
  fs.read_file: { auto_run: true }      # 读文件：直接放行
  fs.write_file: { auto_run: false }    # 写文件：每次要用户确认

modes:
  # 放行策略（工作模式）：哪些工具能用、哪些禁用。
  # key 是模式 id；trust_level 数值越低越保守。
  7c1f3a90-2b4d-5e6f-8a90-1234567890ab:
    name: strict
    trust_level: 0
    allow: [fs.read_file]
    deny: [shell.exec]
  8d2e4b01-3c5e-6f70-9b01-2345678901bc:
    name: loose
    trust_level: 2
    allow: ["*"]

scripts:
  # 把脚本登记成工具。两种写法，只能用一种。
  # 形态一：内联 Lua（原有）——代码直接写在本文件里
  fetch_price:
    description: 输入 sku 返回当前价格
    parameters:
      type: object
      properties: { sku: { type: string } }
      required: [sku]
    body: |
      function run(input)
        return tool["fs.read_file"]({ path = "prices/" .. input.sku .. ".json" })
      end

  # 形态二：外部脚本（新增，见 §4.5）
  render_chart:
    description: 从 CSV 文件渲染图表。当用户提供 CSV 且要求出图时使用。
    run: scripts/render_chart.py
    runtime: python3
    timeout_ms: 30000
    needs_approval: true
    parameters:
      type: object
      properties:
        csv_path: { type: string, description: CSV 文件路径 }
        chart_type: { type: string, enum: [bar, line], default: bar }
      required: [csv_path]

entry: 3a1b2c3d-0001-4000-8000-000000000000   # 从哪个节点开始（起点）

nodes:
  # 节点列表。每个节点是一个步骤，next 指向下一个。
  - id: 3a1b2c3d-0001-4000-8000-000000000000
    type: user_talk            # 节点类型：user_talk = 停下来等用户说话
    title: 询问身份
    config:
      content: 你是新用户吗？   # 这个节点要发给用户/模型的内容
    next:                      # 下一步去哪；label 是给用户选的按钮文字
      - { target: 3a1b2c3d-0002-4000-8000-000000000000, label: 新用户 }
      - { target: 3a1b2c3d-0003-4000-8000-000000000000, label: 老用户 }

  - id: 3a1b2c3d-0002-4000-8000-000000000000
    type: send_command         # 节点类型：send_command = 自动发一条指令给模型，不停下来等用户
    title: 发欢迎语
    mode: 7c1f3a90-2b4d-5e6f-8a90-1234567890ab   # 用哪个放行策略
    config:
      content: 欢迎加入！先告诉我你想做什么。   # 发给模型的内容
      thinking: true
      max_loops: 6
    next: [3a1b2c3d-0004-4000-8000-000000000000]

  - id: 3a1b2c3d-0004-4000-8000-000000000000
    type: switch_mode          # 节点类型：switch_mode = 只换工具放行策略，不碰提示词、不碰工具集
    title: 切宽松模式
    config:
      mode: 8d2e4b01-3c5e-6f70-9b01-2345678901bc   # 换成哪个模式
    next: [3a1b2c3d-0005-4000-8000-000000000000]

  - id: 3a1b2c3d-0005-4000-8000-000000000000
    type: user_talk
    title: 结束
    config: { prompt: 还有什么可以帮你？ }
    next: []
```

### tool_call：直接调工具

按流程规定**机械地跑一次工具**，然后继续往下走。

```yaml
  - id: 3a1b2c3d-0006-4000-8000-000000000000
    type: tool_call
    title: 读配置文件
    config:
      tool: fs.read_file            # 必填，内部名（带点）
      params: { path: conf/a.json } # 可选，固定参数；不写 = 空对象
    next: [3a1b2c3d-0007-4000-8000-000000000000]
```

- **不启动 LLM 循环**。与 `send_command` 的分水岭：那个要跑一整轮（LLM + 工具 + token），
  这个只是「到点了，去把这个工具执行掉」—— 确定性、可预期、不花钱。
- **参数写死**，不做模板渲染，不引用上游输出。
- **不问审批、不过工作模式**。审批的意义是「拦住模型临时生成的那一下」，这里没有模型参与；
  节点能跑什么工具，在 `sop.yaml` 里写死并审查过了。
- 结果落**成对的两条消息**：`assistant` 带 `tool_use`（`input` 就是节点里写死的参数）、
  `user` 带 `tool_result`。必须成对 —— API 要求 `tool_result` 一定有对应的 `tool_use`，
  只写后者会留下悬空引用，历史一带进上下文就被拒。前端照常渲染，模型也看得到这次调用。
  工具报错也落库，然后节点失败、流程停下并广播错误 —— 不静默跳过（静默跳过会让人看到
  「流程莫名其妙继续走了」，比停下报错难查得多）。
- 工具是否存在**不在加载期校验**：SOP 是磁盘文件、可离线编辑，而工具集合运行期才齐
  （`fs.*` / `web.*` 要 host 客户端连上才出现）。加载期拦「没注册过」会把好文件判坏。

### 校验清单

一句话看懂：这部分就是“开工前先体检”，一次把所有毛病都查出来告诉你，而不是查到一个就停。

加载/写入时全部跑一遍，错误**一次报完**：

| 检查 | 失败时的提示 |
|---|---|
| `name` 与目录名一致 | 目录名与 name 不符 |
| node `id` 非空且目录内唯一 | 重复 id: X |
| `type` ∈ {`send_command`,`switch_mode`,`user_talk`,`prune`,`tool_call`} | 未知节点类型 |
| `entry` 存在 | 起点不存在 |
| `next[].target` 存在（下一步指向的节点要真存在） | 连线指向不存在的节点 |
| `jump_to` 存在且属本 SOP（跳转目标要在本 SOP 里） | jump_to 指向不存在 |
| `mode` 引用存在于 `modes`（用到的模式要真定义过） | 未定义的模式 |
| `send_command.config.content` 非空（自动发指令的节点得真有一条指令） | 指令节点缺 content |
| **无环**（顺着连线走不能绕回自己；`user_talk` 节点除外） | 环: a → b → a |
| `tool_call.config.tool` 非空且带点（内部名形态） | 缺 tool / 工具名不合法 |
| `tool_call.config.params` 是对象（或省略） | params 必须是对象 |
| 提示词没填（空着） | 提示词为空 |
| 同一个脚本既给了内联代码又给了外部文件 | 内联和外部文件只能选一个 |
| 工具名在 `ToolRegistry` 里存在 | 未注册的工具: X |
| `scripts` 名字在本 SOP 内唯一 | SOP 内脚本重名: X |
| `scripts.*` 的 `body` 与 `run` 不同时存在 | `body` 与 `run` 只能二选一 |
| `scripts.*.run` 路径存在且不越出目录 | 脚本路径逃逸: X |
| `scripts.*.parameters` 是合法 JSON Schema | 参数 schema 无效: X |
| `scripts.*` 的 `runtime` 若指定，必须在白名单内 | 不支持的 runtime: X |

---

## 4. 内存注册表

一句话看懂：文件读进来后存在内存里（叫“注册表”），跑流程时只看内存，不每次都去读磁盘，快且稳。

文件式的心脏。**所有读路径只碰内存，不碰磁盘。**

```rust
pub struct SopRegistry {
    inner: RwLock<HashMap<String, Arc<LoadedSop>>>,
    root: PathBuf,
}

pub struct LoadedSop {
    pub spec:  SopSpec,
    pub hash:  String,                      // 规范化 JSON 的 sha256
    pub root:  PathBuf,
    pub nodes: HashMap<Uuid, StepNode>,     // 节点 id → 节点
    pub modes: HashMap<Uuid, ModeDef>,
    pub entry: Uuid,
}
```

| 方法 | 用途 |
|---|---|
| `reload_all()` | 启动时扫目录 |
| `get(sop)` / `get_by_step(id)` / `get_by_mode(id)` | 读 |
| `insert_or_replace(sop)` | 写成功后重建 |
| `remove(sop)` | 目录被删 |

`hash` 的用处：判断 reload 要不要重建、写回时检测外部改动（写锁内重算，不一致就拒绝写）。

### 4.4 脚本工具注册

一句话看懂：SOP 里声明的脚本，加载成功后会被“包装成一个工具”放进工具库，模型就像调普通工具一样调它。

SOP 加载成功后，把 `scripts` 逐个包成 `SopScriptTool` 挂进 `ToolRegistry`，名字就是脚本名。
重载时先摘旧名再挂新名。**与 `lua_tools` 完全不相交。**

**不需要全局唯一**：一次对话只绑定一个 SOP，不存在两个 SOP 的工具同时在库里的情况。所以校验只需要「本 SOP 内脚本名不重复」。

### 4.5 外部脚本包成工具

原方案只支持内联 Lua。但真实 SOP 里的脚本大量是 Python / shell / 可执行文件。
若不包一层工具定义，模型只能自己拼 `bash python3 scripts/x.py ...`——参数无 schema、无校验、直接走 shell，不安全。

**目标：脚本变成 `Tool` trait 的一个实现，模型看到的是结构化 schema，不再自己拼命令行。**

#### 4.5.1 声明字段

一句话看懂：这一节就是“把一个脚本介绍给模型”要填的表格——它叫什么、干什么、要什么参数。

| 字段 | 必填 | 说明 |
|---|---|---|
| `description` | 是 | 白话描述这个工具干什么、什么时候用。这段文字会直接给模型看，它靠这段决定调不调 |
| `parameters` | 是 | 参数的格式约定（JSON Schema）：每个参数叫什么、什么类型、必不必须。模型按这个格式交参数 |
| `run` | 是 | 脚本文件在哪，相对 SOP 目录，不许跳到目录外面 |
| `runtime` | 否 | `python3` / `node` / `bash` / `binary`（默认 `binary`，直接 exec） |
| `timeout_ms` | 否 | 默认 30000，硬上限 120000 |
| `needs_approval` | 否 | 默认 `true`；`false` 则默认 `auto_run: true` |

注册名就是脚本名本身。`body` 与 `run` **只能二选一**，同时出现则校验报错。

#### 4.5.2 调用链（六步，顺序不能变）

一句话看懂：模型给的参数先**检查**，再像个信封一样塞给脚本；脚本跑完把结果塞回来。

```
1. 参数过 JSON Schema 校验      ← 按声明好的规则检查参数格式对不对
   └─ 失败 → 直接回 tool_result 报错，不启动进程   ← 不合格就不跑脚本
2. 把参数序列化成 JSON ，写入子进程 stdin   ← 参数当数据传，不是拼命令行
3. std::process::Command 起进程，cwd = SOP 目录，env 白名单   ← 启动脚本，只给必要环境变量
4. 超时 kill，抓 stdout / stderr / exit_code   ← 跑太久就硬停，收下它的输出和结束码
5. 解析 stdout 为约定格式（失败则降级为纯文本）
6. 组装 tool_result
```

#### 4.5.3 安全约束（硬性不变量）

一句话看懂：模型给的参数可能是**恶意输入**，所以一律当“数据”传，不能当“命令”拼。

1. **参数绝不拼 shell 字符串。**走 stdin JSON 或严格转义的 argv，**禁用 `sh -c`**。理由：模型给的
   `csv_path` 可能是 `a.csv; rm -rf /`。
   （白话：不能把参数拼成一行命令交给shell——那样参数里的分号、括号会被当成命令执行。要么把参数当数据从管道录进脚本，要么逐个转义。）
2. **`run` 路径必须做 canonicalize 后确认在 SOP 目录内**，不信任任何符号链接。
3. **子进程 env 只传白名单**（`PATH` / `LANG` / `HOME` 等），不透传 hub 的密钥。
4. **输出截断**与现有工具同一口径（超 64KB 截断并标记）。
5. **审批复用现有 `preview()` + `auto_run`**，不另造一套。`needs_approval: true` 时走 `preview()` → 用户确认 → `invoke()`。

#### 4.5.4 脚本返回值约定

一句话看懂：约定脚本用**一行 JSON**把结果报回来，好让程序能稳定地读。

脚本 stdout（标准输出，也就是脚本打印到屏幕的普通内容）应输出一条 JSON：

```json
{"ok": true, "content": "...", "preview": {"type": "diff", "text": "..."}}
```

失败：`{"ok": false, "error": "..."}`。

**解析失败不报错**，降级为 `content = stdout + stderr` 并附 `exit_code`——不能因为脚本不守约定就整个失败。

#### 4.5.5 依赖探测（加载期，不是调用期）

`runtime` 指定的解释器在**加载期**探测。缺失则：

- **不注册**这个工具
- 记一条警告 `sop \`X\`: runtime \`python3\` not found, tool \`X.render_chart\` disabled`
- **不阻断**整个 SOP 加载（其他节点还能跑）

理由：调用时才报错会让模型在跑到一半时无路可走，而且模型不知道是环境问题。

#### 4.5.6 与 Agent Skills 标准的关系

标准里 `scripts/` 就是裸文件，没有「声明成工具」这层。所以这是**标准之上的扩展**：

- 兼容：不写 `run` 的 SOP 照旧（内联 Lua 或纯提示词）
- 不可移植：别家框架不认这个字段。若在意可移植性，可改成 `sop.yaml` 只写 `scripts: [scripts.yaml]`
  引用独立文件，别家忽略它就退化成标准行为。

---

## 5. 流程引擎改动

一句话看懂：驱动流程的那套代码不动，只把它“去哪里拿流程图”从数据库改成从文件里拿。

**`flow/mod.rs` 的结构一行都不变，只是把 4 个 DB 调用换成注册表调用。**

| 原来从哪拿 | 改为从哪拿 |
|---|---|
| `StepRepository::find_by_id(db, id)`（数据库查节点） | `sops.node(id)`（从文件里查节点） |
| `ConnectRepository::downstream(db, id)`（数据库查下一步） | `node.next`（节点里写的下一步） |
| `role_flow::start_step_id(db, role_id)`（数据库查起点） | `sops.get(sop_name).entry`（文件里写的起点） |
| `FrameRepository::*`（跑到哪了） | **不变**（仍然存 DB） |

`FlowCtx` 加一个字段：

```rust
pub struct FlowCtx {
    pub db: DatabaseConnection,
    pub sops: Arc<SopRegistry>,        // 新增
    pub runner: Arc<dyn RunRunner>,
    pub flow_state_tx: ...,
}
```

执行器改动：

| 执行器 | 改动 |
|---|---|
| `SendCommandExecutor` | 把 `config.system_prompt` 填进 `SendCommandConfig.system_prompt`；文本原样传递，不渲染、不拼接 |
| `SwitchModeExecutor` | 不变（`config.mode_id` 加载时已解析成 UUID） |
| `UserTalkExecutor` | 不变（`config.jump_to` 同样已解析） |

`agent/turn.rs` 的 `TurnRequest` 加一个字段：

```rust
/// 本次这一轮覆盖 system prompt。`None` = 用角色的 `system_prompt`。
pub system_prompt: Option<String>,
```

`agent/loop.rs` 注入点（**只改数据来源，不改装配结构**）：

```rust
let prompt = override_prompt.unwrap_or(role_config.system_prompt);
system_blocks.push(SystemBlock::text(prompt));   // 仍是第一个（静态）块
```

动态状态块（`injector.collect`）照旧跟在后面，顺序不变。

---

## 6. 乐观回落规则

一句话看懂：“乐观”是指**不报错**：如果原来跑的节点在新文件里没了（比如刚删了一个节点），不弹错，直接回到开头重跑。

**核心：每次进 `drive` 都按当前文件解析，不比对版本、不报错。**

| 情况 | 行为 |
|---|---|
| `frame.step_id` 在新版存在 | 从该节点继续 |
| `frame.step_id` 在新版不存在 | 回落到 `entry`，`flow_frames` 记一条 `{ "reset_from": "<旧id>" }` |
| `payload.finished == true` | 回落 `entry`（现有行为） |
| 整个 SOP 目录被删 | 会话标 `sop_missing`，`/api/flows/state` 返回空对象，不报错 |
| 节点从 `user_talk` 变成 `send_command` | 按新版类型执行 |
| 引用的 mode 被删 | 回落到 `tools` 的默认策略 |
| 节点 `next` 被清空 | 当 `Finished` 处理 |

`reset_from` 必须写进 payload——否则用户只会看到「莫名其妙回到开头」，没法排查。

---

## 7. 写文件路径与锁

一句话看懂：在界面上改 SOP，实际上是**重写那个 `sop.yaml` 文件**；为了不让两个操作同时写坏文件，写入时上锁。

### 7.1 锁

| 锁 | 粒度 | 保护什么 |
|---|---|---|
| `.lumina.lock` 文件 | 进程级 | 目录被两个 Lumina 同时打开 |
| `SopRegistry.inner: RwLock` | 进程内 | 读多写少，写时阻塞全局读 |
| per-SOP `Mutex` | 单个 SOP | 两次并发编辑同一份 |

### 7.2 写入流程

```
1. 取 per-SOP Mutex
2. 重算文件 hash，与 registry 里的比
   → 不一致：返回 409「文件已被外部修改，请先 reload」
3. 在内存 spec 上应用修改
4. 全量重跑校验（§3 清单）
5. serde_yaml 序列化
6. 写 sop.yaml.tmp → fsync → rename(sop.yaml)
7. 重建 LoadedSop，替换 registry
8. 重挂脚本工具
```

第 2 步不能省：它是「系统独占目录」和「用户偶尔手动 git pull」之间的唯一安全网。

### 7.3 回退

写失败（序列化错、磁盘满）时 registry 不动，接口返回错误。**内存与磁盘不能二次不一致。**

---

## 8. 表结构变更

一句话看懂：以前存“流程长什么样”的几张表要删掉（因为改成存文件了）；`roles` 表保留但只留身份信息。

### 删

| 表 | 处理 |
|---|---|
| `flow_steps` | drop |
| `flow_connects` | drop |
| `work_modes` | drop（模式改从 SOP 文件读） |

### 瘦身 `roles`

保留表名（`flow_frames.role_id`、`messages.role_id` 都外键指它），但列减到：

```
roles
├── id          uuid   pk       -- 由 SOP 导入/创建时分配
├── sop_name    text   not null unique
└── created_at  timestamp not null
```

删掉：`system_prompt` / `tools` / `default_model_id` / `default_mode_id` / `state_selection` / `meta_tools` / `start_step_id` / `name`。

> 连带改动：`agent/hub.rs` 的 `role_cache` 改为从 `LoadedSop` 构造 `RoleConfig`；`api/roles.rs` 的 CRUD 改成 SOP 的读接口；seed 角色逻辑删除。

### 新增列

`sessions` 不需要新列（乐观模式不钉版本），`roles.sop_name` 已够定位。

> 全部用 SeaORM 迁移，遵守 `src/migration/mod.rs` 七条硬性规定：Builder 不拼 SQL、方言无关、必须写 `down()`、一个迁移只做一件事。

---

## 9. 迁移：存量数据不能丢

一句话看懂：删表之前，先把数据库里已有的角色和流导成 `sop.yaml` 文件，否则现有用户的东西直接消失了。

**优先于删列。** DB 里已有角色和流（seed 的 5 个 + 用户自建的），删列前必须导出成文件。

```
M0 一次性导出器：
  roles + flow_steps + flow_connects + work_modes
    → sops/<name>/sop.yaml

规则：
  - 没有 start_step_id 的角色 → 跳过（纯对话角色，本来就不是流）
  - 有环/悬空连线的角色 → 导出成功但标 warning，人工修正
  - 节点 title 为空 → 用 id 代替
  - 同一角色的多个 mode → modes: <角色名>_<模式名>
```

导出后跑一遍 §3 校验，全部通过才允许执行删列迁移。

---

## 10. API

一句话看懂：对外接口基本不变，只是背后从查数据库改成查文件。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/sops` | 已加载的 SOP 列表（name / title / version / hash / 节点数 / 状态） |
| POST | `/api/sops/reload` | 重新扫目录；hash 变的重建、新增的加载、消失的移除 |
| GET | `/api/sops/{name}` | 完整 spec + 校验结果 |
| GET | `/api/roles/{id}/flow` | **保留**，从 registry 拼，不读 DB |
| POST/PUT/DELETE | `/api/flows/steps`、`/connects` | **保留**，内部改为写文件（§7.2） |
| POST | `/api/flows/next` | 不变 |
| GET | `/api/flows/state/{session_id}` | 不变（`current_step` 内部换 registry） |
| DELETE | `/api/roles/{id}` | 改成「停用该 SOP 实例」（清会话绑定，不动文件） |

---

## 11. 分期

一句话看懂：这件活拆成 6 个阶段依次做，每阶段都有明确的“怎么算做完”。

| 期 | 内容 | 验收 |
|---|---|---|
| **M0** | DB → 文件导出器 + 校验 | 导出全部存量角色，校验零错误；先备份 DB |
| **M1** | `src/sop/` 解析 + 校验（纯函数） | 一份坏 SOP 报出**全部**错误 |
| **M2** | `SopRegistry` + `.lumina.lock` + 启动加载 + `/api/sops/reload` | 目录里放一份 SOP，启动就能读；第二个进程被拒 |
| **M3** | 流程引擎切换到 registry | 完整跑完一条流；`flow_frames` 一条不少 |
| **M3.5a** | 抽 `crates/host-tools-core`（§13.2） | hub 和 client 都编译通过，行为零变化 |
| **M3.5b** | hub 内置接入：适配层 + `ToolRender::Diff` + `Staging` + 沙箱分离 | 不启动任何插件，`fs.read_file` / `fs.write_file` 能跑；写文件有 diff 预览；`sops/` 不可写 |
| **M4** | 写文件路径（画布增删改） | 界面上改一个节点，`sop.yaml` 真的变了；并发第二个请求拿 409 |
| **M5** | 提示词数据源切换 + 脚本工具 | `roles.system_prompt` 改从 `sop.yaml` 的 `prompt.layout` 取，装配结果与改前一致；`onboarding.fetch_price` 能调 |
| **M6** | 删表 + `roles` 瘦身 | 删列迁移能 down 回来 |

M0、M1 可并行；M3.5 不依赖 SOP，可以和 M1/M2 并行；M6 必须最后。

---

## 12. 风险

一句话看懂：下面是可能出错的地方，以及已经想好的应对办法。

| # | 风险 | 缓解 |
|---|---|---|
| R1 | YAML 序列化丢注释 | 文件由程序生成，人改 SOP 走 UI |
| R2 | 改文件导致在跑的会话回起点 | D2 乐观模式 + `reset_from` 写进 payload 可查 |
| R3 | 内存与磁盘不一致 | 写前 hash 比对，写失败不回填 registry |
| R4 | SOP 内脚本重名 | 加载时查本 SOP 内 `scripts.*` 名字唯一，冲突则该 SOP 整体加载失败 |
| R5 | 删列丢失存量数据 | M0 导出器 + 校验通过才允许删 |
| R6 | `prompt.layout` 缺失或为空 | 加载期校验必填；空串报错，不允许导出 |
| R7 | 模型改坏 `sops/` | 两个沙箱分离，`fs.*` 的根是 `WORKSPACE_ROOT`，`sops/` 在它之外（§13.4） |
| R8 | 外部脚本成为命令注入面 | 参数走 stdin、禁 `sh -c`、`run` 路径 canonicalize、env 白名单（§4.5.3） |
| R9 | 外部脚本缺运行时，模型跑到一半无路可走 | 加载期探测，缺失则不注册 + 警告，不阻断整个 SOP（§4.5.5） |
| R10 | 应用级同名 SOP 静默盖住全局，用户改了全局不生效 | 加载日志记 `shadowed global`；UI 列出每个 SOP 的生效来源 |

---

## 13. 内置 `fs.*` 工具

一句话看懂：读写文件这几个工具，以前要靠一个外部插件提供；现在直接做进主程序里，不用再启动插件。

### 13.1 为什么现在做

`clients/host-tools/src/tools/mod.rs` 头注释写着：

> 它们原本是 hub 的内置工具（`src/tools/fs/`、`src/tools/web/`），只能操作 hub 所在机器的文件系统。
> 搬到客户端之后**名字一个都没改**。

所以这次是**搬回去**，不是新写。当初下沉的实质理由只有一条：工具要跑在**另一台**机器上。
面向个人用户时 hub 和工具在同一台机器，这条理由消失。

**真正的动机是 SOP 的自包含性**：SOP 带脚本，脚本调 `tool["fs.read_file"]`。
如果 `fs.*` 还得靠插件进程提供，跑一条 SOP 前要先把 host-tools 客户端启动起来——
SOP 就不成其为「一个目录丢进去就能跑」的分发包。

### 13.2 抽成共用 crate，不搬进 hub

客户端还要用（跑远端机器 / 编辑器集成），所以**不是把代码搬进 hub，而是搬到一个两边都依赖的 crate**：

```
crates/host-tools-core/          ← 新增，工具实现只此一份
├── sandbox.rs
├── diff.rs
├── staging.rs                   ← plan/invoke 的两阶段暂存
└── tools/{read,gaze,write,search,run,split,move_lines}.rs

clients/host-tools/              ← 只剩协议壳（WS + 帧 + 鉴权）
src/tools/fs/                    ← hub 侧薄适配层（LocalTool → Tool）
```

`clients/host-tools` 继续留在 workspace 里，不删。

### 13.2.1 crate 依赖边界（硬性）

`crates/host-tools-core` **只允许依赖**：`async-trait` / `serde_json` / `tokio` / 平台相关。

**禁止依赖**：`sea-orm` / `axum` / `sqlx` / `mlua` / 任何 `crate::AppState`。

否则客户端会被拖进一个数据库和半个服务器。这条比什么都重要——破了它，
「两边共用」立刻变成「客户端被迫跟着 hub 一起升级依赖」。

### 13.2.2 两侧适配层

| 侧 | 做什么 | 改动量 |
|---|---|---|
| client | 已经直接用 `LocalTool` | 几乎为零，只改 `use` 路径 |
| hub | `src/tools/fs/mod.rs` 把 `LocalTool` 包成 `Tool` | 一个文件 |

```rust
// hub 侧适配（示意）
impl Tool for LocalToolAdapter {
    fn def(&self) -> &ToolDef { /* ToolMeta → ToolDef */ }
    async fn execute(&self, input: Value) -> Result<String, String> {
        self.inner.invoke(&self.env, &ToolCtx::default(), input).await
            .map_err(|e| e.to_string())
    }
}
```

### 13.2.3 hub 侧写文件的 diff 放哪

`Tool` trait 上有 `preview(&self, input, ctx) -> Option<ToolOutcome>`（默认返回 `None`），
`agent/tool_exec.rs` 在 `auto_run: false` 时调用它，把返回的 `content` 当摘要发
`ToolApprovalRequired` 并落库，`GET /api/preview` 可重取。

链路：crate 返回结构化 diff → 两侧各自格式化成纯文本塞进 `content` → 走现有审批流。
用现有 `ToolRender::View`。

### 13.2.4 共享代码 ≠ 共享名字

内置的 `fs.*` 和远端客户端的 `fs.*` 会撞。**客户端 namespace 金改 `remote`**。

### 13.2.5 额外的好处

工具定义（`description` / `parameters`）从此只有一份，不再两端各存一份。
代价是改了共用 crate 后两个二进制都要重编译——这本来就是现状（工具清单编译进客户端二进制）。

**工具名、`description`、`parameters` 一个字都不改。**
`description` 会直接进模型上下文，改了模型行为就变；policy 测试用例也是照参数写的。

### 13.3 两阶段审批不能丢

客户端侧写操作是 `plan()` → 用户看 diff → `invoke()` 落盘，`Staging` 按 `tool_use_id` 暂存。
**只搬 `invoke` 的话，写文件的 diff 预览就没了**，退化成「执行完才知道写了什么」。

于是：`Staging` 从客户端内存搬到 hub 内存，语义不变——
「客户端重启过」变成「hub 重启过」，取不到 staging 就按当前磁盘重新 plan，同样安全。

这是 §13 里工作量最大、也最值得的一块。

### 13.4 两个沙箱必须分开

| 沙箱 | 根 | 谁能写 |
|---|---|---|
| **工作区** | `WORKSPACE_ROOT`（默认 `./workspace`） | 模型的 `fs.*` |
| **SOP 目录** | `sops/`（默认同级） | 只走 §7 的写文件路径 |

**模型的 `fs.write_file` 必须够不到 `sops/`**，否则一次手滑就把整份 SOP 写坏，
而且下一次 reload 会让所有会话回落。实现上二选一：

- `sops/` 放在 `WORKSPACE_ROOT` **之外**（推荐，零代码）
- 或 `Sandbox` 加一个 `exclude: Vec<PathBuf>`，canonicalize 后命中即拒

### 13.5 命名：两端各用一个命名空间

内置占 `fs.*`。host-tools 客户端全部改到 `remote.*`。

理由：两端是两类不同的东西，不该共用一个名字。
- hub 内置的 `fs.*` 操作 `WORKSPACE_ROOT` 之下的文件，是模型干正事的工具。
- 客户端的 `remote.*` 操作**用户实际那台机器**上的目录，是「帮我改我手边这份代码」。

命名空间按定义就是「工具归哪一类」，它们本来就不是一类。两套名字同时存在，
用户想用哪个就勾哪个，不涉及优先级或退化。

改动点：

| 位置 | 改什么 |
|---|---|
| `clients/host-tools/src/tools/*.rs` | 所有 `ToolMeta.namespace`：`"fs"` → `"remote"` |
| `clients/host-tools/src/tools/web.rs` | 整个文件删掉（见 §13.8） |
| `clients/host-tools/src/tools/mod.rs` | `all()` 去掉 `web::WebSearch`；单测里的 `fs.` 断言改 `remote.` |
| `clients/host-tools/src/client.rs` | `PLUGIN_ID` 仍为 `host`（这是连接标识，与命名空间无关）；启动日志改打 `remote.` |

`plugin_id` 不变。协议里 `namespace` 和 `plugin_id` 本来就是两个键
（`plugin-protocol-v2.md` 第 291 行），这里只是把 namespace 从 `fs` 换成 `remote`，
连接、会话绑定、状态快照全部不受影响。

**需同步修改的地方**：存量 `roles.tools` 里的 `fs.*` 白名单、policy 用例。
roles 本来就要迁到 SOP 文件（§9），一起改。

### 13.5.1 模型看到的名字

`remote.read_file` → API 名 `remote_read_file`。
namespace 正则 `^[a-z0-9][a-z0-9-]*$` 允许 `remote`，单射转换不受影响。

### 13.5.2 如果用户又接了个老版本客户端

它会用 `fs.*` 注册，与内置撞名，那几个工具注册失败，在 `rejected` 里回给它。
客户端已经会把 `rejected` 逐条打到 stderr（`client.rs` 的 `handshake`），
文案改成「`fs.*` 已被内置工具占用，请升级客户端以使用 `remote.*`」。

### 13.6 内置后 `fs.*` 得到的额外保障

客户端侧没有策略引擎。搬回 hub 后 `fs.*` 直接吃现有的
`policies`（danger / blacklist / whitelist）+ `roles.tools.auto_run`。
`remote.*` 仍然只有客户端的审批，没有策略链——这是保留它的原因之一，不是缺陷。

### 13.7 默认 `auto_run`

| 工具 | 默认 | 理由 |
|---|---|---|
| `read_file` / `glob` / `grep` / `read_file_focus` / `read_file_glance` | `true` | 只读 |
| `write_file` / `edit_file` / `create_file` / `delete_file` / `move_lines` / `split_file` | `false` | 要人看 diff |
| `run_command` | `false` | 唯一能绕过路径校验的工具 |

### 13.8 `web.search` 从客户端移除

`clients/host-tools/src/tools/web.rs` 删掉。

它本来就是个占位：`invoke()` 直接返回「网络搜索暂未实现」。hub 已有可用的
`web.tavily_search` / `web.tavily_extract` / `web.tavily_map` / `web.tavily_crawl`
（`src/tools/default/tavily.rs`）。

保留它只会让模型多一个注水的选项。

需改：

| 位置 | 改什么 |
|---|---|
| `tools/web.rs` | 删文件 |
| `tools/mod.rs` | `pub mod web;` 删掉；`all()` 里 `Arc::new(web::WebSearch)` 删掉；`full_name_matches_hub_convention` 里那两行断言删掉 |
| `main.rs` 文件头注释 | 「文件 / 命令 / 搜索工具」改成「文件 / 命令工具」 |

**存量数据不受影响**：`web.search` 从未真正能用，把它从 `roles.tools` 里抹掉是修正。
但如果直接删，已有 white-list 里带着 `web.search` 的角色会少一个工具（写消失，不报错）。
趁 §9 迁到 SOP 文件时一并过滤掉 `web.search`。

---

## 14. 不做

- 不做 SOP 版本管理（git 管）
- 不做 SOP 之间继承/组合
- 不做 fs watcher 热重载（手动 reload）
- 不做多写者并发（`.lumina.lock` 保证独占）
- 不做 Python/JS 脚本（只 Lua）
- 不保留 `luamgr.*` 与 SOP 脚本的互通
- 不做路径沙箱的安全加固（沿用客户端的结论：那是护栏，不是安全边界；真正的闸门是审批）