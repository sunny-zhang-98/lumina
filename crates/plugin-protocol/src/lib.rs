//! 外部插件协议的类型定义（自定义协议 v2）。
//!
//! 协议的对外说明见 `plugin/protocol/plugin-protocol-v2.md`，机器可读版本见
//! `plugin/protocol/schema/v2/messages.json`。本文件是协议的唯一权威实现，文档与它不一致时
//! 以本文件为准。
//!
//! # v2 与 v1 的差别
//!
//! v1 是「插件起 HTTP 服务 + 系统回调」，类型分两组：注册请求/响应（插件 → 系统，
//! 走 HTTP body）和调用请求/响应（系统 → 插件，走 HTTP body）。
//!
//! v2 是一条 WebSocket 长连接，两个方向共用同一个消息信封，[`Incoming`] 的
//! `method` 决定 `params` 的形状。因此类型按「方法」组织，而不是按 HTTP 端点。

// 本文件是协议的**词汇表**：常量、错误码、方法名一起定义，好让两侧对不上时
// 一眼能看出来。其中一部分（state.get 相关、INVALID_LOCAL_NAME、4401）要等
// Agent 内核（改造清单 ⑤）接上才会被消费，在那之前它们是「按协议应该存在」
// 而不是「有人用」。因此这里整体关掉死代码检查 —— **仅限本文件**，
// 它是一个完整的词汇表，不是实现。
#![allow(dead_code)]

mod names;

pub use names::{is_valid_group, is_valid_local_name, is_valid_namespace};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// 本系统实现的协议主版本。插件 `hello` 里报备的 `protocol_version` 必须与之相等。
pub const PROTOCOL_VERSION: &str = "2";

/// `invoke` 的默认超时（毫秒）。随每次调用下发，不再是注册时声明一次。
pub const DEFAULT_INVOKE_TIMEOUT_MS: u64 = 30_000;

/// `preview` 的超时（毫秒），**必须远小于** `invoke` 的。
///
/// 预览挡在审批卡片出现的关键路径上 —— 用户点开对话框是为了确认，结果先等十秒
/// 白屏是不可接受的。而它与 `invoke` 有个本质区别：`invoke` 失败就是真失败，
/// 预览失败有干净的降级（卡片退回显示原始参数），所以宁可早点放弃。
pub const DEFAULT_PREVIEW_TIMEOUT_MS: u64 = 10_000;

/// `state.get` 的超时（毫秒）。
///
/// 这个值必须**远小于** `invoke` 的超时：`state.get` 发生在每轮 LLM 调用之前，
/// 慢一点就直接拖慢整轮对话。拿不到就用快照兜底，不值得等。
pub const DEFAULT_STATE_GET_TIMEOUT_MS: u64 = 500;

/// 单条 WS 消息的上限。超出即协议错误并关闭连接。
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// 单个状态值序列化后的上限，超出截断并标注。
///
/// 状态是**每轮都进上下文**的，比工具结果贵得多 —— 一个 50 KB 的「当前文件全文」
/// 每轮都在烧钱。
pub const MAX_STATE_VALUE_BYTES: usize = 8 * 1024;

/// 单次注入里所有状态值的总量上限，超出按勾选顺序截断。
pub const MAX_STATE_TOTAL_BYTES: usize = 32 * 1024;

// ── 命名约束 ──────────────────────────────────────────────────────────────

/// `plugin_id` 必须是一个合法命名空间。**仅此而已。**
///
/// 曾经这里还有一条「不能占用内置命名空间（`fs`/`web`）」，随着内置工具全部
/// 下沉到客户端而删掉了：那些工具现在**就是**插件提供的，再禁止 `fs` 就等于
/// 禁止唯一能提供它们的那个客户端。谁占用了哪个命名空间由注册时的归属检查
/// （`ToolRegistry::namespace_owners`）裁决，那是**运行时**的事实，不是名字
/// 语法能表达的规则 —— 放在这里只会让语法层假装知道一些它不知道的事。
///
/// 复用 [`is_valid_namespace`]：这条规则的**唯一理由**是保证内部名
/// `a.b` → API 名 `a_b` 的转换是单射的（命名空间禁下划线），插件命名空间和内置
/// 命名空间必须遵守同一条规则，不能有两套。
pub fn is_valid_plugin_id(s: &str) -> bool {
    is_valid_namespace(s)
}

