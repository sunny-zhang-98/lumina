use crate::tools::ToolRender;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// ── Anthropic API 类型定义 ──────────────────────────────────────────────────
// 与 Anthropic Messages API 对齐的消息格式，支持文本、思考、工具调用等混合内容

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicMessage {
    pub role: String,
    pub content: Vec<ContentBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "thinking")]
    Thinking { thinking: String, signature: String },
    #[serde(rename = "redacted_thinking")]
    RedactedThinking { data: String },
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: Value,
        /// 经 `tool.invoke` 间接调用时为 `true`。
        ///
        /// **不发给 LLM**（`skip`）：模型不需要知道自己上一轮是直接调还是
        /// 经元工具调的，带上去反而污染上下文。它只落库，给前端历史打
        /// 「↳ 经元工具」标记；resume 时由 `agent::message` 手工还原。
        #[serde(default, skip)]
        via_invoke: bool,
    },
    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        content: ToolResultContent,
        /// 工具**未成功执行**（被拒 / 报错）时为 `true`。
        ///
        /// Anthropic 靠它区分「工具失败了」与「工具成功返回了这串文本」——
        /// 不设的话，拒绝会被模型当成一次正常返回，于是它只会换个工具继续试。
        /// 正常结果保持 `false`，序列化时该字段被跳过。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_error: bool,
    },
    /// 用户发来的图片，以及工具回给模型的图片。**只在出站（发给 API）时构造**。
    ///
    /// DB 里存的是 `{type:image, asset_id, media_type, w, h}`，没带 base64；
    /// `convert_messages` 读文件、编码后才有这一个块。**不要**用它去反序列化
    /// 落库内容，两者字段不同。
    #[serde(rename = "image")]
    Image { source: ImageSource },
    #[serde(other)]
    UnknownBlock,
}

/// `tool_result` 的 `content`：既可以是纯文本，也可以是块数组（文本 + 图片）。
///
/// 用 `untagged` 是因为 API 侧本来就不带类型标记 —— 它是一个裸字符串或裸数组。
/// 顺序有意义：`Text` 在前，字符串会先命中它；数组命中 `Blocks`。
///
/// ⚠️ 这是**出站形态**（`Blocks` 里的图是 base64）。落库形态是
/// `{type:image, asset_id, ...}`，由 `agent::tool_exec::store_outcome` 单独产出。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolResultContent {
    Text(String),
    Blocks(Vec<TOutputBlock>),
}

/// `tool_result` 块数组里允许出现的块。**只有文本和图片** —— Anthropic 不接受
/// 在工具结果里塞 `tool_use` / `thinking`。
///
/// ⚠️ 这是**出站形态**（图片是 base64），只用于拼发给 API 的请求。
/// 落库形态是 `{type:image, asset_id, ...}`，两者由 `agent::tool_exec` 分别产出
/// —— 同一个类型不能既装 asset_id 又装 base64，否则序列化出去必然是错的其中一种。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TOutputBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { source: ImageSource },
}

/// 图片的数据源。目前只支持 base64 —— Anthropic 的 `url` 型源，
/// DeepSeek 兼容层不保证支持，接了也是给自己挖坑。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ImageSource {
    #[serde(rename = "base64")]
    Base64 { media_type: String, data: String },
}

/// 系统提示的一个块。
///
/// Anthropic 的 `system` 既接受字符串、也接受块数组。这里用数组是为了以后能按块
/// 拼接 —— 当前只有静态的角色提示一块。
///
/// 顺序是有意的 —— 将来要开 prompt caching（`cache_control`）时，只需在静态块
/// 尾部打标记，后面每轮变化的内容不会让前面的缓存整体失效。目前代码库里
/// 还没有任何缓存标记，但把块切开是开缓存的前提，先切好不必再动调用方。
#[derive(Debug, Clone, Serialize)]
pub struct SystemBlock {
    /// 恒为 `"text"`，固定值是为了让块类型可扩展时不必改调用方
    #[serde(rename = "type")]
    pub(crate) block_type: &'static str,
    pub(crate) text: String,
}

