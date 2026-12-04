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

/// 分隔线 / 切换记录上显示的名字。
///
/// 空标题时退回节点 id 前 8 位 —— 消息列表里留一条空白分隔线等于没写，
/// 用户既看不出「这一段叫什么」，也没法回头定位到流程里的哪个节点。
fn scene_name(step: &crate::sop::StepNode) -> String {
    let t = step.title.trim();
    if t.is_empty() {
        step.id.to_string().chars().take(8).collect()
    } else {
        t.to_string()
    }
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
        // 这是流程指令节点：先把指令落成一条 user 消息（框架不知道消息从哪来，
        // 落库是节点自己的事），再起这一轮。
        use crate::repositories::session::MessageRepository;
        let blocks = vec![serde_json::json!({ "type": "text", "text": content })];
        let msg = MessageRepository::create(
            &self.state.sea_db,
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
        let _ = self.state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        let handle = crate::agent::start_turn(
            &self.state,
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
        Ok(())
    }

    /// 切模式 + 写一条 `mode` 记录。
    ///
    /// 顺序是**先切后写**：记录代表「已经切过去了」，反过来会留下一条
    /// 「说要切但没切」的假记录（切失败时流程本来就停了，那条记录不该存在）。
    async fn switch_mode(
        &self,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        mode_id: Uuid,
    ) -> Result<(), String> {
        self.state.set_session_mode(session_id, mode_id).await?;

        // 把新模式写进会话的运行时状态 —— **切完立即生效**，所有「要读模式」的
        // 地方（裁决、`flow.get_mode`、`tool.list` 的标注列）都从这一份读。
        // 先 `load` 保证 sop_name 已从库读齐，再解析出新模式，最后写回内存。
        let live = self.state.runs.load(session_id, &self.state).await;
        let sop_name = live.sop_name.read().unwrap().clone();
        let cfg = sop_name.as_deref().and_then(|n| crate::sop_config(&self.state, n));
        let parsed = crate::agent::round_policy::load_mode(
            &self.state.sops,
            sop_name.as_deref(),
            Some(mode_id),
            &cfg,
        );
        live.set_mode(parsed);

        // 只存模式 id，不存模式名 —— 名字可能被事后改，展示时按 id 现查。
        let step_name = scene_name(step);
        let msg = crate::repositories::message::create_mode(
            &self.state.sea_db,
            session_id,
            step.id,
            &step_name,
            mode_id,
        )
        .await
        .map_err(|e| format!("写模式切换记录失败: {e}"))?;

        // 和流程发指令走同一条通道，正在看页面的前端立刻长出这条记录。
        let _ = self.state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });
        Ok(())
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
            &scene_name(step),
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

    /// 直接跑一个工具并落消息。**不过策略、不问审批**。
    ///
    /// 参数是流程作者写死的，没有模型参与，所以不需要审批。
    ///
    /// 用 `execute_with`：`execute_rich` 会退回不带上下文的 `execute`，
    /// 而 fs.* 的工作目录只从 `ToolContext` 来。
    async fn call_tool(
        &self,
        session_id: Uuid,
        step_id: Uuid,
        tool: &str,
        params: serde_json::Value,
    ) -> Result<(), String> {
        let Some(t) = self.state.registry.get(tool) else {
            return Err(format!("tool_call 节点要调的工具没注册: {tool}"));
        };

        self.state.runs.load(session_id, &self.state).await;
        // 节点直调工具，不经元工具；授权表用不上（`tool.list` 在节点里也调不到）。
        let tctx = self.state.tool_context(session_id, &Uuid::new_v4().to_string());

        // 失败也落消息：这条记录是用户唯一能看见「节点到底跑出了什么」的地方，
        // 只报错不落库，刷新后现场就没了。
        //
        // `params` 既是被执行的那份，也是 `tool_use` 里要记的那份 —— 模型看到的
        // 调用与实际执行的必须完全一致，所以先克隆一份，别让 execute 拿走它。
        let params_for_use = params.clone();
        let (outcome, is_error) = match t.execute_with(params, &tctx).await {
            Ok(o) => (o, false),
            Err(e) => (
                crate::tools::ToolOutcome::text(format!("工具执行错误: {e}")),
                true,
            ),
        };

        // 落成成对的两条消息：assistant(tool_use) + user(tool_result)。
        //
        // **必须成对**：API 要求 tool_result 一定有对应的 tool_use，只写后者会留下
        // 悬空引用，历史一旦带进上下文就会被拒。
        let msgs = crate::repositories::message::create_tool_call_pair(
            &self.state.sea_db,
            session_id,
            step_id,
            &tctx.tool_use_id,
            tool,
            &params_for_use,
            &outcome.content,
            outcome.render.as_ref(),
            is_error,
            outcome.display_name.as_deref(),
        )
        .await
        .map_err(|e| format!("tool_call 结果落库失败: {e}"))?;

        // 和流程发指令走同一条通道，正在看页面的前端立刻长出这两条。
        for msg in &msgs {
            let _ = self.state.user_message_tx.send(crate::UserMessageNotice {
                session_id,
                message: serde_json::to_value(msg).unwrap_or(serde_json::Value::Null),
            });
        }

        if is_error {
            return Err(outcome.content);
        }
        Ok(())
    }
}