/// `instance_id`：`^[a-zA-Z0-9_-]{1,64}$`。
///
/// 与工具名不同，实例 ID **不参与**内部名到 API 名的转换（实例是运行时概念，
/// 不进工具命名空间），所以允许下划线、也不对点号有额外要求 —— 但仍禁点号，
/// 保持与其它标识符一致，避免日志里出现歧义。
pub fn is_valid_instance_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

// 命名约束（`is_valid_namespace` / `is_valid_local_name` / `is_valid_group`）
// 定义在 `names` 模块里并在此再导出，见文件头。

// ── 连接关闭码 ────────────────────────────────────────────────────────────

pub mod close_code {
    /// 正常关闭（插件主动下线）
    pub const NORMAL: u16 = 1000;
    /// 协议错误：`protocol_version` 不符、消息不合法、超出体积上限
    pub const PROTOCOL_ERROR: u16 = 4400;
    /// 鉴权失败
    pub const UNAUTHORIZED: u16 = 4401;
    /// `(plugin_id, instance_id)` 被同身份的更新连接顶替
    pub const REPLACED: u16 = 4409;
}

// ── 方法名 ────────────────────────────────────────────────────────────────
//
// 放在常量里而不是散落的字符串字面量，避免两侧对不上时静默失败。

pub mod method {
    // 插件 → 系统
    pub const HELLO: &str = "hello";
    pub const REGISTER: &str = "register";
    pub const STATE_UPDATE: &str = "state.update";
    pub const INSTANCE_UPDATE: &str = "instance.update";
    pub const BYE: &str = "bye";
    // 系统 → 插件
    pub const INVOKE: &str = "invoke";
    pub const STATE_GET: &str = "state.get";
    /// 问工具「假如执行会怎样」，但不执行。参数与 `invoke` 相同，应答复用
    /// [`InvokeResult`]：`result` 是给卡片看的一行摘要，
    /// `render` 是给沙箱 iframe 渲染的 HTML 视图。
    ///
    /// **必须无副作用**：系统可能在用户最终拒绝之前调用它，也可能调用完之后
    /// 因为插件离线而永远不调用 `invoke`。业务上「无法预览」用 `ok: false`
    /// 表达，与 `invoke` 的失败语义不同 —— 调用方把它当作「没有预览」，
    /// 而不是错误。
    pub const PREVIEW: &str = "preview";
}

// ── 消息信封 ──────────────────────────────────────────────────────────────
//
// 两个方向共用同一套信封；`id` 的有无区分请求与通知。
// `id` 由发起方生成，只在**该方向内**唯一 —— 两端各自计数即可，不必全局唯一。

/// 插件发来的**带 `method`** 的帧 —— 请求（有 `id`）或通知（无 `id`）。
#[derive(Debug, Clone, Deserialize)]
pub struct Incoming {
    #[serde(default)]
    pub id: Option<String>,
    pub method: String,
    /// 按 `method` 决定形状，分派时再反序列化成具体类型。
    #[serde(default)]
    pub params: Value,
}

impl Incoming {
    /// 通知（无 `id`）不应回响应。
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}

/// 系统发往插件的请求。与 [`Incoming`] 是同一个信封的另一个方向。
#[derive(Debug, Clone, Serialize)]
pub struct SystemRequest<'a> {
    pub id: &'a str,
    pub method: &'a str,
    pub params: Value,
}

/// 插件对系统请求的**成功**响应：只有 `id` 和 `result`，**没有 `method`**。
///
/// `result` 刻意不加 `#[serde(default)]`：它必须存在，否则无法把
/// `{id, error}` 那种失败帧区分出来（见 [`Frame`]）。
#[derive(Debug, Clone, Deserialize)]
pub struct ResponseFrame {
    pub id: String,
    pub result: Value,
}

