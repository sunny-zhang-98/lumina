# 工具审批：双通道审批 + 模板渲染 + 实例 ID 自定义

## 目标

- `preview` 只返回**预执行的预览数据**，不再返回审批结果。
- `preview` 调用就是**发起审批**；审批**决定**是独立步骤 —— 由插件或前端独立发给 Lumina，宿主与插件**两个通道**共享**同一个审批状态机**，先到先得。
- 插件注册工具时提供 `tpl` 模板组（jinja2），由 Lumina 渲染参数 / 预览 / 结果。
- `instance_id` 允许插件按业务特性自定义（VS Code 工作目录、剪辑工作台 id 等）。
- 策略裁决重排职责：黑白名单只管「放行 / 问人」，拒绝只来自 danger。

## 流程

```
策略 Execute ──→ 直接 invoke
策略 AskUser ──→ preview（= 发起审批）
                    宿主：ToolApprovalRequired → 前端预览审批卡 → POST /api/chat/approve
                    插件：WS tool.approval → 插件自有 UI（预览 + 审批）→ WS 响应 {approved, reason}
                 两边的决定独立提交 → submit_approval → notify 唤醒 agent loop
                 approved → invoke；rejected → fail 回 LLM
策略 Deny   ──→ fail 回 LLM，不执行
```

发起 = preview；决定 = 独立步骤（宿主 approve 接口 / 插件 `tool.approval` 响应）。两个通道共享同一决定表，互不可重复提交。

### preview 的职责边界

`preview` 与「发起审批」是**同一个动作**，不是两步。Lumina 调 `preview` 就等于把审批发起来。

插件在 `preview` 里只做两件事：**把审批界面弹出来**，然后**立刻返回预览数据**。

- 不在 `preview` 里等用户操作，也不通过 `preview` 的返回值带出审批结果。
- 审批结果走独立通道：用户在哪边操作，就由哪边把结果发给 Lumina，不经 `preview`。
- 界面弹出后停在那里等用户操作，**同时监听「审批已结束」**：若是宿主那边先被审批完，插件界面要**同步关闭**。
  - 系统在审批有了定论（`tool_approval_settled`）时，向**该插件的所有在线实例**广播一条 `tool.approval.settled` 通知（无 `id`，不需要应答）。插件按 `tool_use_id` 关掉自己那个还没关的界面。

## 策略裁决

### 返回值

```
guard（黑白名单）：pass | deny（ask / 非法 / 出错 一律归 deny）
  deny = 规则不通过 → 转人工询问，不再是「拒绝」

danger：safe | risky | deny（非法 / 出错 归 risky）
  deny  → 直接拒绝
  risky → 危险询问
```

### 裁决

```
blacklist（auto_run=true 的工具）：全 pass → Execute；任一 deny → AskUser
whitelist（auto_run=false 的工具）：任一 pass → Execute；否则 → AskUser
  AskUser 的 reason 取第一个 deny 的原因，没有则「需确认」

danger 多条取最严：deny > risky > safe

合并：
  danger deny  → Deny（压过一切）
  danger risky → 升级 / 合并为危险询问（danger=true）
  danger safe  → 走黑白名单结论
```

**不变量**：

- 拒绝只来自 `danger deny`，且优先于一切（含白名单 pass）。
- guard 的 deny 只是「不放行」，最坏转人工 —— 老脚本返回 deny 降级为询问，不会更危险。
- 脚本出错不会静默放行：guard 出错归 deny（→ 询问），danger 出错归 risky（→ 询问）。

## 协议

### preview 响应

```rust
pub struct PreviewResult {
    /// 给 tpl.preview 渲染的数据, 未定义渲染模板的时候 text 或 json 展示
    #[serde(default)]
    pub data: Value,
}
```

失败 / 离线 / 超时 → 无预览，审批照常（宿主卡片退回原始参数）。

### 新增 WS 方法：`tool.approval`

系统 → 插件（请求，带 id）：

```rust
pub struct ToolApprovalParams {
    pub tool: String,            // 局部名
    pub input: Value,
    pub context: InvokeContext,
    pub timeout_ms: u64,
    /// ① 步的预览数据，插件可复用或忽略
    #[serde(default)]
    pub preview: Option<Value>,
}
```

插件 → 系统（响应）：

```rust
pub struct ToolApprovalResult {
    pub approved: bool,
    /// 拒绝时必填
    #[serde(default)]
    pub reason: Option<String>,
}
```

### 工具注册新增 `tpl`

