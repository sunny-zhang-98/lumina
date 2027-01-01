//! 起一轮对话的公共入口 —— 前端发消息和流程发指令共用，消除重复实现。
//!
//! 事件全走 WS（`ServerFrame::Event`），这里不碰 SSE。`start_turn` 只做：
//! 落消息（可选）→ 等空闲 → `runs.start` → 解析参数 → spawn `run_agent_loop`。
//! 返回的 `TurnHandle::wait()` 供需要「等这轮结束」的调用方（流程执行器）用。

use crate::models::agent_types::LlmClient;
use crate::models::trust;
use crate::repositories::session::SessionRepository;
use crate::AppState;
use std::sync::Arc;
use tokio::sync::Notify;
use uuid::Uuid;

/// 起一轮时需要的输入。字段全部可选 —— 谁给谁说了算。
#[derive(Default)]
pub struct TurnRequest {
    /// 本轮用的 SOP 名。`None` = 用会话绑定的那份。
    pub sop_name: Option<String>,
    /// 思考开关。`None` = 用会话/默认；`Some` = 强制覆盖。
    pub thinking: Option<bool>,
    pub model_id: Option<String>,
    pub trust_level: Option<u8>,
    /// 工具循环上限（= 流程的 max_loops）。`None` = 不限制。
    pub max_iterations: Option<u32>,
    /// 产生这一轮消息的流程节点 id。`None` = 用户手打的消息，不来自任何节点。
    pub step_id: Option<Uuid>,
    /// 这一轮落库的消息是否直接标成 `keep`（= 流程指令节点的 `keep_turn`）。
    ///
    /// 插入时直接带上，不做事后补标。打了之后 prune 不会删它们。
    pub keep_turn: bool,
    /// 本轮禁用工具放行（`false` 为默认，`TurnRequest` 靠 `derive(Default)` 免改）。
    pub disable_tools: bool,
    /// 起 run 前是否等会话里已有一轮跑完（流程发指令必须排队）。
    pub wait_for_idle: bool,
}

/// 一轮对话的句柄：`wait()` = 等它结束。
pub struct TurnHandle {
    done: Arc<Notify>,
    session_id: Uuid,
    runs: crate::agent::hub::RunManager,
}

impl TurnHandle {
    /// 等到这轮结束：run 从 active 表消失即视为完成（panic 也会走 Drop 摘除）。
    pub async fn wait(&self) {
        loop {
            let waiter = self.done.notified();
            tokio::pin!(waiter);
            waiter.as_mut().enable();
            if self.runs.get(&self.session_id).is_none() {
                return;
            }
            tokio::select! {
                _ = waiter => { if self.runs.get(&self.session_id).is_none() { return; } }
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                    if self.runs.get(&self.session_id).is_none() { return; }
                }
            }
        }
    }
}

