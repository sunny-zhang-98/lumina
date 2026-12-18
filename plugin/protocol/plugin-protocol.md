# 外部插件协议

> **状态：已实现，是当前唯一有效的协议。** 相关代码在 `src/plugins/`，
> 回归测试是 `plugin/tests/smoke_ws.py`。
>
> JS 已按协议实现并发布。

---

## 给编写注册逻辑的 Agent：先读这一节

你要做的事是：**建立一个到本系统的 WebSocket 连接，在连接上声明自己的工具，
然后响应系统发来的调用。**

最短路径：

1. 装 SDK，不要手写连接：
   - **JS/TS**：`npm i @lumina-harness/plugin`，用 `definePlugin({…}).connect({…})`

   两者都把连接、握手、`id` 配对、自动重连、被顶替后换实例全部封装好了，
   你只写 `run` 回调。文档见 [`../js/README.md`](../js/README.md) 与
   [`../python/README.md`](../python/README.md)。
2. 只有在你手写别的语言客户端时，才需要读完本文档。

**必须满足的硬约束**（违反会被拒绝，见第 3、4 节）：

| 约束 | 规则 | 违反后果 |
|---|---|---|
| `plugin_id` | `^[a-z0-9][a-z0-9-]*$` —— **禁 `.`、禁 `_`、禁大写** | `hello` 直接失败，连接被关 |
| `instance_id` | 非空、≤ 512 字节、无首尾空白、无控制字符（**允许路径 / 点号 / 冒号 / 内部空格 / Unicode**） | 同上 |
| 工具 `name` | `^[a-zA-Z0-9_-]+$` —— **禁 `.`** | 该工具进 `rejected`，其余照常注册 |
| 工具 `group`（可选） | 自由文本，按 `.` 分段后每段非空、无控制字符、≤ 64 字符 | **该工具整条**进 `rejected`（不是丢掉 `group` 照收） |
| 工具 `namespace`（可选） | `^[a-z0-9][a-z0-9-]*$`，且未被**别的**插件占用 | 该工具进 `rejected`，其余照常注册 |
| `protocol_version` | 必须等于 `"2"` | `hello` 直接失败 |
| 连接 | 必须带上 `PLUGIN_REGISTER_TOKEN` | 握手被拒（HTTP 401），或未配置时 503 |
| 业务失败 | 用 `{ok: false}` 结果，**不要**用协议错误 | 协议错误会被当成故障，错误信息更含糊 |

`plugin_id` 禁下划线的理由与 v1 完全相同（工具名 `replace('.', "_")` 的单射性），
见 [`plugin-protocol-v1.md`](./plugin-protocol-v1.md) 开头。

---

## 为什么不只是「把 HTTP 换成 WS」

如果只换传输，这四件事会一起消失或变好，值得单独说明，因为它们才是这次改动的实质：

1. **不再要求插件「可被访问」**。v1 里系统要回调 `base_url`，插件必须有一个系统能连上的
   地址 —— 浏览器里的插件、NAT 后面、内网里的插件根本做不到。WS 由插件主动连出，
   只要求「能连到系统」，方向反过来了。
2. **双 token 变单 token**。v1 有两套：插件发给系统的注册 token，和系统回调插件时带的
   token。v2 一次握手鉴权覆盖整条连接，回调 token 整条删除。
3. **失联从「没有」变成「立刻知道」**。v1 没有心跳、没有掉线检测，协议里明确写了
   「系统不做主动健康轮询」；插件悄悄死了，系统只有等到用户点「确认执行」、
   调用失败，才把 `status` 标成 `error`。WS 上连接断开是一个事件，系统立刻知道。

---

## 协议概览

