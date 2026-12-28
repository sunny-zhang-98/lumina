//! SOP / 情景模式（scene）的类型定义。
//!
//! 目录结构：
//! - `sop.yaml`：SOP 壳（人格 + 入口 scene）；
//! - `scenes/*.yaml`：场景。每个场景 = 一份图 + 一组工具引用 + 一组策略引用；
//! - `tools/*.yaml`：本 SOP 的工具（Lua 脚本 + 元信息）；
//! - `policies/*.yaml`：本 SOP 的策略（Lua 脚本 + 按工具绑定）。
//!
//! 没有「包」的概念：场景直接引用本 SOP 的工具与策略，并可 `extends` 其他场景。

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// SOP = 岗位。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SopSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    pub name: String,

    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub version: Option<String>,

    pub prompt: PromptSpec,

    #[serde(default)]
    pub default_model: Option<String>,

    #[serde(default)]
    pub meta_tools: bool,

    #[serde(default)]
    pub enable_invoke: bool,

    #[serde(default)]
    pub enable_request: bool,

    /// 入口场景名。
    pub entry_scene: String,
}

/// 情景模式 = 场景。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    pub name: String,

    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub persona: Option<PromptSpec>,

    /// 继承的其他场景名（同 SOP 内），按声明顺序覆盖。
    #[serde(default)]
    pub extends: Vec<String>,

    /// 只作父场景用：能被 `extends` 继承，但**不能入栈**（不进 `>` / `>>` / `>|`
    /// 的候选列表，后端 `scene_op` 也会拒绝）。
    #[serde(default)]
    pub inherit_only: bool,

    /// 从继承结果里删掉的名字（工具名或策略名）。
    #[serde(default)]
    pub remove: Vec<String>,

    /// 工具名 → 工具授权（`auto_run` + 绑定的策略名）。
    #[serde(default)]
    pub tools: IndexMap<String, ToolGrant>,

    /// 策略名 → 直接引用的策略（不绑到某个工具，按策略自身的 tool 生效）。
    #[serde(default)]
    pub policies: Vec<String>,

    pub entry: Uuid,

    pub steps: Vec<StepNode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolGrant {
    #[serde(default)]
    pub auto_run: bool,

    /// 绑定的策略名（本 SOP 的 `policies/`）。
    #[serde(default)]
    pub policies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepNode {
    pub id: Uuid,

    #[serde(rename = "type")]
    pub r#type: StepType,

    #[serde(default)]
    pub title: String,

    #[serde(default)]
    pub config: serde_json::Value,

    #[serde(default)]
    pub next: Vec<Next>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<NodePos>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepType {
    UserTalk,
    SendCommand,
    ToolCall,
}

/// 连接目标 = (scene?, node?)。
///
/// `scene` 省略 = 本场景；`node` 省略 = 目标场景的 `entry`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Next {
    #[serde(default)]
    pub scene: Option<String>,

    #[serde(default)]
    pub node: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NodePos {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSpec {
    #[serde(default)]
    pub layout: String,
}

// ── 工具 / 策略 ──

/// 本 SOP 的一个工具（`tools/<name>.yaml`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    /// 工具名 = 文件名（不含 .yaml），内部名 `lua.<name>`。
    pub name: String,

    #[serde(default)]
    pub chinese_name: String,

    #[serde(default)]
    pub group: String,

    #[serde(default)]
    pub description: String,

    #[serde(default)]
    pub parameters: serde_json::Value,

    /// Lua 脚本，定义 `function run(input)`。
    #[serde(default)]
    pub script: String,

    #[serde(default)]
    pub tpl: Option<crate::tools::ToolTpl>,
}

/// 本 SOP 的一条策略（`policies/<name>.yaml`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicySpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    /// 策略名 = 文件名（不含 .yaml）。
    pub name: String,

    /// 这条策略挂在哪个工具上。
    pub tool: String,

    #[serde(default)]
    pub chinese_name: String,

    #[serde(default)]
    pub description: String,

    pub kind: PolicyKind,

    /// Lua 脚本，定义 `function check(params)`。
    #[serde(default)]
    pub script: String,

    #[serde(default)]
    pub cases: Vec<CaseDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyKind {
    Danger,
    Blacklist,
    Whitelist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseDef {
    pub params: serde_json::Value,
    pub expect: String,
}

// ── 继承展开结果 ──

/// 场景继承展开后的能力。
#[derive(Debug, Clone, Default)]
pub struct SceneCapability {
    /// 工具名 → 授权。
    pub tools: IndexMap<String, ToolGrant>,
    /// 直接引用的策略名。
    pub policies: Vec<String>,
}
