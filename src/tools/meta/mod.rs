//! 元工具：让模型**通过工具操作工具**，而不是把几百个工具全塞进 tools 数组。
//!
//! 五个：
//! - `tool.list`     查当前可用的工具
//! - `tool.detail`   查某个工具的完整参数 schema
//! - `tool.invoke`   执行某个工具（走工作模式的放行策略）
//! - `tool.request`  申请把某个工具加进本角色（永久）
//! - `flow.get_mode` 查当前工作模式（免确认 / 需确认 / 未授权）
//!
//! **它们也只是一般的工具**：要不要给模型看，仍然由角色的工具白名单决定。
//! 角色只勾了小工具、没勾元工具，那模型就看不见元工具 —— 这个设计不是为了
//! 强制谁用元工具，而是给「工具太多、没法全塞进上下文」提供一条出路。

pub mod detail;
pub mod get_mode;
pub mod invoke;
pub mod list;
pub mod request;

use crate::models::agent_types::SopConfig;
use crate::tools::ToolRegistry;
use std::collections::HashMap;
use std::sync::Arc;

/// 按 SOP 的开关下发元工具，**不受角色白名单影响**。
///
/// 返回 `HashMap` 而不是 `Vec`：`to_anthropic_tools_filtered` 收的是白名单形状的
/// 表（名字 → 是否自动放行），值在这里没有意义，只是借用同一个过滤入口。
///
/// 层级：`meta_tools` 关 = 全部不下发；开 = `tool.list` / `tool.detail` /
/// `flow.get_mode` 必发，再按 `enable_invoke` / `enable_request` 各自叠加。
///
/// `flow.get_mode` 跟着基础对一起发：它和 `list` / `detail` 是一类的只读查询，
/// 而且**恰恰在什么都没有的时候最有用** —— 不给它开 `meta_tools` 就查不到模式，
/// 模型只能猜。它在 `agent::tool_exec` 里固定放行，和另外两个同等待遇。
pub fn api_names(config: Option<&SopConfig>) -> HashMap<String, bool> {
    let mut out = HashMap::new();
    let Some(config) = config else { return out };
    if !config.meta_tools {
        return out;
    }

    for n in ["tool.list", "tool.detail", "flow.get_mode"] {
        out.insert(n.to_string(), false);
    }
    if config.enable_invoke {
        out.insert("tool.invoke".to_string(), false);
    }
    if config.enable_request {
        out.insert("tool.request".to_string(), false);
    }
    out
}

/// 注册本模块的全部工具。由 `tools::create_registry` 调用。
pub fn register_all(registry: &ToolRegistry, sea_db: &sea_orm::DatabaseConnection) {
    let tools: Vec<Arc<dyn crate::tools::Tool>> = vec![
        Arc::new(list::ToolList),
        Arc::new(detail::ToolDetail),
        Arc::new(invoke::ToolInvoke),
        Arc::new(request::ToolRequest {
            sea_db: sea_db.clone(),
        }),
        Arc::new(get_mode::FlowGetMode),
    ];
    for tool in tools {
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册元工具失败：{e}");
        }
    }
}