```
┌──────────────────────┐                          ┌──────────────────────┐
│  外部插件（你的进程）  │                          │      本系统 (Agent)   │
└──────────────────────┘                          └──────────────────────┘
          │                                                   │
          │  ① WS /api/plugin-ws?token=…   （握手鉴权一次）      │  连接建立
          ├──────────────────────────────────────────────────►│
          │                                                   │
          │  ② → hello     {plugin_id, instance_id, label}     │  身份
          │  ← {ok, …}                                        │
          │                                                   │
          │  ③ → register  {tools:[…]}                        │  能力（幂等）
          │  ← {ok, registered[], rejected[]}                  │
          │                                                   │
          │              ── 连接保持 ──                         │
          │                                                   │
          │  ← invoke      {tool, input, context}              │  用户对话触发工具调用
          │  → {ok, result, render?}                          │
          │                                                   │
          │  ← preview     {tool, input, context}              │  审批前算「假如执行」
          │  → {data}                          （无 data = 没预览）│  仅声明了 preview 的工具
          │                                                   │
          │  ← tool.approval {tool, input, context, preview?}  │  插件侧审批（与宿主并行
          │  → {approved, reason?}             （不回 = 不参与）│  、先到先得）
          │                                                   │
          │  ④ → bye / 直接断开                                 │  下线
          ├──────────────────────────────────────────────────►│
```

**注册仍是 push 的**：插件主动连上来报备，系统不去扫描或发现插件。
**但调用方向变成同一条连接上的下行消息**，不再有 `base_url` 和回调。

---

## 连接与鉴权

### 端点

```
ws://<agent-host>/api/plugin-ws
```

`PLUGIN_REGISTER_TOKEN` 未配置时，握手返回 **HTTP 503**（默认关闭，而非默认开放）。
Token 不匹配时握手返回 **HTTP 401**。

### Token 怎么带

**浏览器不能给 WebSocket 设置自定义请求头**，这是 WebSocket API 的硬限制。所以：

| 客户端 | 方式 |
|---|---|
| 浏览器（前端 SDK） | `?token=<PLUGIN_REGISTER_TOKEN>` |
| 非浏览器（Python 等 SDK） | `Authorization: Bearer <token>` 头，或同样用 query |

服务端**优先读 `Authorization` 头，没有再回退到 `?token=`**。

> Query 里的 token 会进 access log / 代理日志。这是浏览器场景下无法完全避免的代价
> —— 系统的对策是**握手日志不记录 query 串**，实现时必须落实这一点。

### 连接关闭码

| 码 | 含义 |
|---|---|
| `1000` | 正常关闭（插件主动下线） |
| `4400` | 协议错误（`protocol_version` 不符、消息不合法） |
| `4401` | 鉴权失败 |
| `4409` | `(plugin_id, instance_id)` 被同身份的更新连接顶替（见「实例模型」） |

关闭时应带上 `reason` 文本，便于排错。

---

## 消息信封

连接上的每条消息都是一个 JSON 对象。分两类：

**请求**（需要响应）：

```json
{ "id": "c-1", "method": "hello", "params": { … } }
```

**响应**（原样回填 `id`）：

```json
{ "id": "c-1", "result": { … } }
```

```json
{ "id": "c-1", "error": { "code": "INVALID_NAMESPACE", "message": "…" } }
```

**通知**（无 `id`，不期望响应）：

```json
{ "method": "instance.update", "params": { … } }
```

规则：

- `id` 由**发起方**生成，只需在**该方向内**唯一；两个方向的 id 空间互不干扰
  （各自独立计数即可，不必全局唯一）。收到响应时按 `id` 找到对应的待决请求。
- 建议用 `<前缀><自增整数>`，例如插件侧 `c-1` / `c-2`，系统侧 `s-1` / `s-2`，
  日志里一眼能看出方向。
- **`error` 表示协议层失败**（方法名不认识、参数结构不对、内部异常）；
  **`result` 里的 `{ok: false}` 表示业务失败**。这个区分和 v1 一致，
  因为业务失败信息要原样交给 LLM，不能和协议故障混在一起。
- **响应帧不带 `method`**。收到 `{id, result}` 后，靠 `id` 找到发起时记下的待决请求，
  就知道自己在等什么类型。这是 JSON-RPC / LSP 一类的通行做法，不是省略。
  代价是响应**无法脱离上下文单独校验**，所以 `schema/v2/` 对响应的校验是宽松的
  （要按方法严格校验，用对应的 `$defs`）。
