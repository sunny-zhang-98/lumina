pub mod hub;
pub mod policy;
mod state;
mod stream;
mod turn;

mod context;
mod env;
mod r#loop;
mod message;
pub(crate) mod round_policy;
mod tool_exec;
mod view;

pub use turn::{start_turn, TurnRequest};

/// 审批决定：用户对某条工具调用的裁决。
///
/// 审批**只给决定、不执行**。`approve_tool` 把它写进 `AppState.approvals`，
/// agent loop 里的 `resolve_tool_uses` 读出来，再统一走标准执行段。
#[derive(Debug, Clone)]
pub struct ApprovalDecision {
    pub approved: bool,
    pub reason: Option<String>,
}

// 对外接口：保持原有路径不变（`crate::agent::run_agent_loop` 等），
// 内部实现按职责拆到 loop / context / view / message 各子模块。
pub use context::{
    context_entries, context_token_estimate, turn_summaries, TurnSummary,
};
pub use r#loop::run_agent_loop;
pub use view::run_compress_jobs;
