//! SOP 文件的类型定义 —— 对应 `sop.yaml` 的内容。
//!
//! 设计对齐点（与现有 `flow` 域保持一致，后续换数据源时执行器改动最小）：
//! - `StepNode.config` 是**不透明**的 `serde_json::Value`，与 `FlowStep.config` 一致，
//!   由各执行器自己反序列化。不自作主张拆成强类型。
//! - `StepNode.type` 存字符串（`"user_talk"` / `"send_command"` / `"switch_mode"`），
//!   与 `flow_steps.type` 列一致，解析交给 `models::flow::StepType::parse`。
//!
//! 与 `FlowStep` 的差异：多了 `next`（连线从独立的 `flow_connects` 表搬进节点），
//! 少了 `role_id` / `created_at`（前者由所属 SOP 决定，后者只有 DB 需要）。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 一份完整的 `sop.yaml`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SopSpec {
    /// 格式版本。目前只认 1。
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    /// 目录名必须与它一致。
    pub name: String,

    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub version: Option<String>,

    pub prompt: PromptSpec,

    /// 工具名 → 放行配置。例如 `fs.read_file: { auto_run: true }`。
    ///
    /// 用 `IndexMap` 而不是 `HashMap`：顺序就是用户在界面上添加的顺序，
    /// 写回 `sop.yaml` 时保持原样。HashMap 每次序列化顺序都随机。
    #[serde(default)]
    pub tools: indexmap::IndexMap<String, ToolPerm>,

    /// 会话开始时用的模型 id。不填 = 用全局默认模型。
    #[serde(default)]
    pub default_model: Option<String>,

    /// 是否下发元工具的基础对（`tool.list` / `tool.detail`）。
    ///
    /// 开了之后模型才看得见工具清单和参数 schema；`tool.invoke` /
    /// `tool.request` 是否附带，由下面两个独立开关决定。不开就只有 `tools`
    /// 里明列的工具可用。
    #[serde(default)]
    pub meta_tools: bool,

    /// 是否额外下发 `tool.invoke`（间接执行业务工具）。
    ///
    /// 依赖 `meta_tools: true` —— 没有 `list` / `detail`，模型不知道有哪些
    /// 工具、参数怎么写，`invoke` 等于空转。校验期会拦下来。
    /// 放行仍受工作模式（`modes.*.auto_run` / `policies`）约束。
    #[serde(default)]
    pub enable_invoke: bool,

    /// 是否额外下发 `tool.request`（申请把工具加进本角色，永久）。
    ///
    /// 同样依赖 `meta_tools: true`。它会改角色数据，调用固定走审批。
    #[serde(default)]
    pub enable_request: bool,

    /// 模式 id → 模式定义。key 是 UUID。保序，写回时按声明顺序。
    #[serde(default)]
    pub modes: indexmap::IndexMap<Uuid, ModeDef>,

    /// 策略名 → 策略定义。**定义一次，全局复用**。
    ///
    /// `modes.*.policies` 只写这里的名字，不内联脚本。
    #[serde(default)]
    pub policies: indexmap::IndexMap<String, PolicyDef>,

    /// 会话开始时的默认工作模式。必须是 `modes` 里的一个 key。
    ///
    /// 不填 = 会话开局没有任何放行策略，`tool.invoke`（路径 B）一律拒绝；
    /// 等流程走到 `switch_mode` 节点再切。填了就从一开始生效。
    #[serde(default)]
    pub default_mode: Option<Uuid>,

    /// 脚本：本步只存原文，不解析成强类型（做脚本工具时再建类型）。
    #[serde(default)]
    pub scripts: indexmap::IndexMap<String, serde_json::Value>,

    /// 起点节点 id。
    pub entry: Uuid,

    pub nodes: Vec<StepNode>,
}

/// 提示词。目前只有一段 `layout`，原样当作角色的系统提示词。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSpec {
    /// 不允许为空（校验阶段检查）。
    #[serde(default)]
    pub layout: String,
}

/// 单个工具的放行配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPerm {
    /// `true` = 不用用户点头就执行。
    #[serde(default)]
    pub auto_run: bool,
}

/// 一个工作模式（放行策略）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeDef {
    pub name: String,

    /// 工具名 → 是否免确认。缺省 false = 每次都要用户点头。
    #[serde(default)]
    pub auto_run: indexmap::IndexMap<String, bool>,

    /// 工具名 → 策略名列表（引用顶层 `policies` 库，按声明顺序执行）。
    #[serde(default)]
    pub policies: indexmap::IndexMap<String, Vec<String>>,
}

/// 一条工具策略（顶层 `policies` 库里的一份定义）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDef {
    /// `blacklist` / `whitelist` / `danger`。
    pub kind: String,

    /// 绑定的工具名（如 `fs.run_command`）。
    pub tool: String,

    #[serde(default)]
    pub name: String,

    /// Lua 脚本，必须定义 `function check(params)` 并返回 `"pass"` / `"ask"` / `"deny"`。
    pub script: String,

    /// 测试用例。定义随文件走，用例也随文件走，不留在库里。
    ///
    /// 由 `policy.test_policy` 跑：拿 `params` 喂 `script`，结果与 `expect` 比。
    #[serde(default)]
    pub cases: Vec<PolicyCase>,
}

/// 一条策略测试用例。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyCase {
    /// 喂给 `check(params)` 的工具参数。
    pub params: serde_json::Value,

    /// 期望裁决。黑/白名单是 `pass` / `ask` / `deny`；danger 是 `safe` / `risky`。
    pub expect: String,
}

/// 节点在画布上的坐标。
///
/// **纯展示信息**，不参与执行、不影响校验。所以：
/// - `Option`：手写 `sop.yaml` 的人不必关心它，不填就不写回文件；
/// - 不合格的值（NaN / 无穷）在写盘前由 `api::sops::patch_positions` 拦下，
///   加载期不查 —— 坐标画得再离谱，流程照样能跑。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NodePos {
    pub x: f64,
    pub y: f64,
}

/// 一个节点（一个步骤）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepNode {
    pub id: Uuid,

    /// 节点类型，取值见 `models::flow::StepType`。
    #[serde(rename = "type")]
    pub r#type: String,

    #[serde(default)]
    pub title: String,

    /// 不透明配置，由执行器按 `type` 自己反序列化。
    #[serde(default)]
    pub config: serde_json::Value,

    /// 下游出口，就是目标节点的 id。空数组 = 没有下一步。
    ///
    /// 连线没有自己的名字：用户看到的分支按钮文字一律取目标节点的 `title`。
    /// 这里存一份名字就会出现「改了节点标题、按钮还写着旧名」。
    #[serde(default)]
    pub next: Vec<Uuid>,

    /// 画布坐标。不填 = 前端自行摆放（网格兜底），不落盘。
    ///
    /// 只在拖动结束 / 点「自动布局」时由 `PATCH /api/sops/{name}/positions`
    /// 单独写入，不跟着画布整份保存走 —— 摆位置不该产生「未保存」状态。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<NodePos>,
}

impl StepNode {
    /// 解析节点类型。未知类型返回 `None`（加载期已校验过，正常情况下必有值）。
    pub fn step_type(&self) -> Option<crate::models::flow::StepType> {
        crate::models::flow::StepType::parse(&self.r#type)
    }
}