/// 等到会话没有活跃 run（有上限，避免流程节点永远挂死）。
async fn wait_until_idle(state: &Arc<AppState>, session_id: Uuid) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
    loop {
        if state.runs.get(&session_id).is_none() {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            eprintln!("flow start_turn: 等待会话 {session_id} 空闲超时");
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

/// 启动一轮。返回句柄；调用方决定要不要 `wait()`。
///
/// 参数解析、`runs.start`、`run_agent_loop` 全在这一处 —— `chat_stream` 和
/// 流程执行器不再各自复制一份。
pub async fn start_turn(
    state: &Arc<AppState>,
    session_id: Uuid,
    req: TurnRequest,
) -> Result<TurnHandle, String> {
    // 1. 排队（可选）再起 run。
    if req.wait_for_idle {
        wait_until_idle(state, session_id).await;
    }
    // 状态先读齐 —— `start` 只要 `live`，读库这一步归这里。
    let live = state.runs.live(&session_id, state).await;
    let guard = loop {
        match state.runs.start(Arc::clone(&live)) {
            Ok(g) => break g,
            Err(_) => {
                if !req.wait_for_idle {
                    // 与 chat_stream 对齐：不排队时，已经在跑就当作成功了。
                    return Err("run-conflict".to_string());
                }
                wait_until_idle(state, session_id).await;
                if state.runs.get(&session_id).is_some() {
                    return Err("会话始终不空闲，无法起这一轮".to_string());
                }
            }
        }
    };
    let tx = guard.tx();

    // 3. 解析 SOP 配置 / trust / thinking / model。
    //
    // SOP 名从请求里来（流程发指令时透传），没有就用会话绑定的那份。
    // 两者都没有 = 纯对话会话，`sop_config` 为 `None`，走无 SOP 的路径。
    let sop_name = match req.sop_name.clone() {
        Some(n) => Some(n),
        None => SessionRepository::sop_name(&state.sea_db, session_id)
            .await
            .ok()
            .flatten(),
    };
    let sop_config = sop_name.as_deref().and_then(|n| {
        let stack = live.scene_stack();
        if stack.is_empty() {
            return None;
        }
        crate::agent::scene_config::build_stack(state, n, &stack)
    });

    let level = match req.trust_level {
        Some(l) => Some(l),
        None => SessionRepository::trust_level(&state.sea_db, session_id)
            .await
            .ok()
            .flatten()
            .map(|v| v as u8),
    };
    let trust = trust::resolve(level, state.max_output_ceiling);

    // 思考开关**不在这里解析**：loop 每轮从 `SessionLive.thinking` 现读，
    // 这样界面上改完立即影响下一次 LLM 调用。`req.thinking` 保留给将来
    // 需要「本轮强制覆盖」的场景，当前不参与决策。

    // 先取需要的字段，读完就放锁 —— 后面要 await，不能持锁。
    // 模型吃不下图时**不拒绝**，由 `apply::apply_actions` 把历史里的图片块
    // 降级成 `[图片]` 文字占位。见那边 `vision` 参数的说明。
    let (api_key, base_url, api_model_name) = {
        let resolver = state.model_resolver.read().await;
        let model_id = req
            .model_id
            .or_else(|| {
                sop_config
                    .as_ref()
                    .and_then(|rc| rc.default_model_id.clone())
            })
            .unwrap_or_else(|| resolver.default_model_id.clone());
        let entry = resolver
            .resolve(&model_id)
            .ok_or_else(|| format!("未知模型: {model_id}"))?;
        (
            entry.api_key.clone(),
            entry.base_url.clone(),
            entry.api_model_name.clone(),
        )
    };

    let llm = LlmClient::new(api_key, base_url, api_model_name);

    // 4. spawn 跑；用 run 生命周期做完成通知。
    //
    // 先把会话状态从库里读齐（`sop_name` / 工作目录 / 模式）—— loop 每轮要现读
    // 这些（改目录立即生效），不能指望它们在内存里已经就位。
    state.runs.live(&session_id, state).await;

    let spec = super::env::RunSpec {
        session_id,
        step_id: req.step_id,
        keep_turn: req.keep_turn,
        disable_tools: req.disable_tools,
        sop_config,
        trust,
        thinking_override: req.thinking,
        max_iterations: req.max_iterations,
        llm,
    };
    let err_tx = tx.clone();
    let env = super::env::RunEnv::bind(Arc::clone(state), tx, spec);

    let done = Arc::new(Notify::new());
    let done2 = Arc::clone(&done);
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(e) = crate::agent::run_agent_loop(&env).await {
            eprintln!("flow start_turn: agent loop 错误: {e}");
            // 错误必须**推给前端**：以前只打日志，界面上就是「消息发出去然后没了」。
            // `Err` 来自 loop 里 `?` 冒上去的调用（如 LLM 请求直接被拒），那条路径
            // 不走 `SseEvent::Error`，只能在这里补。流中途的错误由 `stream.rs` 自己发。
            let _ = err_tx.send(crate::models::agent_types::SseEvent::Error {
                message: e.message.clone(),
                code: Some(e.code),
            }).await;
        }
        done2.notify_waiters();
    });

    Ok(TurnHandle {
        done,
        session_id,
        runs: state.runs.clone(),
    })
}
