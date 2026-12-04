//! 没有固定分类的内置工具放这里。
//!
//! 归属不明确的通用工具（既不属于文件、也不是策略 / 经验 / 组合工具）统一收在此模块，
//! 命名空间用 `default`。

pub mod history;
pub mod tavily;

use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use std::sync::Arc;

/// 注册本模块的全部工具。由 `tools::create_registry` 调用。
pub fn register_all(registry: &ToolRegistry, sea_db: &DatabaseConnection) {
    let tools: Vec<Arc<dyn crate::tools::Tool>> = vec![
        Arc::new(history::HistoryToolCalls {
            sea_db: sea_db.clone(),
        }),
        Arc::new(tavily::TavilySearch),
        Arc::new(tavily::TavilyExtract),
        Arc::new(tavily::TavilyCrawl),
        Arc::new(tavily::TavilyMap),
    ];
    for tool in tools {
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册通用工具失败：{e}");
        }
    }
}