/// 插件对系统请求的**失败**响应，形状与 [`Failure`] 相同、方向相反。
#[derive(Debug, Clone, Deserialize)]
pub struct FailureFrame {
    pub id: String,
    pub error: PluginError,
}

/// 连接上收到的任意一帧。
///
/// 三种形状靠**字段的有无**判别，顺序不能换：
///
/// * [`Frame::Call`] 要 `method` —— 响应帧没有它，所以永远不会被误吞
/// * [`Frame::Response`] 要 `result` —— 失败帧只有 `error`，所以落在下一个分支
/// * [`Frame::Failure`] 只要 `error`（字段可缺省），因此必须排最后 ——
///   否则它会把所有带 `id` 的帧都吃掉
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Frame {
    Call(Incoming),
    Response(ResponseFrame),
    Failure(FailureFrame),
}

/// 成功响应。
#[derive(Debug, Clone, Serialize)]
pub struct Success {
    pub id: String,
    pub result: Value,
}

/// 失败响应（**协议层**错误）。
///
/// 注意与业务失败的区别：业务失败是 `Success` 里装一个 `{ok: false}`，
/// 因为业务错误信息要原样交给 LLM，不能和协议故障混在一起。
#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub id: String,
    pub error: ProtocolError,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolError {
    pub code: ProtocolErrorCode,
    pub message: String,
}

