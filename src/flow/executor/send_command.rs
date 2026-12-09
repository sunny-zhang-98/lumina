use super::SendCommandConfig;
use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── send_command ──
pub struct SendCommandExecutor;

#[async_trait::async_trait]
impl StepExecutor for SendCommandExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        input: &serde_json::Value,
    ) -> Result<Vec<Uuid>, String> {
        let cfg: SendCommandConfig =
            serde_json::from_value(step.config.clone()).map_err(|e| e.to_string())?;

        let step_id = step.id;

        // 开了 `attach_input` 就把用户那句话拼在指令**前面**。
        //
        // 放在这里而不是引擎里：本执行器是唯一知道「这条指令最终长什么样」的
        // 地方。引擎改写 `config` 再递下来，读代码的人在执行器里看不到拼过什么。
        //
        // 没开 `attach_input` 却拿到了 `input` 说明配置和运行期对不上（引擎只
        // 在该开的时候才递），此时按没开处理，不偷偷把内容拼进去。
        let content = match (cfg.attach_input, input.get("input").and_then(|v| v.as_str())) {
            (true, Some(text)) if !text.trim().is_empty() => {
                format!("{}\n\n{}", text.trim(), cfg.content)
            }
            _ => cfg.content.clone(),
        };

        // 这是流程指令节点：先把指令落成一条 user 消息（框架不知道消息从哪来，
        // 落库是节点自己的事），再起这一轮。
        use crate::repositories::session::MessageRepository;
        let blocks = vec![serde_json::json!({ "type": "text", "text": content })];
        let msg = MessageRepository::create(
            &state.sea_db,
            session_id,
            "user",
            &blocks,
            Some(step_id),
            if cfg.keep_turn { Some("keep") } else { None },
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        // 广播出去：流程发指令没有前端点击，靠这条让前端长出气泡。
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        let handle = crate::agent::start_turn(
            state,
            session_id,
            crate::agent::TurnRequest {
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

        Ok(step.next.clone())
    }
}
