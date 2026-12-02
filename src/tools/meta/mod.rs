//! 元工具：让模型**通过工具操作工具**，而不是把几百个工具全塞进 tools 数组。
//!
//! 四个：
//! - `tool.list`    查当前可用的工具
//! - `tool.detail`  查某个工具的完整参数 schema
//! - `tool.invoke`  执行某个工具（走工作模式的放行策略）
//! - `tool.request` 申请把某个工具加进本角色（永久）
//!
//! **它们也只是一般的工具**：要不要给模型看，仍然由角色的工具白名单决定。
//! 角色只勾了小工具、没勾元工具，那模型就看不见元工具 —— 这个设计不是为了
//! 强制谁用元工具，而是给「工具太多、没法全塞进上下文」提供一条出路。

pub mod detail;
pub mod invoke;
pub mod list;
pub mod request;

use crate::tools::ToolRegistry;
use std::collections::HashMap;
use std::sync::Arc;

/// 角色开启「元工具」时一律下发的工具，**不受角色白名单影响**。
///
/// 返回 `HashMap` 而不是 `Vec`：`to_anthropic_tools_filtered` 收的是白名单形状的
/// 表（名字 → 是否自动放行），值在这里没有意义，只是借用同一个过滤入口。
///
/// **`tool.invoke` 暂时不下发**（临时试验）：想验证「模型只用直接调用能不能干活」。
/// 注册表里的实现还在，要恢复元工具模式，把 `"tool.invoke"` 加回下面的数组即可。
pub fn api_names() -> HashMap<String, bool> {
    ["tool.list", "tool.detail"]
        .iter()
        .map(|n| (n.to_string(), false))
        .collect()
}

/// 注册本模块的全部工具。由 `tools::create_registry` 调用。
pub fn register_all(registry: &ToolRegistry, sea_db: &sea_orm::DatabaseConnection) {
    let tools: Vec<Arc<dyn crate::tools::Tool>> = vec![
        Arc::new(list::ToolList),
        Arc::new(detail::ToolDetail),
        Arc::new(invoke::ToolInvoke),
        Arc::new(request::ToolRequest { sea_db: sea_db.clone() }),
    ];
    for tool in tools {
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册元工具失败：{e}");
        }
    }
}
