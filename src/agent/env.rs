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
    /// 本轮禁用工具放行：tools 清单不变，执行时一律拒。
    pub disable_tools: bool,
    /// `None` = 纯对话会话，无 SOP。
    pub sop_config: Option<SopConfig>,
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
    ///
    /// 调用方必须**先** `state.runs.live(&session_id, &state).await` 把状态读齐；
    /// 这里同步取，拿不到就是调用方漏了那一步（`expect` 直接炸出来，比悄悄
    /// 用一个空壳继续跑好查）。
    pub fn bind(state: Arc<AppState>, tx: RunTx, spec: RunSpec) -> Self {
        let live = state
            .runs
            .sessions
            .get(spec.session_id)
            .expect("RunEnv::bind：调用方必须先 runs.live() 读齐会话状态");
        Self {
            state,
            spec,
            tx,
            live,
        }
    }

    /// 工具视角的只读快照。`whitelist` 是本轮裁决表（按当前 scene 合并），
    /// `tool.list` 靠它过滤。
    ///
    /// 调用方负责先 `runs.live(&session_id, state).await`，保证工作目录 / 场景已从库读齐。
    pub fn tool_context(
        &self,
        tool_use_id: &str,
        whitelist: std::collections::HashMap<String, bool>,
    ) -> ToolContext {
        ToolContext::new(
            self.spec.session_id.to_string(),
            tool_use_id,
            Arc::clone(&self.live),
            Arc::clone(&self.state.staging),
            self.state.registry.clone(),
            whitelist,
            self.vision(),
        )
        .with_sops(Arc::clone(&self.state.sops))
    }

    /// 本轮所用模型是否接受图片。
    ///
    /// 判据是 `LlmClient` 绑的 model —— loop 里换模型时会重建 client，
    /// 所以它就是**这一次请求真正会用的那个**。
    ///
    /// ⚠️ 这里必须用 [`resolve_by_api_name`]，不能用 [`resolve`]：
    /// `LlmClient.model` 存的是发给 API 的裸名（`deepseek-v4-flash`），
    /// 而 `resolve` 的 key 是带 provider 前缀的（`deepseek:deepseek-v4-flash`）。
    /// 用错会**永远查不到、永远 false**，配置里开着的 `vision: true` 一点用不上。
    /// 两者都是 `&str`，编译器不会提醒。
    ///
    /// 查不到条目时按 `false`：宁可让「读图」退化成文字说明，也不要发一个
    /// 必然 400 的请求。
    pub fn vision(&self) -> bool {
        let api_name = self.spec.llm.model();
        self.state
            .model_resolver
            .try_read()
            .ok()
            .and_then(|r| r.resolve_by_api_name(api_name).map(|e| e.vision))
            .unwrap_or(false)
    }
}