impl SystemBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            block_type: "text",
            text: text.into(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct AnthropicRequest<'a> {
    pub(crate) model: String,
    pub(crate) max_tokens: u32,
    pub(crate) messages: &'a [AnthropicMessage],
    pub(crate) tools: &'a [Value],
    pub(crate) stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) system: Option<&'a [SystemBlock]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) thinking: Option<ThinkingConfig>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub(crate) enum ThinkingConfig {
    #[serde(rename = "enabled")]
    Enabled { budget_tokens: u32 },
    #[serde(rename = "disabled")]
    Disabled,
}

/// 上游一次 LLM 调用的 token 用量。
///
/// 字段全部带 `#[serde(default)]`：provider 之间差异很大，缺字段按 0 算，
/// 绝不因为少一个数字就让**整条流**解析失败（那会连带把回答也弄丢）。
///
/// 口径（对 DeepSeek 的 Anthropic 兼容层实测确认）：`input_tokens` 与
/// `cache_read_input_tokens` **互斥**，后者不含在前者里。所以总消耗是四者
/// **相加**，不是「取其一」—— 漏掉缓存项会让长会话的总数显著偏低
/// （实测：命中缓存后 input 从 250 掉到 122，那 128 挪进了 cache_read）。
/// 真 Anthropic 同一口径。合计由前端求和，后端只负责如实透传这四个数。
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct TokenUsage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
}