```rust
pub struct PluginToolDef {
    // ...现有字段...
    /// 渲染模板组，全部可选，jinja2 语法
    #[serde(default)]
    pub tpl: Option<ToolTpl>,
}

pub struct ToolTpl {
    /// 预览视图模板（渲染 preview.data）
    pub preview: Option<String>,
    /// 参数视图模板（渲染调用 input）
    pub args: Option<String>,
    /// 结果视图模板（渲染 invoke 结果数据）
    pub result: Option<String>,
    /// 参数区单行渲染用作上下文简写和用户速览
    pub args_label: Option<String>,
    /// 结果区单行渲染用作上下文简写和用户速览
    pub result_label: Option<String>,
}
```

**并入**：`view_html` → `tpl.args`、`params_text` → `tpl.args_label`、`result_html` → `tpl.result`。
内置工具（`ToolDef.tpl`）、lua 工具（`ScriptDef.tpl`）、插件工具（`PluginToolDef.tpl`）
三处同一套，只保留 `tpl` 一个入口。前端渲染按 `source` 分流：`plugin` 的模板产物
一律进沙箱 iframe，内置 / lua 的继续 `v-html`（它们引用主文档的 CSS 变量）。
老插件发的 `view_html` / `params_text` 会被静默忽略。

## 渲染

- 新增 `ToolRender::Tpl`：

```rust
pub enum ToolRender {
    View { html, data, height },
    /// jinja2 模板 + 数据，前端渲染后进沙箱 iframe
    Tpl { template: String, data: Value, height: Option<u32> },
}
```

- 渲染统一在前端：扩展现有 `renderToolTemplate`（现有 `{% if %}` / `{{ var }}`，需补 `{% for %}` 以渲染 diff 行列表）。
- 上下文简写（进 LLM 上下文 / 消息速览）按 `xx_label` 在后端渲染，因此后端也需要 jinja2 渲染能力。
- preview 渲染链路：审批事件带 `preview_data`，前端拿 `ToolDef.tpl.preview` 渲染，不经过 `ToolRender`。
- 结果渲染链路：`ToolRender::Tpl` 用 `tpl.result` 渲染执行结果；`ToolRender::View` 仍留给插件返回现成 HTML 的场景。
- 安全模型不变：模板渲染产物进沙箱 iframe（`allow-scripts`、CSP `connect-src 'none'`），插件 HTML 不进主文档。
- 无 `tpl.preview` → 回退通用 JSON 展示；无 `tpl.args` → 回退现有 JSON 参数视图。
- 上下文简写的时候 统一 按 xx_label 进行参数和结果的简写，这个在后端完成

## Tool 层

内置工具与插件工具统一：`preview` 只返回预执行的预览数据，模板在 `ToolDef.tpl`，渲染在前端。

- `Tool::preview` 返回 `Option<Value>`，就是纯 JSON 预览数据，没有专门类型。
- 内置写工具：preview 把结果组织成 JSON，模板直接用 jinja2 渲染；diff 计算留在后端。
- 插件工具：拿 `PreviewResult.data` 直接返回。

## 审批状态机

抽出统一入口，宿主 API 与插件 WS 响应共用：

```rust
fn submit_approval(state, tool_use_id, approved, reason) -> Result<bool, String>
// 校验 pending → 幂等写 approvals → notify_one 唤醒
```

- `POST /api/chat/approve` 调它。
- 插件 WS `tool.approval` 响应处理调它。
- 任一通道决定后，广播 `ToolApprovalSettled { tool_use_id, approved, by }`，前端据此关闭另一侧卡片。

## 实例 ID 自定义

`instance_id` 从「受控标识符」放宽为「插件自定义的业务标识」。

**现状**：`^[a-zA-Z0-9_-]{1,64}$`，表达不了路径 / 工作台 id。

**改为**：

```rust
pub fn is_valid_instance_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && s.trim() == s            // 禁首尾空白，避免日志 / 面板歧义
        && s.chars().all(|c| !c.is_control())  // 禁控制字符，其余全部放行
}
```

