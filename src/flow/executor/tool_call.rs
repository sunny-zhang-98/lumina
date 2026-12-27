use crate::flow::StepExecutor;
use crate::sop::spec::Next;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── tool_call ──
///
/// 按流程规定机械地跑一次工具：**固定参数、不问审批、不起 LLM 循环**。
pub struct ToolCallExecutor;

#[async_trait::async_trait]
impl StepExecutor for ToolCallExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        _scene: &str,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Next>, String> {
        let tool = step
            .config
            .get("tool")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "tool_call 缺少 tool".to_string())?
            .to_string();

        let params = step
            .config
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let params = if params.is_null() {
            serde_json::json!({})
        } else {
            params
        };

        crate::flow::executor::call_tool_once(state, session_id, Some(step.id), &tool, params)
            .await?;
        Ok(step.next.clone())
    }
}