impl TokenUsage {
    /// 用一份新的快照覆盖自己，**只覆盖非零字段**。
    ///
    /// `message_delta` 里带的是完整快照（实测确认），但各 provider 报的字段集
    /// 不一定齐 —— 用「非零才覆盖」而不是整体赋值，是为了让缺失的字段退回
    /// `#[serde(default)]` 的 0 时**不会把 `message_start` 已经填好的值抹掉**。
    /// usage 是单调累加量、0 只表示「没报」，所以这个合并规则是安全的。
    pub fn merge(&mut self, other: &TokenUsage) {
        if other.input_tokens > 0 {
            self.input_tokens = other.input_tokens;
        }
        if other.output_tokens > 0 {
            self.output_tokens = other.output_tokens;
        }
        if other.cache_read_input_tokens > 0 {
            self.cache_read_input_tokens = other.cache_read_input_tokens;
        }
        if other.cache_creation_input_tokens > 0 {
            self.cache_creation_input_tokens = other.cache_creation_input_tokens;
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
#[allow(dead_code)]
pub(crate) enum SseData {
    #[serde(rename = "message_start")]
    MessageStart { message: MessageStartInfo },
    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        index: u32,
        content_block: ContentBlockStart,
    },
    #[serde(rename = "content_block_delta")]
    ContentBlockDelta { index: u32, delta: Delta },
    #[serde(rename = "content_block_stop")]
    ContentBlockStop { index: u32 },
    #[serde(rename = "message_delta")]
    MessageDelta {
        delta: MessageDeltaInfo,
        /// ⚠️ `usage` 是 `delta` 的**兄弟**，不在 `delta` 里面 ——
        /// 真实载荷长这样：
        /// `{"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{...}}`
        /// 曾按 Anthropic 文档的直觉把它声明进 `MessageDeltaInfo`，结果
        /// `output_tokens` 恒为 0（`stream::tests` 抓到的）。
        #[serde(default)]
        usage: Option<TokenUsage>,
    },
    #[serde(rename = "message_stop")]
    MessageStop,
    #[serde(rename = "ping")]
    Ping,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ContentBlockStart {
    #[serde(rename = "type")]
    pub(crate) block_type: String,
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) input: Value,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum Delta {
    #[serde(rename = "text_delta")]
    TextDelta { text: String },
    #[serde(rename = "input_json_delta")]
    InputJsonDelta { partial_json: String },
    #[serde(rename = "thinking_delta")]
    ThinkingDelta { thinking: String },
    #[serde(rename = "signature_delta")]
    SignatureDelta { signature: String },
    #[serde(other)]
    Unknown,
}

/// `message_start` 里那条完整 message 对象。**只声明我们用得上的字段** ——
/// 其余（id / role / content / model ...）serde 默认忽略。
///
/// 这里以前是裸的 `serde_json::Value`，`usage` 就躺在里面但没人读，
/// 于是每次调用的用量被静默丢掉。
#[derive(Debug, Deserialize)]
pub(crate) struct MessageStartInfo {
    #[serde(default)]
    pub(crate) usage: TokenUsage,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MessageDeltaInfo {
    pub(crate) stop_reason: Option<String>,
}

// ── SSE 事件（发送给前端）─────────────────────────────────────────────────
// 这是前后端通信的核心协议，每个事件对应前端的一种 UI 更新

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum SseEvent {
    #[serde(rename = "session")]
    #[allow(dead_code)]
    Session { session_id: String },
    #[serde(rename = "message_start")]
    MessageStart { message_id: String },
    #[serde(rename = "thinking")]
    Thinking { thinking: String },
    #[serde(rename = "text_delta")]
    TextDelta { text: String },
    #[serde(rename = "tool_call")]
    ToolCall {
        id: String,
        name: String,
        input: Value,
        /// 这次调用是模型经 `tool.invoke` 转出来的（已展开成内层工具）。
        /// 前端据此在卡片上加「↳」，让用户看得出不是直接调用。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        via_invoke: bool,
    },
    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        /// 结果的文本视图。**图不在这里** —— 图片以 `images` 单独发，前端拼起来渲染。
        /// 这样 Eventsource / WS 的文本载荷不会因为 base64 而膨胀几十倍。
        content: String,
        /// 工具结果里附带的图片（`fs.read_image` 等）。空数组时字段被跳过。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ImagePayload>,
        /// 结果型富渲染描述符（如插件的自定义视图）。缺省时前端回退到 `tpl.result` 模板。
        #[serde(skip_serializing_if = "Option::is_none")]
        render: Option<ToolRender>,
        /// 工具**未成功执行**（被拒 / 中断）时为 `true`。前端据此把该工具显示为
        /// 「已拒绝」而非「已确认」。正常结果保持 `false`，序列化时跳过该字段。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_error: bool,
        /// 真正干活的工具名。只有元工具（`tool.invoke`）会填 —— 前端拿它渲染
        /// 卡片（参数模板 / 插件视图 / 标题）。缺省时用外层 `tool_use` 的名字。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display_name: Option<String>,
    },
    #[serde(rename = "tool_approval_required")]
    ToolApprovalRequired {
        message_id: String,
        id: String,
        name: String,
        input: Value,
        /// ① 步 `preview` 拿到的**预览数据**（纯 JSON）。前端拿它配
        /// `ToolDef.tpl.preview` 渲染；没有模板就按 JSON 展示。
        ///
        /// 没有预览（工具没实现 / 插件离线 / 超时）时为 `None` —— 审批照常走，
        /// 卡片退回显示原始参数。
        ///
        /// **只在本次事件里存在** —— 预览不进 DB（工具历史里存的是原始参数，
        /// 效果是运行时的、可重新问工具要）。所以刷新页面后前端得重新取一次，
        /// 见 `GET /api/preview`。
        #[serde(skip_serializing_if = "Option::is_none")]
        preview_data: Option<Value>,
        /// 工具策略强制转人工时给出的理由（如「删除操作必须确认」）。
        /// 角色本来就需审批、或用户自己设成 ask 时为空。
        #[serde(skip_serializing_if = "Option::is_none")]
        policy_note: Option<String>,
        /// 危险操作（danger 策略命中 risky）。前端渲染红色警报卡片。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        danger: bool,
    },
    /// 这次审批**已经被某一侧决定了**（宿主点了按钮，或插件回了 `tool.approval`）。
    ///
    /// 双通道并行、先到先得 —— 这条事件让**另一侧**收起自己的卡片：
    /// 用户已经点过确认了，插件那边就别再弹了（反之亦然）。
    #[serde(rename = "tool_approval_settled")]
    ToolApprovalSettled {
        tool_use_id: String,
        approved: bool,
        /// 谁做的决定：`"host"`（宿主卡片）或 `"plugin"`（插件的 `tool.approval`）。
        by: String,
    },
    /// 插件实例上线 / 离线 / 改名。前端面板据此实时更新，不必轮询 `/api/plugins`。
    ///
    /// 载荷嵌在 `event` 字段里而不是摊平：`PluginStatusEvent` 是内部标记枚举
    /// （`kind` 区分三种），摊平和本枚举自己的 `type` 标记挤在同一层时
    /// serde 的 `flatten` 行为不可靠。多一层最省心。
    #[serde(rename = "plugin_status")]
    #[allow(dead_code)]
    PluginStatus {
        event: crate::plugins::manager::PluginStatusEvent,
    },
    /// 本轮因预算耗尽 / 异常而**明确停下** —— 与「正常答完」区分开。
    ///
    /// 存在的理由：`done` 只表示「流结束了」，它同时覆盖了「模型说完了」和
    /// 「模型被砍断了」。前端拿 `done` 无从分辨，只能表现成界面莫名不动。
    /// 这个事件把后一种情况单独标出来，让界面能给出「继续」的入口。
    #[serde(rename = "truncated")]
    Truncated {
        /// 命中的信任度档位 1..=5
        level: u8,
        /// 该档的输出上限，用于文案
        max_tokens: u32,
        /// 机器可读原因：`"max_tokens"` = 撞上档位上限；
        /// `"unknown"` = 流在没有任何 stop_reason 的情况下结束了
        reason: String,
    },
    /// **一次** LLM 调用的 token 用量（一个 agent loop 轮次里有几次工具往返
    /// 就有几条）。前端逐条累加，得到本会话的累计值。
    ///
    /// 发的是增量而不是后端算好的累计值：累计值前端在加载会话时已经从
    /// 每条消息的用量列求过和了，再让后端推一份「权威累计」就等于两份真相，
    /// 迟早对不上。
    ///
    /// 载荷摊平而不是嵌一层：字段名与上游 usage 同名，前端拿到的数就是
    /// provider 报的数，中间没有改名这一步可以出错。
    #[serde(rename = "usage")]
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        cache_read_input_tokens: u64,
        cache_creation_input_tokens: u64,
    },
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "error")]
    Error {
        message: String,
        /// 机器可读的错误分类。前端据此决定展示哪种引导 UI，而不是去解析 `message`。
        /// 旧前端忽略该字段。
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<ErrorCode>,
    },
}

