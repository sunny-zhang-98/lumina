use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSetting {
    pub name: String,
    pub auto_run: bool,
    /// 策略引用（只存 id，分组靠策略自身 kind：danger / blacklist / whitelist）。
    #[serde(default)]
    pub policy_ids: Vec<uuid::Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Role {
    pub id: uuid::Uuid,
    pub name: String,
    pub system_prompt: String,
    pub tools: Vec<ToolSetting>,
    pub default_model_id: Option<String>,
    /// 默认工作模式。前端用它回填「默认工作模式」下拉。
    pub default_mode_id: Option<uuid::Uuid>,
    /// 默认勾选的插件状态，完整名 `<plugin_id>.<state_key>`。
    /// 会话可用 `sessions.state_selection` 覆盖（NULL = 跟随这里）。
    pub state_selection: Vec<String>,
    /// 是否下发四个元工具。见 `crate::tools::meta`。
    ///
    /// `false`（默认）= 模型只看见 `tools` 里勾的工具；`true` = 额外给元工具，
    /// 模型可以经 `tool.invoke` 间接触达工具库里的其他工具。
    pub meta_tools: bool,
    pub created_at: DateTime<Utc>,
}
