use super::downstream;
use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── user_talk ──
///
/// **不阻塞**。无状态化之后它是 `drive` 的终止条件：引擎看到这个类型就停下，
/// 把「等用户点哪张卡片」交给前端。执行到这里返回下游列表，那些就是卡片。
pub struct UserTalkExecutor;

#[async_trait::async_trait]
impl StepExecutor for UserTalkExecutor {
    async fn execute(
        &self,
        _state: &Arc<AppState>,
        _session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        // 下游 = 连线出口 + 可选的 jump_to 直达（已在 downstream 内去重合并）
        Ok(downstream(step))
    }
}