/// 错误分类。前端按它决定「展示什么引导」，不靠文本匹配。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 401/403、authentication_error —— 去配 API Key
    ApiKey,
    /// 429、rate_limit_error
    RateLimit,
    /// 未知模型 / max_tokens / 模型不支持某能力
    ModelConfig,
    /// 连接不上（DNS / TLS / 拒绝连接）
    Network,
    /// 流读取中断、SSE 解析失败
    Stream,
    /// 其它（空响应、轮次上限、db 等）
    Unknown,
}

/// 发给前端的图片引用。**带 id 不带字节** —— 前端用 `assetUrl()` 去
/// `GET /api/assets/:id` 拿图，与用户发的图走完全一样的那条路。
///
/// 为什么不发 base64：一张 1568px 的 JPEG 编成 base64 约 400KB，走 WS 文本帧
/// 会把这一轮的载荷撑大上百倍，而且前端还得为 `data:` URL 单独写一套渲染。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImagePayload {
    pub asset_id: String,
    pub media_type: String,
    pub w: u32,
    pub h: u32,
}

// ── SOP配置（运行时使用）────────────────────────────────────────────────
// 从数据库角色表加载，包含 system prompt 和每个工具的 auto_run 设置。
// tool_auto_run 的 key 集合即为该角色的工具白名单。