impl ProtocolError {
    pub fn new(code: ProtocolErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProtocolErrorCode {
    /// `plugin_id` 不是合法命名空间，或占用了内置命名空间
    InvalidPluginId,
    /// `instance_id` 不符合约束
    InvalidInstanceId,
    /// 工具名或状态 key 不符合约束
    InvalidLocalName,
    /// `protocol_version` 与系统不符
    ProtocolVersionMismatch,
    /// `method` 不认识
    UnknownMethod,
    /// `params` 结构不对
    InvalidParams,
    /// 首条消息不是 `hello`，或尚未 `hello` 就发了别的
    NotHelloed,
    /// 系统内部错误
    Internal,
}

// ── 插件 → 系统：参数 ─────────────────────────────────────────────────────
//
// 全部使用**owned** 类型（`String` 而非 `&str`）：下行请求要被塞进 mpsc 队列
// 异步发送，必须 `'static`，借用型参数到那时会很难受。这点与 v1 不同。

/// `hello`（每连接一次，必须是首条消息）。
#[derive(Debug, Clone, Deserialize)]
pub struct HelloParams {
    pub protocol_version: String,
    /// 插件**类型**，如 `editor`。
    pub plugin_id: String,
    /// 插件**实例**，如 `tab-8f3a1c`。
    pub instance_id: String,
    /// 给人看的实例名，如 `a.ts`。可在运行时通过 `instance.update` 改。
    #[serde(default)]
    pub label: String,
    /// 插件自身版本，仅用于运维列表。
    #[serde(default)]
    pub version: String,
}

/// `register`（幂等，可重复调用）。
///
/// **不携带 `plugin_id`** —— 身份来自连接的 `hello`，因此不存在「请求体里的 id
/// 与连接对不上」这种歧义（v1 的注册请求里要带 `plugin_id`）。
#[derive(Debug, Clone, Deserialize)]
pub struct RegisterParams {
    #[serde(default)]
    pub tools: Vec<PluginToolDef>,
    #[serde(default)]
    pub states: Vec<StateDef>,
}

/// 插件声明的单个工具。`name` 是**局部名**，系统会拼成 `<namespace>.<name>`。
///
/// 工具是**类型级**的：不按实例展开，实例在调用时由会话绑定决定。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginToolDef {
    /// 局部名，须匹配 `^[a-zA-Z0-9_-]+$`（禁 `.`）
    pub name: String,
    /// 可选：工具名里的命名空间前缀。未提供时取连接的 `plugin_id`。
    ///
    /// 存在的理由是**一条连接可以拥有多个命名空间**：一个本地环境客户端既要提供
    /// `fs.*` 又要提供 `web.*`，而它的 `plugin_id` 只能是其中一个。命名空间与
    /// `plugin_id` 因此是**两个独立的键** —— 前者只决定工具名，后者才是连接、
    /// 会话绑定和状态的键。
    ///
    /// 声明成既有的内置命名空间（如 `fs`）是合法的：内置工具已经全部下沉到插件。
    /// 一个命名空间在同一时刻只能属于一个插件，冲突会被整条拒绝。
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub chinese_name: String,
    /// 可选的面板分组，形如 `"文本编辑.插入"`。空 = 未声明。
    ///
    /// **`serde(default)` 是必需的**：清单以 JSONB 落进 `plugins` 表
    /// （见 `PluginManifest`），加上这个字段之前写入的记录没有它，
    /// 靠默认值才能照常反序列化 —— 因此**不需要 DB 迁移**。
    #[serde(default)]
    pub group: String,
    /// **发给 LLM 看的**，直接决定 LLM 会不会正确调用
    pub description: String,
    /// 参数的 JSON Schema
    pub parameters: Value,
    /// 可选：工具参数的沙箱视图 HTML 模板。系统会把该调用的 `input` 作为数据
    /// 注入，在沙箱 iframe 内渲染。未提供时前端回退到通用 JSON 展示。
    #[serde(default)]
    pub view_html: Option<String>,
    /// 可选：工具参数的**单行纯文本**模板（`{{ path }}` 插值），用在消息历史里
    /// 工具卡收起时显示一句摘要。与 `view_html` 不同，它是纯文本、前端按文本渲染
    /// （自动转义），因此可以安全地由插件提供。未提供时前端只显示工具名。
    #[serde(default)]
    pub params_text: Option<String>,
    /// 可选：声明本工具支持 `preview` 方法，即「执行前先算出会发生什么」。
    ///
    /// 只有需要审批的工具才有意义 —— 系统**只对 `auto_run: false` 且声明了预览的
    /// 工具**发起 `preview` 调用，其余一律跳过，老插件因此完全不受影响。
    ///
    /// 为什么是显式声明而不是「每次都试一下」：试错会把 10 秒超时白白加在每一张
    /// 审批卡片上，而绝大多数工具并不需要预览。
    #[serde(default)]
    pub preview: Option<bool>,
    /// 审批权归谁：`host`（缺省，宿主弹卡片）或 `plugin`（插件自己审）。
    ///
    /// 策略链永远是第一道闸，这个字段只决定「谁来问用户」，不决定「能不能做」。
    #[serde(default)]
    pub approval: ApprovalMode,
    /// 本工具 `invoke` 的最长耗时（毫秒）。缺省用 `DEFAULT_INVOKE_TIMEOUT_MS`。
    ///
    /// 给「审批在插件内部完成、要等用户点按钮」的工具用 —— 它们可能要挂几分钟，
    /// 30 秒会被宿主提前判超时。别写 0。
    #[serde(default)]
    pub invoke_timeout_ms: Option<u64>,
}

/// 工具的审批权归属。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    /// 宿主弹审批卡片（缺省）。
    #[default]
    Host,
    /// 插件自己审：宿主不预览、不弹卡片，直接 `invoke` 并等它返回。
    Plugin,
}

impl PluginToolDef {
    /// 本工具最终挂在哪个命名空间下：声明了就用自己的，否则回落到 `plugin_id`。
    ///
    /// 「缺省回落到 plugin_id」这条规则**只在这里定义一次**：工具名的拼装
    /// （建 `PluginTool`）、注册应答里的完整名、被拒条目的报错文案，三处都得
    /// 一致 —— 各写一遍的话，插件作者会看到应答里一个名字、实际注册成另一个。
    pub fn namespace_or<'a>(&'a self, plugin_id: &'a str) -> &'a str {
        match self.namespace.as_deref() {
            Some(ns) if !ns.is_empty() => ns,
            _ => plugin_id,
        }
    }
}

