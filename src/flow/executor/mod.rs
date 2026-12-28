//! 节点执行器。
//!
//! 三种节点：`user_talk` / `send_command` / `tool_call`。
//! 执行器只做「把本节点该干的事干完」，返回下一步的**原始连接**（未解析 scene/node），
//! 由引擎统一解析成确定目标。

use crate::AppState;
use crate::sop::spec::Next;
use std::sync::Arc;
use uuid::Uuid;

pub mod send_command;
pub mod tool_call;
pub mod user_talk;

pub use send_command::SendCommandExecutor;
pub use tool_call::ToolCallExecutor;
pub use user_talk::UserTalkExecutor;

/// `send_command` 节点配置。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct SendCommandConfig {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub thinking: Option<bool>,
    #[serde(default)]
    pub trust_level: Option<u8>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub max_loops: Option<u32>,
    #[serde(default)]
    pub keep_turn: bool,
    #[serde(default)]
    pub attach_input: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub input_hint: Option<String>,
}

/// 分隔线 / 切换记录上显示的名字。
pub(crate) fn scene_name(step: &crate::sop::StepNode) -> String {
    let t = step.title.trim();
    if t.is_empty() {
        step.id.to_string().chars().take(8).collect()
    } else {
        t.to_string()
    }
}

/// 直接跑一个工具并落消息。**不过策略、不问审批**。
pub(crate) async fn call_tool_once(
    state: &Arc<AppState>,
    session_id: Uuid,
    step_id: Option<Uuid>,
    tool: &str,
    params: serde_json::Value,
) -> Result<(), String> {
    let Some(t) = state.registry.get(tool) else {
        return Err(format!("工具没注册: {tool}"));
    };

    state.runs.live(&session_id, state).await;
    // 元工具（`flow.get_scene` / `tool.list`）要从这里读授权表 —— 按当前场景
    // 现算一份，和模型那一轮用的是同一个来源（`sop_config`）。
    let whitelist = state
        .runs
        .sessions
        .get(session_id)
        .and_then(|live| live.sop_name.read().unwrap().clone())
        .zip(
            state
                .runs
                .sessions
                .get(session_id)
                .map(|live| live.scene_stack()),
        )
        .and_then(|(sop, stack)| {
            if stack.is_empty() {
                None
            } else {
                crate::agent::scene_config::build_stack(state, &sop, &stack)
            }
        })
        .map(|c| c.tool_auto_run)
        .unwrap_or_default();
    let tctx =
        state.tool_context_with_whitelist(session_id, &Uuid::new_v4().to_string(), whitelist);
    let params_for_use = params.clone();
    let (outcome, is_error) = match t.execute_with(params, &tctx).await {
        Ok(o) => (o, false),
        Err(e) => (
            crate::tools::ToolOutcome::text(format!("工具执行错误: {e}")),
            true,
        ),
    };

    let msgs = crate::repositories::message::create_tool_call_pair(
        &state.sea_db,
        session_id,
        step_id,
        &tctx.tool_use_id,
        tool,
        &params_for_use,
        &outcome.content,
        outcome.render.as_ref(),
        is_error,
        outcome.display_name.as_deref(),
    )
    .await
    .map_err(|e| format!("tool_call 结果落库失败: {e}"))?;

    for msg in &msgs {
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(msg).unwrap_or(serde_json::Value::Null),
        });
    }

    if is_error {
        return Err(outcome.content);
    }
    Ok(())
}

/// 执行器接口。返回「下一步要启动的原始连接」列表，空 = 无下游。
#[async_trait::async_trait]
pub trait StepExecutor: Send + Sync {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        scene: &str,
        step: &crate::sop::StepNode,
        input: &serde_json::Value,
    ) -> Result<Vec<Next>, String>;
}

/// 按节点类型查执行器。
#[derive(Default)]
pub struct ExecutorRegistry {
    map: std::collections::HashMap<crate::sop::StepType, Arc<dyn StepExecutor>>,
}

impl ExecutorRegistry {
    pub fn new() -> Self {
        let mut r = Self::default();
        r.register(crate::sop::StepType::UserTalk, Arc::new(UserTalkExecutor));
        r.register(
            crate::sop::StepType::SendCommand,
            Arc::new(SendCommandExecutor),
        );
        r.register(crate::sop::StepType::ToolCall, Arc::new(ToolCallExecutor));
        r
    }

    fn register(&mut self, ty: crate::sop::StepType, ex: Arc<dyn StepExecutor>) {
        self.map.insert(ty, ex);
    }

    pub fn get(&self, ty: crate::sop::StepType) -> Option<Arc<dyn StepExecutor>> {
        self.map.get(&ty).cloned()
    }
}