#[derive(Debug, Clone)]
pub struct SopConfig {
    pub system_prompt: String,
    pub tool_auto_run: std::collections::HashMap<String, bool>,
    /// 每个工具挂的策略链：工具名 → (blacklist 链, whitelist 链)。不在表里的工具 = 链为空。
    pub tool_policies: std::collections::HashMap<String, crate::agent::policy::Chains>,
    /// 全局危险策略：与工具绑定无关，所有工具调用都先跑一遍。
    pub global_danger: Vec<crate::agent::policy::Policy>,
    /// 角色绑定的默认模型 ID（可选）
    pub default_model_id: Option<String>,
    /// 角色默认的工作模式。会话可以在 `sessions.mode_id` 里覆盖它。
    ///
    /// `None` = 没配 —— 那时路径 B（元工具间接调用）一律拒绝。
    pub mode_id: Option<uuid::Uuid>,
    /// 是否下发元工具的基础对（`tool.list` / `tool.detail`）。
    ///
    /// `true` 时它们**不受白名单影响**一律下发，且本身固定放行
    /// （见 `agent::tool_exec`）。业务工具仍要经 `tool.invoke` 走工作模式。
    pub meta_tools: bool,
    /// 是否额外下发 `tool.invoke`。依赖 `meta_tools`。
    pub enable_invoke: bool,
    /// 是否额外下发 `tool.request`。依赖 `meta_tools`。
    pub enable_request: bool,
}

/// 工作模式的运行时形态：`tool.invoke` 路径（路径 B）的放行策略。
///
/// 与 [`RoleConfig`] 的 `tool_auto_run` / `tool_policies` **互不叠加**：
/// 角色那套管「模型直接调白色单里的工具」，这套管「元工具间接调用的工具」。
#[derive(Debug, Clone, Default)]
pub struct ModeConfig {
    /// 模式名（`sop.yaml` 里 `modes.<id>.name`），原样报给模型。
    ///
    /// 运行期只有放行表，没有名字的话 `flow.get_mode` 就答不出
    /// 「当前是什么模式」。空串 = 没解析出来，调用方按「未命名」展示。
    pub name: String,
    /// 工具名 → 是否自动放行。不在表里 = 未授权（不做「默认放行」的猜测）。
    pub tool_auto_run: std::collections::HashMap<String, bool>,
    /// 工具名 → 黑白名单策略链。不在表里 = 链为空。
    pub tool_policies: std::collections::HashMap<String, crate::agent::policy::Chains>,
    /// 全局危险策略。**是全局的，不属于某个模式** —— 两条路径都跑同一份。
    /// 放在这里只是因为路径 B 的裁决需要它，不是因为它归这个模式。
    pub global_danger: Vec<crate::agent::policy::Policy>,
}

impl ModeConfig {}

impl SopConfig {
    /// 获取 auto_run 值，不在配置中的工具返回 None（视为未授权）
    pub fn auto_run_for(&self, name: &str) -> Option<bool> {
        self.tool_auto_run.get(name).copied()
    }

    /// 把工作模式合并进角色表（C 方案）：模式覆盖角色。
    /// 同名的 tool_auto_run / tool_policies 以模式为准；global_danger 也一并带过来 ——
    /// 它由 `load_mode` 算出（DB ∪ 当前 SOP），`sop_config` 建 RoleConfig 时留空，
    /// 不在这里拷过去，运行期就一条危险策略都跑不到。
    ///
    /// 注意：这是**就地合并**。请对副本调用（见 loop 里的 `effective`），
    /// 否则每轮累积会残留上一轮模式的工具。
    pub fn merge_mode(&mut self, mode: &ModeConfig) {
        for (k, v) in &mode.tool_auto_run {
            self.tool_auto_run.insert(k.clone(), *v);
        }
        for (k, v) in &mode.tool_policies {
            self.tool_policies.insert(k.clone(), v.clone());
        }
        self.global_danger = mode.global_danger.clone();
    }
}

// ── LLM 客户端 ────────────────────────────────────────────────────────────
// 封装对 Anthropic 兼容 API（如 DeepSeek）的 HTTP 调用，支持流式和非流式两种模式

/// 带分类的错误。`message` 给人看，`code` 给程序判断。
#[derive(Debug, Clone)]
pub struct AgentError {
    pub code: ErrorCode,
    pub message: String,
}

impl AgentError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    /// 没有更具体的分类时用：`unknown` + 原因原文。
    pub fn unknown(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unknown, message)
    }
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// 让 `?` 能直接接老的 `String` 错误（db、session not found 之类）。
impl From<String> for AgentError {
    fn from(s: String) -> Self {
        Self::unknown(s)
    }
}