- 单条消息上限 **1 MB**，超出即协议错误并关闭连接。

---

## 插件 → 系统 的方法

### `hello` — 建立身份（每连接一次）

```json
{
  "id": "c-1",
  "method": "hello",
  "params": {
    "protocol_version": "2",
    "plugin_id": "editor",
    "instance_id": "tab-8f3a1c",
    "label": "a.ts",
    "version": "0.2.0"
  }
}
```

| 字段 | 必填 | 说明 |
|---|---|---|
| `protocol_version` | ✅ | 固定 `"2"` |
| `plugin_id` | ✅ | 插件**类型**。约束见「硬的约束」 |
| `instance_id` | ✅ | 插件**实例**。约束见「硬的约束」，语义见「实例模型」 |
| `label` | | 给人看的实例名，如 `a.ts`。可在运行时通过 `instance.update` 改 |
| `version` | | 插件自身版本，仅用于运维列表 |

响应：

```json
{ "id": "c-1", "result": { "ok": true, "plugin_id": "editor", "instance_id": "tab-8f3a1c" } }
```

`hello` 必须在连接建立后**立即**发送。在此之前收到的下行消息（`invoke` / `preview`）
一律不应出现；若出现，插件应忽略并记日志。

### `register` — 声明能力（幂等，可重复调用）

```json
{
  "id": "c-2",
  "method": "register",
  "params": {
    "tools": [
      {
        "name": "insert_text",
        "chinese_name": "插入文本",
        "group": "文本编辑.插入",
        "description": "在当前光标处插入文本。",
        "parameters": { "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] },
        "tpl": { "args": "<div>插入 {{ text }}</div>" }
      }
    ]
  }
}
```

**不再携带 `plugin_id`** —— 身份来自连接的 `hello`，不再有「请求体里的 id 和连接对不上」
这种歧义。

**幂等语义**（同 v1）：同一个 `plugin_id` 重复注册会**先摘掉该插件此前的全部工具，
再按新清单重建**。所以删掉的条目会跟着消失，改了 `description` 等字段也会整体替换。

响应：

```json
{
  "id": "c-2",
  "result": {
    "ok": true,
    "registered": ["editor.insert_text", "editor.cursor"],
    "rejected": [ { "name": "editor.bad.name", "reason": "名字非法：…" } ]
  }
}
```

`registered` / `rejected` 里都是**完整名**（带 `plugin_id.` 前缀）。

单条失败**不会**让整个 `register` 失败，只进 `rejected`。

`tools[]` 的字段：

| 字段 | 必填 | 说明 |
|---|---|---|
| `name` | ✅ | 局部名，`^[a-zA-Z0-9_-]+$`（**禁 `.`**）。完整名是 `<namespace>.<name>`，如 `editor.insert_text` |
| `description` | ✅ | **给 LLM 看的**，直接决定模型会不会调、调得对不对 |
| `parameters` | ✅ | 参数 JSON Schema，原样成为 Anthropic 的 `input_schema` |
| `chinese_name` | | 面板上的展示名，缺省用 `name` |
| `group` | | 面板分组，形如 `"文本编辑.插入"`。**见下方说明** |
| `namespace` | | 可选。工具名里的命名空间前缀，**缺省取 `plugin_id`**。见下方说明 |
| `preview` | | 可选。声明支持 `preview` 方法（见 6.3），即「执行前先算出会发生什么」 |
| `tpl` | | 可选。**渲染模板组（jinja2）—— 本工具自定义展示的唯一入口**：`preview` / `args` / `result` / `args_label` / `result_label`（见 6.3、6.4）。早先的 `view_html` / `params_text` / `result_html` 已并入 `args` / `args_label` / `result` |

> **`namespace` 与 `plugin_id` 是两个独立的键。** 一条连接可以拥有**多个**命名空间：
> 一个本地环境客户端既要提供 `fs.*` 又要提供 `web.*`，而它的 `plugin_id` 只能有一个。
> 所以命名空间只决定**工具名**，`plugin_id` 才是连接与会话绑定（见「会话与实例绑定」）的键。
> 不声明 `namespace` 时两者相同，与旧行为完全一致。
>
> 一个命名空间在同一时刻只能属于一个插件 —— 冲突会让该工具整条进 `rejected`，
> 而不是悄悄覆盖别人的工具。

