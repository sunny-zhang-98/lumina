use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── scene ──
///
/// 开一个新的场景段：只写一条 `scene` 记录，**不碰模式、不碰工具**。
///
/// 这条记录有两个作用，都和权限无关：
/// - 消息列表里的分隔线（用户看得出「从这儿开始是新的一段」）；
/// - **prune 的分段边界** —— 一段 = 最后一条 scene 之后的全部消息。
///
/// 名字取节点 `title`，空标题退回节点 id：消息列表里留一条空白分隔线等于没写。
pub struct SceneExecutor;

#[async_trait::async_trait]
impl StepExecutor for SceneExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Uuid>, String> {
        let msg = crate::repositories::message::create_scene(
            &state.sea_db,
            session_id,
            step.id,
            &super::scene_name(step),
        )
        .await
        .map_err(|e| format!("写 scene 记录失败: {e}"))?;

        // 广播出去，让正在看页面的前端立刻长出这条记录（和流程发指令同一条通道）。
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        Ok(step.next.clone())
    }
}
