//! 三个节点执行器。
//!
//! 执行器只做「把本节点该干的事干完」，然后返回下一步要启动的端点列表。
//! 外部能力从 `AppState` 拿：全局的东西（DB、SOP、广播、run 能力）在 `state` 上，
//! 会话状态在 `state.runs.sessions` 上。执行器本身不持有全局状态。
//!
//! 以前这里有一层 `FlowCtx`，把 `db` / `sops` / `flow_state_tx` / `runs` 从
//! `AppState` 抄一遍 —— 那些字段本来就是 `AppState` 的，抄一份只是平行结构。

use crate::AppState;
use std::sync::Arc;
use uuid::Uuid;

pub mod prune;
pub mod scene;
pub mod send_command;
pub mod switch_mode;
pub mod tool_call;
pub mod user_talk;

pub use prune::PruneExecutor;
pub use scene::SceneExecutor;
pub use send_command::SendCommandExecutor;
pub use switch_mode::SwitchModeExecutor;
pub use tool_call::ToolCallExecutor;
pub use user_talk::UserTalkExecutor;

/// `send_command` 节点配置（存在 flow_steps.config 里）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct SendCommandConfig {
    #[serde(default)]
    pub content: String,
    /// `None` = 没配，跑的时候跟随会话实时开关。
    #[serde(default)]
    pub thinking: Option<bool>,
    #[serde(default)]
    pub trust_level: Option<u8>,
    #[serde(default)]
    pub model_id: Option<String>,
    /// 本轮工具循环上限。`None` / `0` = 不限制。
    #[serde(default)]
    pub max_loops: Option<u32>,
    /// 本轮产生的消息默认打 `keep` 标记。
    ///
    /// 打了之后 prune 不会删它们（prune 只动 `action IS NULL` 的）。
    /// 也正因为带着 `keep`，它们不会走窗口裁剪 —— 这是有意的：
    /// 「这一轮要留」就该原样留，不该被简写成一行。
    #[serde(default)]
    pub keep_turn: bool,
    /// 执行这一轮之前，先要用户输入一段文字，**前置拼到 `content` 之前**。
    ///
    /// 不是为了「模板」而模板：真正的需求是「固定长指令 + 本次一句话」。
    /// 开了之后，`drive` 走到这个节点会**停下等输入**（和 `user_talk` 一样的
    /// 安全停点），用户提交后才拼内容、起这一轮。
    ///
    /// 为什么不在这里直接 `await` 一个信号：本项目的流程推进是无状态的
    /// （见 `flow` 模块文档），阻塞等待会让刷新页面后没人能唤醒、进程重启丢状态。
    #[serde(default)]
    pub attach_input: bool,
    /// 用户输入框的提示语（如「这次要写什么」）。空 = 前端用默认文案。
    ///
    /// 前端直接读 `flow_state.current_step.config`，Rust 侧不读它。
    #[serde(default)]
    #[allow(dead_code)]
    pub input_hint: Option<String>,
}

/// 分隔线 / 切换记录上显示的名字。
///
/// 空标题时退回节点 id 前 8 位 —— 消息列表里留一条空白分隔线等于没写，
/// 用户既看不出「这一段叫什么」，也没法回头定位到流程里的哪个节点。
pub(crate) fn scene_name(step: &crate::sop::StepNode) -> String {
    let t = step.title.trim();
    if t.is_empty() {
        step.id.to_string().chars().take(8).collect()
    } else {
        t.to_string()
    }
}

/// 直接跑一个工具并落消息。**不过策略、不问审批**。
///
/// 参数是流程作者写死的，没有模型参与，所以不需要审批。
/// `switch_mode` 播报 `flow.get_mode` 和 `tool_call` 节点共用这一段。
///
/// 用 `execute_with`：`execute_rich` 会退回不带上下文的 `execute`，
/// 而 fs.* 的工作目录只从 `ToolContext` 来。
///
/// `step_id` 可为 `None` —— 输入框手敲（`POST /api/tools/run`）在纯对话会话
/// 没有节点可挂；流程节点传 `Some`，计数（`tool_usage`）靠它。
pub(crate) async fn call_tool_once(
    state: &Arc<AppState>,
    session_id: Uuid,
    step_id: Option<Uuid>,
    tool: &str,
    params: serde_json::Value,
) -> Result<(), String> {
    let Some(t) = state.registry.get(tool) else {
        return Err(format!("工具没注册: {tool}"));
    };

    state.runs.live(&session_id, state).await;
    // 节点直调工具，不经元工具；授权表用不上（`tool.list` 在节点里也调不到）。
    let tctx = state.tool_context(session_id, &Uuid::new_v4().to_string());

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
        &state.sea_db,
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
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(msg).unwrap_or(serde_json::Value::Null),
        });
    }

    if is_error {
        return Err(outcome.content);
    }
    Ok(())
}