/// 插件声明的单个**状态**描述符。`key` 是局部名，完整名是 `<plugin_id>.<key>`。
///
/// 状态与工具的区别：工具是**动作**（LLM 发起、结果进消息历史），
/// 状态是**观察**（用户勾选、值注入本次请求的上下文、不进历史）。详见协议文档第 8 节。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDef {
    /// 局部名，须匹配 `^[a-zA-Z0-9_-]+$`（禁 `.`）
    pub key: String,
    #[serde(default)]
    pub chinese_name: String,
    /// **给 LLM 看的**，决定模型能不能理解这个状态意味着什么
    pub description: String,
    /// 值的 JSON Schema。**只用于面板展示和排错**，系统不强制校验。
    pub schema: Value,
    /// 可选：面板里展示该值的 HTML 模板。与工具视图一样**走沙箱 iframe**。
    #[serde(default)]
    pub view_html: Option<String>,
}

/// `state.update`（通知，无 `id`）：插件主动推送状态快照。
///
/// 系统把值缓存为**兜底快照**：前端面板可以显示实时值；`state.get` 超时或失败时
/// 用它兜底。因此插件**不推也能工作**，推了体验更好。
#[derive(Debug, Clone, Deserialize)]
pub struct StateUpdateParams {
    /// **只包含本次变化的 key**，系统按 key 覆盖合并。推 `null` 表示删除该值。
    #[serde(default)]
    pub values: HashMap<String, Value>,
}

/// `instance.update`（通知，无 `id`）：更新实例的展示名。
///
/// 文件从 `a.ts` 切到 `b.ts` 时调用，让面板上的名字跟着变。
/// `instance_id` 不变 —— 它是身份，`label` 只是显示。
#[derive(Debug, Clone, Deserialize)]
pub struct InstanceUpdateParams {
    #[serde(default)]
    pub label: String,
}

// ── 插件 → 系统：对下行请求的响应 ─────────────────────────────────────────

/// `invoke` 的响应。
///
/// 语义约定（与 v1 一致）：**业务失败用 `{ok: false}`**（LLM 会看到 message 并可
/// 据此重试），协议/内部异常才用 [`Failure`]。
#[derive(Debug, Clone, Deserialize)]
pub struct InvokeResult {
    #[serde(default)]
    pub ok: bool,
    /// 回给 LLM 的文本。`ok` 为真时必填（可为空串）。
    #[serde(default)]
    pub result: Option<String>,
    /// 结果的自定义视图。`kind` 目前只支持 `"view"`；无法识别时会被忽略，
    /// 只损失富渲染、不影响工具结果本身。
    #[serde(default)]
    pub render: Option<Value>,
    #[serde(default)]
    pub error: Option<PluginError>,
}

/// `state.get` 的响应。
#[derive(Debug, Clone, Deserialize)]
pub struct StateGetResult {
    #[serde(default)]
    pub ok: bool,
    /// 缺失或为 `null` 的 key 表示「此刻没有值」，系统会把它标注为不可用。
    #[serde(default)]
    pub values: HashMap<String, Value>,
    #[serde(default)]
    pub error: Option<PluginError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PluginError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
}

// ── 系统 → 插件：参数 ─────────────────────────────────────────────────────

/// `invoke` 的参数。
///
/// 实现 `Deserialize` 是为了让**同一个语言的另一端**（`clients/host-tools`）能直接
/// 用它解析下行帧。JS/Python 两个 SDK 各自重实现这套类型是因为跨语言；Rust 这一侧
/// 再抄一份必然漂移。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeParams {
    /// 工具的**局部名**（`insert_text`），不是完整名。
    pub tool: String,
    pub input: Value,
    pub context: InvokeContext,
    /// 单次调用超时（毫秒）。v2 里随每次调用下发，不再是注册时声明一次。
    pub timeout_ms: u64,
}

/// 工具调用的上下文。
///
/// 四个字段**总是带全**，供插件做日志、幂等（用 `tool_use_id` 去重）、审计。
/// 插件完全可以不读它。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeContext {
    pub session_id: String,
    pub tool_use_id: String,
    pub plugin_id: String,
    /// 一定等于该连接 `hello` 里声明的实例 —— 系统只会把调用发给会话**绑定的那个实例**。
    pub instance_id: String,
}

