use crate::flow::StepExecutor;
use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

/// ── switch_mode ──
///
/// **只切模式**，外加一条自己的切换记录。不写 `scene`、不分段 —— 分段是
/// `scene` 节点的职责，两者分开之后「想分一段」不必顺手切个模式。
pub struct SwitchModeExecutor;

#[async_trait::async_trait]
impl StepExecutor for SwitchModeExecutor {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        _input: &serde_json::Value,
    ) -> Result<Vec<Uuid>, String> {
        let mode_id = step
            .config
            .get("mode_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| "switch_mode 缺少 mode_id".to_string())?;

        state.set_session_mode(session_id, mode_id).await?;

        // 把新模式写进会话的运行时状态 —— **切完立即生效**，所有「要读模式」的
        // 地方（裁决、`flow.get_mode`、`tool.list` 的标注列）都从这一份读。
        // 先 `load` 保证 sop_name 已从库读齐，再解析出新模式，最后写回内存。
        let live = state.runs.live(&session_id, state).await;
        let sop_name = live.sop_name.read().unwrap().clone();
        let cfg = sop_name
            .as_deref()
            .and_then(|n| crate::sop_config(state, n));
        let parsed = crate::agent::round_policy::load_mode(
            &state.sops,
            sop_name.as_deref(),
            Some(mode_id),
            &cfg,
        );
        live.set_mode(parsed);

        // 只存模式 id，不存模式名 —— 名字可能被事后改，展示时按 id 现查。
        let step_name = super::scene_name(step);
        let msg = crate::repositories::message::create_mode(
            &state.sea_db,
            session_id,
            step.id,
            &step_name,
            mode_id,
        )
        .await
        .map_err(|e| format!("写模式切换记录失败: {e}"))?;

        // 和流程发指令走同一条通道，正在看页面的前端立刻长出这条记录。
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        // 切完之后立刻把新模式摊开给模型看：免确认哪些、需确认哪些、哪些未授权。
        //
        // 为什么要主动播这一下：模式只影响放行，不进系统提示词 —— 模型切完
        // 之后没有任何途径知道自己换了模式，于是要么白解释一通，要么以为
        // 某个危险工具免确认就直接发出去。
        //
        // 失败**不阻断流程**：这只是一条信息公告，模式已经切成功了，
        // 这里再把整个节点判成失败反而是倒退。所以只打日志。
        if let Err(e) = super::call_tool_once(
            state,
            session_id,
            Some(step.id),
            "flow.get_mode",
            serde_json::json!({}),
        )
        .await
        {
            eprintln!("⚠️ 切换模式后播报 flow.get_mode 失败（不影响流程推进）: {e}");
        }

        Ok(step.next.clone())
    }
}