> **`group` 只是给人看的分组，不是命名空间。** 这一点值得单独讲清楚，因为它和
> `name` 里的点号看起来很像，作用却完全相反：
>
> - **它不进工具名。** 工具的身份永远是 `<namespace>.<name>`，与 `group` 无关。
> - **它不进发给模型的请求。** 模型看到的是 `to_api_name` 之后的
>   `<namespace>_<name>`，`group` 一个字符都不参与。
> - **它不影响用户存的白名单。** 用户在角色里勾选工具存的是完整工具名，
>   所以**以后重新分组不必改名**，白名单永远不会因为整理分组而失效。
>   这正是它单独成一个字段、而不是编码进 `name` 的全部理由。
>
> 面板取**第一段**作标题；不声明（或空串）时回落到命名空间。
> 按 `.` 分段，允许中文、大写、空格 —— 它不进任何标识符位置，所以不受「硬的约束」的
> 命名约束。校验只做防爆：每段非空、无控制字符、总长 ≤ 64 字符。
> **分组非法会导致该工具整条被拒**（进 `rejected`），而不是丢掉 `group` 照收 ——
> 静默丢弃会让作者以为声明生效了。

> **关于多实例**：`register` 声明的是**插件类型级**的能力，与实例无关
> （见「实例模型」）。同一 `plugin_id` 的多个实例逐个 `register` 同一份清单是幂等的、
> 无害的；但如果两个实例声明了**不同**的清单，结果是后到者覆盖、先到者被顶掉 ——
> 这是 v1 就有的简单语义，SDK 应当避免这个用法（比如只在首个实例上 register）。

### `instance.update` — 更新实例展示名（通知）

```json
{ "method": "instance.update", "params": { "label": "b.ts" } }
```

文件从 `a.ts` 切到 `b.ts` 时调用，让会话面板上的名字跟着变。
`instance_id` 不变 —— 它是身份，`label` 只是显示。

### `bye` — 主动下线（可选）

```json
{ "id": "c-3", "method": "bye" }
```

响应后系统关闭连接。等价于直接关闭连接；显式发 `bye` 的好处是系统能在日志里
区分「插件主动下线」和「网络断了」。

---

## 系统 → 插件 的方法

### `invoke` — 执行工具

```json
{
  "id": "s-7",
  "method": "invoke",
  "params": {
    "tool": "insert_text",
    "input": { "text": "// TODO" },
    "context": {
      "session_id": "0f1e…",
      "tool_use_id": "toolu_01…",
      "plugin_id": "editor",
      "instance_id": "tab-8f3a1c"
    },
    "timeout_ms": 30000
  }
}
```

`tool` 是**局部名**（`insert_text`），不是完整名 —— 与 v1 一致。

`context` 四个字段**总是带全**，供你做日志、幂等、审计（用 `tool_use_id` 去重）。
可以完全不读它。

**注意**：`instance_id` 一定等于你自己 `hello` 里声明的那个 —— 系统只会把调用发给
会话**绑定的那个实例**（见「会话与实例绑定」）。

成功响应：

```json
{
  "id": "s-7",
  "result": { "ok": true, "result": "已在第 42 行插入", "render": { "kind": "view", "html": "<div>…</div>" } }
}
```

业务失败：

```json
{
  "id": "s-7",
  "result": { "ok": false, "error": { "code": "READONLY", "message": "当前文件是只读的，无法插入" } }
}
```

`message` 会作为工具错误文本回到 LLM，**要写清楚、可操作**。

超时由 `timeout_ms` 控制（默认 30000，即 v1 的 `timeout_ms`，现在随每次调用下发而不是
注册时声明）。超时后系统放弃等待，忽略迟到的响应。

**与 v1 的差异**：v1 是两个独立 HTTP 请求，v2 是同一条连接上的一问一答。
所以**插件必须支持并发处理** —— 系统可能同时发多个 `invoke`（不同会话），
插件不能假设「处理完一个才来下一个」。

