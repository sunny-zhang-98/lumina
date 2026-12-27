//! 包系统的类型定义 —— 工具包 / 策略包。
//!
//! 两种包是**两个文件类型**，不共用一个 kind 字段：
//! - 工具包住在 `packs/tools/*.yaml`；
//! - 策略包住在 `packs/policies/*.yaml`。
//! 类型由所在目录决定，继承只允许同类之间发生。

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// 工具包：一组工具 + 各自的 auto_run。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPackSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    /// 包名 = 文件名（不含 .yaml）。
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// 同类父包名，按声明顺序覆盖。
    #[serde(default)]
    pub extends: Vec<String>,

    /// 从继承结果里删掉的工具名。
    #[serde(default)]
    pub remove: Vec<String>,

    /// 工具名 → 放行配置。
    pub tools: IndexMap<String, ToolDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    #[serde(default)]
    pub auto_run: bool,
}

/// 策略包：一组可复用判断规则。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyPackSpec {
    #[serde(rename = "apiVersion")]
    pub api_version: u32,

    pub name: String,

    #[serde(default)]
    pub description: String,

    #[serde(default)]
    pub extends: Vec<String>,

    #[serde(default)]
    pub remove: Vec<String>,

    /// 策略名 → 策略定义。
    pub policies: IndexMap<String, PolicyDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDef {
    pub kind: PolicyKind,
    pub tool: String,

    #[serde(default)]
    pub name: String,

    /// Lua 脚本，定义 `function check(params)`。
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
