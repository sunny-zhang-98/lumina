//! SOP / 情景模式（scene）的类型定义（apiVersion: 2）。
//!
//! 目录结构：
//! - `sop.yaml`：岗位壳（人格 + 入口 scene + 外部包依赖 + 私有 Lua 宏）；
//! - `scenes/*.yaml`：情景模式（脑区），每个一份图 + 一份能力；
//! - `packs/tools/`、`packs/policies/`：可复用的工具包 / 策略包。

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

    /// 入口情景模式名。
    pub entry_scene: String,

    /// 对外部包的依赖声明（共享性）。
    #[serde(default)]
    pub requires: Requires,

    /// 本岗位私有的 Lua 工具宏（沿用现有 scripts）。
    #[serde(default)]
    pub scripts: IndexMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Requires {
    #[serde(default)]
    pub tools: Vec<String>,

    #[serde(default)]
    pub policies: Vec<String>,
}

/// 情景模式 = 脑区。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    pub name: String,

    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub persona: Option<PromptSpec>,

    #[serde(default)]
    pub uses: SceneUses,

    /// 内联工具授权，优先级最高。
    #[serde(default)]
    pub tools: IndexMap<String, ToolGrant>,

    pub entry: Uuid,

    pub steps: Vec<StepNode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SceneUses {
    #[serde(default)]
    pub tools: Vec<String>,

    #[serde(default)]
    pub policies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolGrant {
    #[serde(default)]
    pub auto_run: bool,

    /// "包名/策略名"。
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
/// `scene` 省略 = 本情景模式；`node` 省略 = 目标情景模式的 `entry`。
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