### `preview` — 只有数据、没有 HTML

问工具「假如执行会怎样」，但**不执行**。参数形状与 `invoke` 完全相同（复用
`InvokeParams`），应答是 **`PreviewResult`：只有一份纯 JSON 数据**：

```json
{ "id": "s-9", "method": "preview", "params": { "tool": "write_file", "input": {…}, "context": {…}, "timeout_ms": 30000 } }
```

```json
{ "id": "s-9", "result": { "data": { "kind": "change", "path": "src/main.rs", "ins": 12, "del": 3, "lines": [ … ] } } }
```

**怎么渲染不再由预览回答** —— 渲染由工具声明的 `tpl.preview` 决定（见下）。没有模板时
宿主把这份 JSON 直接展示。**`PreviewResult` 没有 `ok` 字段**：失败 / 离线 / 超时在
调用方那里就已经压成「没有预览」了，所以它不是一种需要表达的状态。

四条规则：

1. **必须无副作用。** 用户可能最终拒绝；也可能插件先离线，系统此后再也不发 `invoke`。
   预览调用过而 `invoke` 没来是**正常情况**，不是故障。
2. **只有声明了 `preview: true` 的工具才会被问。** 而且只有需要审批
   （`auto_run: false`）的工具才有意义 —— 自动运行的工具不生成预览。
3. **算不出就返回 `{}`（或 `{"data": null}`），不要报协议错误。** 系统把「没有 data」、
   超时、离线、没实现一视同仁地当作「没有预览」，卡片退回显示原始参数，
   **审批完全不受影响**。协议错误只会让插件显得有问题。
4. **超时与 `invoke` 共用 `invoke_timeout_ms`（默认 30000）** —— 不再有单独的预览超时。

> 预览**不进对话历史**，也不落库（落库的是本次事件里的 `preview_data`）。
> 用户刷新页面时系统会重新问你一次 —— 所以同一个 `tool_use_id` 的 `preview`
> 可能被调用多次，保持幂等即可。

### `tool.approval` — 插件侧审批（可选）

**双通道并行、先到先得**。审批有两条通道，同时发出：

- **宿主**：弹审批卡片（用户点确认 / 拒绝）—— 默认行为，永远在。
- **插件**：收到本方法 —— 你可以自己弹界面、用工具自身的 UI 让用户决定。

谁先决定谁生效，另一条通道的结果被丢弃，前端会把另一侧的卡片收起来。
**插件不响应（不认识这个方法）完全没问题**：那只是这条通道没结果，宿主照常弹卡片。

```json
{ "id": "s-10", "method": "tool.approval", "params": {
    "tool": "insert_text", "input": {…}, "context": {…},
    "timeout_ms": 30000, "preview": {…} } }
```

```json
{ "id": "s-10", "result": { "approved": false, "reason": "用户取消" } }
```

| 字段 | 说明 |
|---|---|
| `preview` | ① 步的预览数据，可复用或忽略 |

> 策略链（`danger` 等）永远是第一道闸：`deny` 的调用不会走到这里。
> 插件也**不能**批准一条策略已判定 `deny` 的调用。

### `tpl` — 渲染模板组（jinja2）

工具注册时可声明 `tpl`：`{ preview, args, result, args_label, result_label }`，全部可选。

| 字段 | 渲染对象 |
|---|---|
| `preview` | `preview` 的 `data` |
| `args` | 调用 `input` |
| `result` | `invoke` 的结果 |
| `args_label` / `result_label` | 各自的**单行纯文本**版（上下文简写 / 用户速览） |

模板语法是 jinja2 的一个子集，只有三样：`{% if x %}`、`{% for row in lines %}`、
`{{ a.b }}`（点号取字段）。**产物一律进沙箱 iframe** —— 模板来自插件，不可信。
没声明的字段各有回落（通用 JSON 展示 / 不显示摘要行）。

`tpl` 是插件能声明的**唯一**自定义展示入口：v1 的 `view_html`、以及早期的
`params_text` / `result_html`，都并进了 `args` / `args_label` / `result`。
老插件若还发那三个字段，会被静默忽略（`serde` 不认未知字段）。

