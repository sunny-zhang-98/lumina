//! 一轮对话的配置视图：角色配置、裁决表。
//!
//! [`RoundPolicy::load`] **每轮都要调一次**，不能挪出循环。v2 的能力来自
//! 当前 scene，在 `start_turn` 里已由 `crate::sop_config` 按 scene 合并好。

use crate::models::agent_types::SopConfig;
use crate::tools::ToolRegistry;
use serde_json::Value;

use super::env::RunEnv;

/// 一轮对话的配置视图。
///
/// `role` 只用于**下发**（tools 数组、system prompt）；`effective` 只用于
/// **裁决**（白名单 + 策略链）。
pub struct RoundPolicy<'a> {
    pub role: &'a Option<SopConfig>,
    pub effective: Option<SopConfig>,
}

impl<'a> RoundPolicy<'a> {
    /// **每轮调一次，不要缓存。** `effective` 每轮重建、绝不写回 `role`。
    ///
    /// v2 没有工作模式：能力已经按 scene 合并进 `sop_config`，这里直接拿它做
    /// 裁决视图，不做二次叠加。
    pub fn load(env: &'a RunEnv) -> Self {
        Self {
            role: &env.spec.sop_config,
            effective: env.spec.sop_config.clone(),
        }
    }
}

/// 模型能看见哪些工具，只在这里决定。
///
/// 白名单照旧；角色开了元工具再追加 —— 它们不在白名单里，靠开关决定。
pub fn tool_list(registry: &ToolRegistry, sop_config: &Option<SopConfig>) -> Vec<Value> {
    let mut out = match sop_config {
        Some(config) => registry.to_anthropic_tools_filtered(&config.tool_auto_run),
        None => registry.to_anthropic_tools(),
    };
    let meta = crate::tools::meta::api_names(sop_config.as_ref());
    if !meta.is_empty() {
        out.extend(registry.to_anthropic_tools_filtered(&meta));
    }
    out
}