/// 从 HTTP 状态码 + 响应体判定分类。
///
/// 先认响应体里的 `error.type`（Anthropic 风格），比状态码精确 —— 同样是 400，
/// max_tokens 超限和鉴权失败的处置完全不同。
///
/// 400 只认「用户能在设置页修掉」的那几种（max_tokens 超限、模型不支持某能力）：
/// 别的 400 多半是请求体本身的问题，给个「去改配置」的按钮只会把人带偏。
fn classify_http_error(status: u16, body: &str) -> ErrorCode {
    if body.contains("authentication_error") || body.contains("permission_error") {
        return ErrorCode::ApiKey;
    }
    if body.contains("rate_limit_error") {
        return ErrorCode::RateLimit;
    }
    match status {
        401 | 403 => ErrorCode::ApiKey,
        429 => ErrorCode::RateLimit,
        400 if body.contains("max_tokens") || body.contains("image") => ErrorCode::ModelConfig,
        _ => ErrorCode::Unknown,
    }
}

#[derive(Debug, Clone)]
pub struct LlmClient {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
    model: String,
}

impl LlmClient {
    pub fn new(api_key: String, base_url: String, model: String) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            base_url,
            model,
        }
    }

    /// 本 client 绑定的模型 ID。给「这个模型支持图片吗」这类判断用。
    pub fn model(&self) -> &str {
        &self.model
    }

    /// 流式请求：返回一个 SSE 事件流，每条事件都是一个 ContentBlockStart/Delta/MessageStop
    /// 使用 futures::stream::unfold 将字节流解析为结构化的 SseData 事件
    pub async fn chat_stream(
        &self,
        messages: &[AnthropicMessage],
        tools: &[Value],
        system: Option<&[SystemBlock]>,
        thinking: Option<ThinkingConfig>,
        max_tokens: u32,
    ) -> Result<
        std::pin::Pin<Box<dyn futures::Stream<Item = Result<SseData, String>> + Send>>,
        AgentError,
    > {
        use futures::StreamExt;

        // 构建流式请求
        let req = AnthropicRequest {
            model: self.model.clone(),
            max_tokens,
            messages,
            tools,
            stream: true,
            system,
            thinking,
        };

        let resp = self
            .client
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&req)
            .send()
            .await
            .map_err(|e| {
                // 只有「连不上 / 超时」才算 Network：其余（如请求体序列化失败）
                // 归 unknown —— 前者用户查网络和地址，后者是代码问题。
                let code = if e.is_timeout() || e.is_connect() {
                    ErrorCode::Network
                } else {
                    ErrorCode::Unknown
                };
                AgentError::new(code, format!("请求失败: {e}"))
            })?;

        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            // 带上 max_tokens：provider 上限配错时报的 400 只有把请求值一起
            // 报出来才能自我诊断，否则只看到一句「invalid max_tokens」无从对账。
            let msg = format!("API 错误 (max_tokens={max_tokens}): {body}");
            let code = classify_http_error(status, &body);
            return Err(AgentError::new(code, msg));
        }

        let buffer = String::new();
        let stream = resp.bytes_stream();

        Ok(Box::pin(futures::stream::unfold(
            (stream, buffer),
            |(mut stream, mut buffer)| async move {
                loop {
                    if let Some(pos) = buffer.find('\n') {
                        let line = buffer[..pos].trim_end_matches('\r').to_string();
                        buffer = buffer[pos + 1..].to_string();

                        if line.is_empty() || line.starts_with(':') {
                            continue;
                        }
                        if let Some(data) = line.strip_prefix("data: ") {
                            match serde_json::from_str::<SseData>(data) {
                                Ok(event) => {
                                    return Some((Ok(event), (stream, buffer)));
                                }
                                Err(e) => {
                                    return Some((
                                        Err(format!("SSE 解析错误: {e} — {data}")),
                                        (stream, buffer),
                                    ));
                                }
                            }
                        }
                        continue;
                    }

                    match stream.next().await {
                        Some(Ok(chunk)) => {
                            buffer.push_str(&String::from_utf8_lossy(&chunk));
                        }
                        Some(Err(e)) => {
                            return Some((Err(format!("流读取错误: {e}")), (stream, buffer)));
                        }
                        None => {
                            return None;
                        }
                    }
                }
            },
        )))
    }
}