---

## 实例模型

### 三层身份

| 概念 | 例子 | 谁决定 | 稳定性 |
|---|---|---|---|
| `plugin_id` | `editor` | 插件作者 | 永久 |
| `instance_id` | `tab-8f3a1c` | **SDK 自动生成** | 跟随实例生命周期（浏览器标签页刷新不丢） |
| `label` | `a.ts` | 插件运行时更新 | 随时可变 |

**为什么需要实例**：同一个编辑器插件可能同时开着好几个标签页，各自打开不同的文件。
如果只有 `plugin_id`，会话 A 在编辑 `a.ts`、会话 B 在编辑 `b.ts` 时，
「当前光标」该返回谁就说不清了。

**`instance_id` 由 SDK 管理，插件作者不用管**。浏览器侧的推荐做法是存 `sessionStorage`
—— 它是 **per-tab** 的（两个标签页天然各有一份，不会撞），且**同标签页刷新后仍在**
（身份不丢，会话的绑定不会因为一次刷新就断）。`localStorage` 是错的：它跨标签页共享，
两个标签页会拿到同一个 `instance_id`。

### 唯一性：一个 `(plugin_id, instance_id)` 同时只允许一条连接

后连的**顶替**先连的：旧连接收到关闭码 `4409`，`reason` 说明被顶替。

这是必要的，否则一个标签页刷新后重连，旧的半死连接还挂在系统里，
系统不知道该往哪条连接发 `invoke`。

> 副作用：如果两个标签页因为某种原因拿到了**相同**的 `instance_id`
> （比如复制标签页时 `sessionStorage` 被一并复制），它们会互相顶替、反复重连。
> SDK 应在建立连接时检测这种情况（例如在 `instance_id` 上再拼一个进程内随机后缀），
> 但系统侧的行为是明确的：**后到者赢**。

### 工具是**类型级**的

调用 `editor.insert_text` 时**不会**出现 `editor.tab1.insert_text` / `editor.tab2.insert_text`
这种按实例展开的名字。工具名与实例无关，**实例在调用时由会话绑定决定**（见「会话与实例绑定」）。

这样 `ToolDef`、角色白名单、LLM 看到的工具列表全部与 v1 保持一致 ——
多实例是运行时的事，不污染静态的工具命名空间。

---

## 工具

除以下两点外，工具的一切语义与 v1 相同（命名约束、`render`、
`description` 是给 LLM 看的、错误信息要可操作）：

1. **每次调用下发 `timeout_ms`**，不再是注册时声明一次。
2. **调用打给会话绑定的实例**，而不是一个 `base_url`。

工具仍然是**必须加进角色白名单**，LLM 才看得见、调得动 —— 这条不变，默认安全。

---

## 自定义视图（沙箱渲染）

与 v1 **完全一致**：插件提供的 HTML 一律不可信，只在 `sandbox="allow-scripts"`
的 iframe 里渲染，CSP 含 `connect-src 'none'`，数据经 `window.__AGENT_DATA` 注入。

细节同 v1，不在此重复。

> 一句话提醒：**沙箱里连不了 WebSocket**（CSP `connect-src 'none'`）。
> 插件 SDK 的连接建立在**宿主页面**上，不在沙箱里 —— 两者是不同的东西，不要混。

---

## 会话与实例绑定

每个会话为每个 `plugin_id` 记住「我绑在哪个实例上」。

| 情形 | 行为 |
|---|---|
| 该 plugin_id 只有 1 个实例在线 | **自动绑定**，用户无感 |
| 有多个实例 | 在插件面板的插件卡片上选（每个插件一行下拉，含「自动（由系统决定）」一项） |
| 有多个实例且没选 | 工具调用直接返回错误，错误里列出可选的实例 |
| 绑定的实例掉线 | 立刻标记离线（WS 断开是即时事件），面板提示重选 |
| 掉线后重连（同 `instance_id`） | **绑定保持有效**，自动恢复 —— 这正是"刷新不丢"要解决的问题 |
| 绑定的实例掉线、只剩另一个在线 | **改绑到那一个**（不给用户留一个永远不可用的插件） |

