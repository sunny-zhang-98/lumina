//! `RunRunner` 的默认实现：真正起一轮 `run_agent_loop` 并等它结束。
//!
//! 这就是 `chat_stream` 里那段 spawn 逻辑的复用版，区别只在于：
//! 这里要**等这一轮跑完**（执行器要的是「消息循环跑完 = 执行完」），
//! 所以 spawn 后用 `RunManager` 的 run 生命周期做完成通知。
//!
//! 说明：`run_agent_loop` 本身不返回结束信号，但 `RunGuard` 的 Drop 会
//! 标记 run done 并从表里摘除。这里用 `runs.get()` 轮询 + `Notify` 的组合
//! 来等 —— 见下方 `run_once` 实现。

use crate::flow::executor::{RunRunner, SendCommandConfig};
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

pub struct AppRunRunner {
    pub state: Arc<AppState>,
}

#[async_trait::async_trait]
impl RunRunner for AppRunRunner {
    async fn run_once(
        &self,
        session_id: Uuid,
        step_id: Uuid,
        content: String,
        cfg: SendCommandConfig,
    ) -> Result<(), String> {
        let handle = crate::agent::start_turn(
            &self.state,
            session_id,
            crate::agent::TurnRequest {
                content: Some(content),
                // 用会话绑定的那份 SOP —— 流程跑在哪个会话里，就用哪份 SOP。
                sop_name: None,
                thinking: cfg.thinking,
                model_id: cfg.model_id,
                trust_level: cfg.trust_level,
                max_iterations: cfg.max_loops,
                // 这一轮的消息都记在发起它的节点名下。
                step_id: Some(step_id),
                // 本轮产生的消息直接落成 `keep`。prune 只动没标记的，于是能活下来。
                keep_turn: cfg.keep_turn,
                // 流程发指令必须排队：等正在跑的那一轮结束，否则 start 会撞「已有对话」。
                wait_for_idle: true,
            },
        )
        .await?;

        // 等这一轮跑完 —— 执行器要的是「消息循环跑完 = 节点执行完」。
        handle.wait().await;
        Ok(())
    }

    async fn switch_mode(&self, session_id: Uuid, mode_id: Uuid) -> Result<(), String> {
        self.state.set_session_mode(session_id, mode_id).await
    }

    async fn record_scene(
        &self,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<(), String> {
        let msg = crate::repositories::message::create_scene(
            &self.state.sea_db,
            session_id,
            step.id,
            &step.title,
        )
        .await
        .map_err(|e| format!("写 scene 记录失败: {e}"))?;

        // 广播出去，让正在看页面的前端立刻长出这条记录（和流程发指令同一条通道）。
        let _ = self.state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });
        Ok(())
    }

    async fn prune_scene(&self, session_id: Uuid) -> Result<u64, String> {
        crate::repositories::message::prune_current_scene(&self.state.sea_db, session_id)
            .await
            .map_err(|e| format!("prune 失败: {e}"))
    }
}
