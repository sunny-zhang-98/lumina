use crate::flow::StepExecutor;
use crate::sop::spec::Next;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── user_talk ──
///
/// **不阻塞**。它是 `drive` 的终止条件：引擎看到这个类型就停下，
/// 把「等用户点哪张卡片」交给前端。执行到这里返回下游列表，那些就是卡片。
pub struct UserTalkExecutor;

#[async_trait::async_trait]
impl StepExecutor for UserTalkExecutor {
    async fn execute(
        &self,
        _state: &Arc<AppState>,
        _session_id: Uuid,
        _scene: &str,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Next>, String> {
        // 下游就是连线出口
        Ok(step.next.clone())
    }
}