**绑定只在内存里，不落库。** 它指向的是「一条活着的 WebSocket」——进程重启后
这个事实自动消失，落库只会留下一份指向已消失实例的记录，还得额外写清理逻辑。
不落库的代价是重启后要重新决定一次，而上面的规则让这件事通常是自动的。

绑定也**不随实例断开而清除**：前端 SDK 把 `instance_id` 存在 `sessionStorage` 里，
同一个标签页重连会带同一个 id —— 留着绑定，重连即恢复。

> 面板上的「自动（由系统决定）」写的是**清除绑定**，不是「这个插件不能用了」：
> 只剩一个实例在线时系统照样用它，两者的区别只是「用户明确选过没有」。

---

## 持久化与重启行为

**与 v1 的关键差异**：v1 里 `plugins` 表的 `manifest` 是**重建工具注册表的依据**
（系统重启不回连插件，直接从清单重建）。v2 里工具来自**活着的连接**，
所以：

- **`plugins` 表降级为缓存**，作用只剩「UI 上显示曾经接入过的插件（含离线的）」。
  新增 `last_seen_at`；工具不再从它重建。
- 系统重启后，注册表是空的，等插件重连并 `hello` + `register` 后恢复。
  **插件 SDK 负责自动重连**（带退避），所以这通常表现为几秒内自动恢复。
- `base_url`、回调 `token`、`GET {base_url}/health`、`restore_from_db`
  以及两个 HTTP 端点（`/api/plugins/register`、`/api/plugins/{id}/unregister`）
  **全部删除**。

**在线/离线是一个运行时维度**，不进 DB：连接在就是在线，断了就是离线。
这补上了 v1 完全缺失的失联信号。

---

## 排错

| 现象 | 原因 |
|---|---|
| 握手返回 503 | 系统侧没设 `PLUGIN_REGISTER_TOKEN`，插件接入默认关闭 |
| 握手返回 401 | token 不对或没带 |
| 连上后立刻被关，码 `4400` | `protocol_version` 不是 `"2"`，或首条消息不是 `hello` |
| 连上后立刻被关，码 `4409` | 另一个连接用了相同的 `(plugin_id, instance_id)`，你被顶替了 |
| `hello` 报 `INVALID_NAMESPACE` | `plugin_id` 含 `.` / `_` / 大写，或用了 `fs` / `web` |
| 工具出现在 `rejected` 里 | 局部名含点号，或 API 名与已有工具冲突 |
| 工具注册成功但 LLM 不会调 | 没加进角色白名单（同 v1） |
| 工具调用报「未选择实例」 | 该插件有多个实例，会话还没绑定（见「会话与实例绑定」） |
| 调用超时 | 插件的 handler 太慢。注意 **v2 要求并发处理**，串行实现会让多个会话互相拖垮 |
| 面板里视图空白 | 数据变量名应为 `window.__AGENT_DATA`（同 v1） |
| 面板里视图 fetch 失败 | 预期行为，CSP 禁止沙箱内发起网络请求 |

---

## v1 → v2 变更摘要

| 项 | v1 | v2 |
|---|---|---|
| 传输 | 插件起 HTTP 服务 + 系统回调 | 一条 WS 长连接，双向 |
| 可达性要求 | 插件必须能被系统访问到 | 插件只要能连出到系统 |
| 鉴权 | 两个 token（注册 + 回调） | 一个 token，握手时校验 |
| 失联检测 | 无 | 断开即知 |
| 可注册内容 | `tools` | `tools` |
| 实例 | 无（一个 plugin_id 一个 `base_url`） | `plugin_id` + `instance_id` + `label` |
| 调用寻址 | `base_url` | 会话绑定的实例 |
| 超时 | 注册时声明 | 每次调用随消息下发 |
| 端点 | 4 个 HTTP | 1 个 WS |
| `health` | 有（系统不调用） | 删除（连接本身就是心跳） |
| DB 里的 manifest | 重建工具的依据 | 仅离线展示的缓存 |
