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
struct NoRunner;

#[async_trait::async_trait]
impl crate::tools::ToolRunner for NoRunner {
    async fn list(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }

    async fn detail(&self, _name: &str) -> Option<serde_json::Value> {
        None
    }

    async fn invoke(
        &self,
        name: &str,
        _params: serde_json::Value,
    ) -> Result<crate::tools::ToolOutcome, String> {
        Err(format!("tool_call 节点不能通过元工具调用 {name}"))
    }
}

pub struct AppRunRunner {
    pub state: Arc<AppState>,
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
        let handle = crate::agent::start_turn(
            &self.state,
            session_id,
            crate::agent::TurnRequest {
                content: Some(content),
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

    async fn switch_mode(&self, session_id: Uuid, mode_id: Uuid) -> Result<(), String> {
        self.state.set_session_mode(session_id, mode_id).await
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
            &step.title,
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
    /// 为什么可以绕过审批：`tool_call` 节点的参数是**流程作者写死在 sop.yaml 里**的，
    /// 不是模型临时生成的。审批存在的意义是「拦住模型乱来的那一下」，而这里根本没有
    /// 走 execute_with 而不是 execute_rich：后者的默认实现会退回不带上下文的
    /// execute，而本机工具（fs.*）的工作目录只从 ToolContext 里来，
    /// 那样节点一跑就报「需要会话上下文」。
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

        let live = self.state.runs.live(&session_id);
        // 工作目录落库，内存里的可能还没对齐（进程重启后），先跟库对齐一次。
        live.ensure_workspace_root(&self.state.sea_db, session_id).await;
        let tctx = crate::tools::ToolContext::new(
            session_id.to_string(),
            Uuid::new_v4().to_string(),
            &live,
            self.state.staging.clone(),
        );

        // 失败也落消息：这条记录是用户唯一能看见「节点到底跑出了什么」的地方，
        // 只报错不落库，刷新后现场就没了。
        //
        // `params` 既是被执行的那份，也是 `tool_use` 里要记的那份 —— 模型看到的
        // 调用与实际执行的必须完全一致，所以先克隆一份，别让 execute 拿走它。
        let params_for_use = params.clone();
        let (outcome, is_error) = match t.execute_with(params, &tctx, &NoRunner).await {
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
