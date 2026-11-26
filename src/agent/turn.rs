//! 起一轮对话的公共入口 —— 前端发消息和流程发指令共用，消除重复实现。
//!
//! 事件全走 WS（`ServerFrame::Event`），这里不碰 SSE。`start_turn` 只做：
//! 落消息（可选）→ 等空闲 → `runs.start` → 解析参数 → spawn `run_agent_loop`。
//! 返回的 `TurnHandle::wait()` 供需要「等这轮结束」的调用方（流程执行器）用。

use crate::models::agent_types::{LlmClient, ThinkingConfig};
use crate::models::trust;
use crate::repositories::session::SessionRepository;
use crate::AppState;
use std::sync::Arc;
use tokio::sync::Notify;
use uuid::Uuid;

/// 起一轮时需要的输入。字段全部可选 —— 谁给谁说了算。
#[derive(Default)]
pub struct TurnRequest {
    /// 要落库的用户消息正文。`None` = 消息已由别处（post_message）落过，不重复落。
    pub content: Option<String>,
    pub role_id: Option<Uuid>,
    /// 思考开关。`None` = 用会话/默认；`Some` = 强制覆盖。
    pub thinking: Option<bool>,
    pub model_id: Option<String>,
    pub trust_level: Option<u8>,
    /// 工具循环上限（= 流程的 max_loops）。`None` = 不限制。
    pub max_iterations: Option<u32>,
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
    // 1. 落消息（可选）。
    if let Some(text) = req.content.clone() {
        use crate::repositories::session::MessageRepository;
        let blocks = vec![serde_json::json!({ "type": "text", "text": text })];
        let msg = MessageRepository::create(
            &state.sea_db,
            session_id,
            "user",
            &blocks,
            req.role_id,
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        // 广播出去：流程发指令没有前端点击，只能靠这条让前端长出气泡。
        // 自己打字时前端会按 message.id 去重，重复收到不会长出两条。
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });
    }

    // 2. 排队（可选）再起 run。
    if req.wait_for_idle {
        wait_until_idle(state, session_id).await;
    }
    let guard = loop {
        match state.runs.start(session_id) {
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

    // 3. 解析角色 / trust / thinking / model（与 chat_stream 同源）。
    let role_id_str = req.role_id.map(|u| u.to_string());
    let role_config =
        crate::resolve_role_config(&state.sea_db, role_id_str.as_deref()).await?;

    let level = match req.trust_level {
        Some(l) => Some(l),
        None => SessionRepository::trust_level(&state.sea_db, session_id)
            .await
            .ok()
            .flatten()
            .map(|v| v as u8),
    };
    let trust = trust::resolve(level, state.max_output_ceiling);

    let thinking = match req.thinking {
        Some(true) => Some(ThinkingConfig::Enabled { budget_tokens: trust.budget_tokens }),
        Some(false) => Some(ThinkingConfig::Disabled),
        // 没配：跟随会话实时开关（SessionLive.thinking）。
        None => {
            let live = state.runs.live(&session_id);
            if live.thinking() {
                Some(ThinkingConfig::Enabled { budget_tokens: trust.budget_tokens })
            } else {
                Some(ThinkingConfig::Disabled)
            }
        }
    };

    // 先取需要的字段，读完就放锁 —— 后面要 await，不能持锁。
    let (api_key, base_url, api_model_name) = {
        let resolver = state.model_resolver.read().await;
        let model_id = req
            .model_id
            .or_else(|| role_config.as_ref().and_then(|rc| rc.default_model_id.clone()))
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
    let done = Arc::new(Notify::new());
    let done2 = Arc::clone(&done);
    let state2 = Arc::clone(state);
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(e) = crate::agent::run_agent_loop(
            &llm,
            &state2.registry,
            &state2.plugins,
            &state2.sea_db,
            session_id,
            req.role_id,
            role_config,
            tx,
            state2.pending_notifies.clone(),
            state2.approvals.clone(),
            thinking,
            trust,
            req.max_iterations,
            state2.runs.live(&session_id),
            &state2.model_resolver,
            &state2.role_cache,
        )
        .await
        {
            eprintln!("flow start_turn: agent loop 错误: {e}");
        }
        done2.notify_waiters();
    });

    Ok(TurnHandle {
        done,
        session_id,
        runs: state.runs.clone(),
    })
}
