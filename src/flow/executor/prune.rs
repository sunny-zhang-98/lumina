use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── prune ──
///
/// 把「当前场景段」里没打标记的**用户输入**标成删除。**只标，不删**。
///
/// 场景段 = 会话里最后一条 `scene` 消息之后（含它自己）的全部消息。
/// 只动 `role = "user"` 的锚点 —— 轮的处置由锚点决定，助手消息 `NULL` 自动跟随
/// 锚点一起消失，所以不必逐条标助手。
/// 已经标过 `keep` 的（例如摘要节点产出的自保持消息、`keep_turn` 那一轮）
/// 不受影响 —— 所以典型的用法是：
///
/// ```text
/// send_command(摘要) → 产出一条 keep 消息
/// prune              → 本轮其余过程消息全部标记删除
/// ```
pub struct PruneExecutor;

#[async_trait::async_trait]
impl StepExecutor for PruneExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Uuid>, String> {
        crate::repositories::message::prune_current_scene(&state.sea_db, session_id)
            .await
            .map_err(|e| format!("prune 失败: {e}"))?;
        Ok(step.next.clone())
    }
}
