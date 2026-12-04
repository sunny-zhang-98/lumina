//! 一轮对话的执行环境。
//!
//! 信息只有一个来源：`AppState`（进程级资源）+ `RunSpec`（本轮规格）→ `RunEnv`。
//! 工具层从它派生只读的 `ToolContext`，但不反向依赖 agent。

use crate::models::agent_types::{LlmClient, SopConfig};
use crate::models::trust::TrustSpec;
use crate::tools::ToolContext;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

use super::hub::{RunTx, SessionLive};

/// 本轮规格：谁、来自哪个节点、什么配置。构造后不再改。
pub struct RunSpec {
    pub session_id: Uuid,
    /// 产生这一轮消息的流程节点 id。`None` = 用户手打的消息。
    pub step_id: Option<Uuid>,
    /// 落库消息是否直接标成 `keep`。
    pub keep_turn: bool,
    /// `None` = 纯对话会话，无 SOP。
    pub sop_config: Option<SopConfig>,
    /// 会话绑定的 SOP 名。会话创建后不可变，由 `turn.rs` 解析时带过来。
    pub sop_name: Option<String>,
    pub trust: TrustSpec,
    /// 思考开关的显式覆盖。`None` = 跟随 `SessionLive.thinking`。
    pub thinking_override: Option<bool>,
    /// 工具循环上限。`None` 或 `0` = 不限制。
    pub max_iterations: Option<u32>,
    /// 本轮默认 LLM 客户端。用户切了模型时 loop 会现解一个新的，这份兜底。
    pub llm: LlmClient,
}

/// 一轮对话的执行环境。只持有四样东西，其余从 `state` 现取。
pub struct RunEnv {
    pub state: Arc<AppState>,
    pub spec: RunSpec,
    pub tx: RunTx,
    /// 会话实时开关。每轮现读，绝不缓存 —— 缓存住就变成「下一轮才生效」。
    pub live: Arc<SessionLive>,
}

impl RunEnv {
    /// `live` 从 `state.runs` 取，保证与 API 层写的是同一份。
    pub fn bind(state: Arc<AppState>, tx: RunTx, spec: RunSpec) -> Self {
        let live = state.runs.live(&spec.session_id);
        Self { state, spec, tx, live }
    }

    /// 工具视角的只读快照。`whitelist` 是本轮裁决表（含工作模式），
    /// `tool.list` 靠它过滤；`mode` 给元工具报「当前模式 + 谁免确认」。
    ///
    /// 调用方负责先让工作目录与库对齐（`live.ensure_workspace_root`）。
    pub fn tool_context(
        &self,
        tool_use_id: &str,
        whitelist: std::collections::HashMap<String, bool>,
        mode: Option<crate::models::agent_types::ModeConfig>,
    ) -> ToolContext {
        ToolContext::new(
            self.spec.session_id.to_string(),
            tool_use_id,
            &self.live,
            Arc::clone(&self.state.staging),
            self.state.registry.clone(),
            whitelist,
        )
        .with_mode(mode)
    }
}
