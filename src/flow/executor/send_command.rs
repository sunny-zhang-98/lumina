use super::SendCommandConfig;
use crate::flow::StepExecutor;
use crate::sop::spec::Next;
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
        scene: &str,
        step: &crate::sop::StepNode,
        input: &serde_json::Value,
    ) -> Result<Vec<Next>, String> {
        let cfg: SendCommandConfig =
            serde_json::from_value(step.config.clone()).map_err(|e| e.to_string())?;

        let step_id = step.id;

        let content = match (cfg.attach_input, input.get("input").and_then(|v| v.as_str())) {
            (true, Some(text)) if !text.trim().is_empty() => {
                format!("{}\n\n{}", text.trim(), cfg.content)
            }
            _ => cfg.content.clone(),
        };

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
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        let handle = crate::agent::start_turn(
            state,
            session_id,
            crate::agent::TurnRequest {
                sop_name: None,
                scene_name: Some(scene.to_string()),
                thinking: cfg.thinking,
                model_id: cfg.model_id,
                trust_level: cfg.trust_level,
                max_iterations: cfg.max_loops,
                step_id: Some(step_id),
                keep_turn: cfg.keep_turn,
                wait_for_idle: true,
            },
        )
        .await?;

        handle.wait().await;

        Ok(step.next.clone())
    }
}
