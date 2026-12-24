use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── tool_call ──
///
/// 按流程规定机械地跑一次工具：**固定参数、不问审批、不起 LLM 循环**。
/// 跑完把结果落一条消息，然后照常往下游走。
///
/// 与 `send_command` 的分水岭：那个要跑一整轮消息循环（LLM + 工具 + token）；
/// 这个只是「到点了，去把这个工具执行掉」，确定性、可预期、不花钱。
///
/// `config`：
/// ```yaml
/// config:
///   tool: fs.read_file          # 必填，内部名（带点）
///   params: { path: a.txt }     # 必填，固定参数，不做模板渲染
/// ```
pub struct ToolCallExecutor;

#[async_trait::async_trait]
impl StepExecutor for ToolCallExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Uuid>, String> {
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
        // 不给 `null` 留口子：工具的入参一律当对象处理，写成 null 等于没写。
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