/// `state.get` 的参数。
#[derive(Debug, Clone, Serialize)]
pub struct StateGetParams {
    /// 局部 key，且**一定是该插件 `register` 里声明过的**。
    ///
    /// 注意**没有 `session_id`**：状态的作用域是**实例**而不是会话，而系统只会向
    /// 会话所绑定的那个实例发问，所以实例自己就知道该返回什么。
    pub keys: Vec<String>,
}

// ── 系统 → 插件：响应 ─────────────────────────────────────────────────────

/// `hello` 的响应。
#[derive(Debug, Clone, Serialize)]
pub struct HelloResult {
    pub ok: bool,
    pub plugin_id: String,
    pub instance_id: String,
}

/// `register` 的响应。
///
/// 条目级失败（名字非法、API 名冲突）不会让整个注册失败，而是逐条记入 `rejected`，
/// 让插件作者能立刻看到问题。
#[derive(Debug, Clone, Serialize)]
pub struct RegisterResult {
    pub ok: bool,
    /// 注册成功的**完整名**，如 `editor.insert_text`、`editor.cursor`
    pub registered: Vec<String>,
    pub rejected: Vec<RejectedItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RejectedItem {
    pub name: String,
    pub reason: String,
}

// ── 测试 ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_id_accepts_any_valid_namespace() {
        assert!(is_valid_plugin_id("editor"));
        assert!(is_valid_plugin_id("my-tools"));
        assert!(is_valid_plugin_id("k8s2"));
        // `fs` / `web` 现在是**普通命名空间** —— 内置工具已全部下沉到客户端，
        // 而客户端的 `plugin_id` 就是 `host`，它要提供 `fs.*` 和 `web.*`。
        // 谁占用哪个命名空间由注册时的归属检查裁决，不看名字。
        assert!(is_valid_plugin_id("fs"));
        assert!(is_valid_plugin_id("web"));
        // 命名空间禁下划线与点号（保证 API 名转换单射）
        assert!(!is_valid_plugin_id("my_tools"));
        assert!(!is_valid_plugin_id("my.tools"));
        assert!(!is_valid_plugin_id("Editor"));
        assert!(!is_valid_plugin_id("-editor"));
        assert!(!is_valid_plugin_id(""));
    }

    #[test]
    fn instance_id_allows_underscore_but_not_dot() {
        assert!(is_valid_instance_id("tab-8f3a1c"));
        assert!(is_valid_instance_id("tab_1"));
        assert!(is_valid_instance_id("a"));
        // 禁点号，保持与其它标识符一致
        assert!(!is_valid_instance_id("tab.1"));
        assert!(!is_valid_instance_id(""));
        assert!(!is_valid_instance_id(&"a".repeat(65)));
        assert!(is_valid_instance_id(&"a".repeat(64)));
    }

    #[test]
    fn notification_has_no_id() {
        let n: Incoming =
            serde_json::from_str(r#"{"method":"state.update","params":{"values":{}}}"#).unwrap();
        assert!(n.is_notification());

        let r: Incoming = serde_json::from_str(r#"{"id":"c-1","method":"hello","params":{}}"#).unwrap();
        assert!(!r.is_notification());
    }

    #[test]
    fn bye_may_omit_params() {
        let m: Incoming = serde_json::from_str(r#"{"id":"c-3","method":"bye"}"#).unwrap();
        assert_eq!(m.method, method::BYE);
        assert_eq!(m.params, Value::Null);
    }

    #[test]
    fn hello_deserializes_with_optional_fields_defaulted() {
        let p: HelloParams = serde_json::from_value(serde_json::json!({
            "protocol_version": "2",
            "plugin_id": "editor",
            "instance_id": "tab-1"
        }))
        .unwrap();
        assert_eq!(p.plugin_id, "editor");
        assert_eq!(p.label, "");
        assert_eq!(p.version, "");
    }

    #[test]
    fn register_response_shape_matches_spec() {
        let r = RegisterResult {
            ok: true,
            registered: vec!["editor.insert_text".into()],
            rejected: vec![RejectedItem { name: "editor.bad.name".into(), reason: "…".into() }],
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["registered"][0], "editor.insert_text");
        assert_eq!(v["rejected"][0]["name"], "editor.bad.name");
        // v2 的注册响应不再回带 plugin_id（身份来自连接）
        assert!(v.get("plugin_id").is_none());
    }

    #[test]
    fn invoke_params_carry_timeout_and_instance() {
        let p = InvokeParams {
            tool: "insert_text".into(),
            input: serde_json::json!({ "text": "hi" }),
            context: InvokeContext {
                session_id: "s".into(),
                tool_use_id: "t".into(),
                plugin_id: "editor".into(),
                instance_id: "tab-1".into(),
            },
            timeout_ms: DEFAULT_INVOKE_TIMEOUT_MS,
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["tool"], "insert_text");
        assert_eq!(v["timeout_ms"], 30_000);
        assert_eq!(v["context"]["instance_id"], "tab-1");
    }

    #[test]
    fn state_get_params_have_no_session_id() {
        let p = StateGetParams { keys: vec!["cursor".into()] };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["keys"][0], "cursor");
        // 状态作用域是实例，不是会话 —— 这条断言是防止将来有人"顺手"加回来
        assert!(v.get("session_id").is_none());
    }

    #[test]
    fn protocol_error_code_serializes_screaming_snake() {
        let e = ProtocolError::new(ProtocolErrorCode::InvalidPluginId, "…");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["code"], "INVALID_PLUGIN_ID");
    }

    #[test]
    fn invoke_result_tolerates_business_failure() {
        let r: InvokeResult = serde_json::from_value(serde_json::json!({
            "ok": false,
            "error": { "code": "READONLY", "message": "文件只读" }
        }))
        .unwrap();
        assert!(!r.ok);
        assert_eq!(r.error.unwrap().code, "READONLY");
    }

    /// 响应帧不带 `method`，靠**字段的有无**判别三种形状，顺序不能换。
    /// 这几条断言就是那个顺序的护栏。
    #[test]
    fn frame_discriminates_by_presence_of_fields() {
        // 带 method → 调用/通知
        let f: Frame =
            serde_json::from_str(r#"{"id":"c-1","method":"register","params":{}}"#).unwrap();
        assert!(matches!(f, Frame::Call(ref c) if c.method == method::REGISTER));

        // 无 id 的 method 帧是通知
        let f: Frame = serde_json::from_str(r#"{"method":"state.update"}"#).unwrap();
        assert!(matches!(f, Frame::Call(ref c) if c.is_notification()));

        // 有 result 无 method → 成功响应
        let f: Frame = serde_json::from_str(r#"{"id":"s-1","result":{"ok":true}}"#).unwrap();
        assert!(matches!(f, Frame::Response(r) if r.id == "s-1" && r.result["ok"] == true));

        // 有 error 无 result → 失败响应。
        // 这条最关键：`Failure` 的 error 字段可缺省，若它排在 `Response` 前面，
        // 就会把上面那种成功响应也一并吞掉。
        let f: Frame =
            serde_json::from_str(r#"{"id":"s-2","error":{"code":"READONLY","message":"只读"}}"#)
                .unwrap();
        match f {
            Frame::Failure(r) => {
                assert_eq!(r.id, "s-2");
                assert_eq!(r.error.code, "READONLY");
            }
            other => panic!("应判为失败响应，实际是 {other:?}"),
        }
    }

    /// 下行请求的信封形状：`{id, method, params}`，与上行帧共用同一套字段名。
    #[test]
    fn system_request_serializes_with_id_method_params() {
        let r = SystemRequest {
            id: "s-7",
            method: method::STATE_GET,
            params: serde_json::json!({ "keys": ["cursor"] }),
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["id"], "s-7");
        assert_eq!(v["method"], "state.get");
        assert_eq!(v["params"]["keys"][0], "cursor");
    }

    #[test]
    fn state_update_null_means_delete() {
        let p: StateUpdateParams =
            serde_json::from_value(serde_json::json!({ "values": { "cursor": null, "sel": {"a":1} } }))
                .unwrap();
        assert!(p.values["cursor"].is_null());
        assert_eq!(p.values["sel"]["a"], 1);
    }
}