允许 `/`、`\`、`.`、`:`、空格（内部）、Unicode。如 `/home/user/proj`、`C:\Users\me\Project`、`timeline-8f3a`。

**语义不变**：

- 身份 key 仍是 `(plugin_id, instance_id)` 完全相等才顶替 / 绑定。
- `label` 仍是给人看的短名，面板优先显示 label，无则显示 instance_id。
- 重连恢复绑定：同业务 id 重连即顶替旧连接、绑定不丢（现有机制）。

**插件作者责任**：自行保证 id 稳定与唯一 —— 路径建议统一规范化（小写 / 分隔符 / 尾斜杠），否则「同一个实例」会被系统当成两个。

## 兼容

- 删 `ApprovalMode` / `approval` 字段（老插件迁移：自己审 → 实现 `tool.approval`；宿主审 → 不响应即可）。
- 老插件不提供 `tpl` / 不实现 preview：宿主弹基础卡，行为同现状。
- `instance_id` 放宽是**超集**：现有合法 id 全部继续合法，不破坏老插件。
- guard 老脚本返回 `deny` / `ask`：统一按「不通过 → 询问」处理，不破坏安全，仅降级为询问。

## 改动顺序

1. 策略裁决重排（`lua.rs` + `policy.rs` + 测试）
2. `instance_id` 校验放宽（协议 crate + 测试）
3. 协议：`PreviewResult` / `tool.approval` / `ToolTpl`
4. `Tool::preview` 返回 `Option<Value>`，内置 preview 改返 JSON
5. `ToolRender::Tpl`（结果渲染）
6. 审批状态机 + WS handler + SSE 事件
7. 前端渲染 / 卡片 / 面板实例列表
8. SDK / 文档

每个变更保持 `cargo build && cargo test` 全绿。

## 待确认

无。已定：

- 审批双通道**并行**发出，先到先得。preview 必先执行插件预览逻辑；插件若在 preview 里就弹自己的界面，自然先于宿主。
- `instance_id` 长度上限 512 够用。

## 测试规划

### A. 策略裁决

`src/tools/lua.rs`
- guard：`pass` → pass；`deny` 带原因 → deny 带原因
- guard：`ask` → 归 `deny`（非法类型）
- guard：未知值 / 脚本报错 / 超指令上限 → `deny`
- danger：`safe` / `risky` / `deny` 三个合法值
- danger：未知值 / 出错 → `risky`
- severity 顺序：`deny > risky > safe`

`src/agent/policy.rs`
- blacklist 全 pass → Execute；任一 deny → AskUser（取第一个 deny 原因）
- whitelist 任一 pass → Execute（其余 deny 不干扰）
- whitelist 全 deny → AskUser（取第一个 deny 原因）；无规则 → AskUser「需确认」
- danger deny → Deny，**压过 whitelist pass**
- danger risky + Execute → AskUser(danger=true)；risky + AskUser → 合并 reason 且 danger=true
- danger 多条：deny 压 risky
- danger 的 tool 不匹配 → 忽略
- 回归：`merge_mode_carries_global_danger`

### B. instance_id

- 合法：`/home/user/proj`、`C:\Users\me\Project`、`timeline-8f3a`、中文、内部空格
- 非法：空、>512、首尾空白、控制字符
- 旧 id（`tab-1`、`tab_1`）仍合法

### C. 协议反序列化

- `PreviewResult`：有 / 无 `data` 字段
- `PluginToolDef`：无 `tpl` → None；有 tpl 全字段
- 旧 manifest（无 `tpl` 字段）能反序列化
- `ToolApprovalParams` 序列化形状；`ToolApprovalResult` 反序列化
- 旧插件 `preview` 返 `InvokeResult` 形状 → 兼容为无预览

### D. Tool 层

- write / run / split / move_lines 的 preview 返回 JSON 形态，**不含 HTML**
- 无 `tpl.preview` → JSON 兜底
- 现有 write.rs preview 测试改 JSON 断言
- Staging 对齐仍生效（preview → execute 基线变化报错）

### E. 插件侧

- `connection.preview`：`PreviewResult.data` → `Value`
- preview 超时走 `invoke_timeout_ms`（非 10s）
- 失败路径（离线 / 超时 / 失败帧）→ None
- `tool.approval` 请求发出与响应配对

### F. 审批状态机

- `submit_approval`：不在 pending → 报错
- 幂等：重复提交 → `duplicated:true`
- 先到先得：宿主先 → 插件后；插件先 → 宿主后
- submit 后 `notify_one` 唤醒 agent loop
- 插件 reject → fail 回 LLM；插件 approve → invoke
- 插件不响应 → 走宿主通道
- `ToolApprovalSettled` 广播

### G. 前端

- `renderToolTemplate` `{% for %}` 渲染 diff 行
- `{% if %}` 与 `{% for %}` 嵌套
- `tpl.preview` + `preview_data` 渲染；无 tpl → JSON 兜底
- 收到 `ToolApprovalSettled` → 关闭对应卡片

### H. SDK

- JS / Python：`tpl` 声明、`preview` 返回 data
- JS / Python：`tool.approval` handler 返回 `{approved, reason}`
- `smoke_ws.py` 更新协议断言

## 实现备注（与设计的差异）

- 模板组放在 `Tool::tpl()`（trait 方法，默认空），不是 `ToolDef.tpl` 字段：
  `ToolDef` 字面量有 30+ 处，加必填字段要全改；`/api/tools` 输出的仍是 `"tpl"`。
- 插件侧审批结果由 `tool_exec` 里 spawn 的任务 await `conn.approval(...)` 后直接调
  `submit_approval(..., by = "plugin")`，不需要在 WS handler 里另写分支。
- `ToolApprovalSettled` 由 agent loop 在读到决定后发出（`ApprovalDecision.by` 记谁定的）。
