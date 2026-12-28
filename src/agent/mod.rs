pub mod hub;
pub mod policy;
pub(crate) mod scene_config;
mod stream;
mod turn;

mod context;
mod env;
mod r#loop;
mod message;
pub(crate) mod round_policy;
pub(crate) mod tool_exec;

pub use turn::{start_turn, TurnRequest};

/// 审批决定：用户对某条工具调用的裁决。
///
/// 审批**只给决定、不执行**。`submit_approval` 把它写进 `AppState.approvals`，
/// agent loop 里的 `resolve_tool_uses` 读出来，再统一走标准执行段。
#[derive(Debug, Clone)]
pub struct ApprovalDecision {
    pub approved: bool,
    pub reason: Option<String>,
    /// 谁做的决定：`"host"`（宿主卡片）或 `"plugin"`（插件的 `tool.approval`）。
    /// 只用于 `ToolApprovalSettled` 事件 —— 让用户在另一侧的卡片上看到是谁定的。
    pub by: String,
}

/// **审批的唯一入口**：宿主 `POST /api/chat/approve` 与插件的 `tool.approval`
/// 响应都调它。
///
/// 双通道并行、**先到先得**：谁先在 `approvals` 里写下决定，谁就赢；另一条
/// 通道再写会得到 `Ok(false)`（幂等，不覆盖、不重复唤醒）。
///
/// 返回 `Ok(true)` = 这次决定生效；`Ok(false)` = 已经有人决定过了；
/// `Err` = 这条审批已经不在了（已处理完 / 过期）。
pub fn submit_approval(
    state: &crate::AppState,
    tool_use_id: &str,
    approved: bool,
    reason: Option<String>,
    by: &str,
) -> Result<bool, String> {
    // 校验：这条调用确实在等着被审批（pending_notifies 里有它的 key）。
    let waiting = {
        let map = state.pending_notifies.lock().unwrap();
        map.contains_key(tool_use_id)
    };
    if !waiting {
        // TODO 重启后，宿主卡片里还显示着「待确认」的审批，但这里已经找不到了
        return Err("这条审批已经不在了（可能已处理完或已过期）".to_string());
    }

    // 幂等：同一条 tool_use 只接受一次决定。重复审批（双击、刷新后仍显示待确认、
    // 会话重放、两条通道同时决定）用 approvals 里是否已有记录来挡。
    {
        let mut decisions = state.approvals.lock().unwrap();
        if decisions.contains_key(tool_use_id) {
            return Ok(false);
        }
        decisions.insert(
            tool_use_id.to_string(),
            ApprovalDecision {
                approved,
                reason: reason.clone(),
                by: by.to_string(),
            },
        );
    }

    // 插件那一刻的通知（`tool.approval.settled`）由 agent loop 发 —— 它知道
    // 这个工具属于哪个插件、该发给哪条连接。这里只有 tool_use_id，找不到插件。
    if let Some(notify) = state
        .pending_notifies
        .lock()
        .unwrap()
        .get(tool_use_id)
    {
        notify.notify_one();
    }

    Ok(true)
}

// 对外接口：保持原有路径不变（`crate::agent::run_agent_loop` 等），
// 内部实现按职责拆到 loop / context / view / message 各子模块。
pub use context::{context_token_estimate, render_messages, turn_overviews, SceneOverview, TurnOverview};
pub use r#loop::run_agent_loop;
