//! 消息标记（action）与窗口阈值的 HTTP handler。

use crate::agent::context_token_estimate;
use crate::models::context::MessageAction;
use crate::repositories::message;
use crate::repositories::session::SessionRepository;
use crate::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub(crate) struct SetActionBody {
    /// `keep` / `compress` / `summarize` / `exclude`；`null` = 清除标记。
    action: Option<String>,
    /// summarize 动作的简写文本（前端可留空，由后端按该轮规则生成）。
    #[serde(default)]
    summarize_text: Option<String>,
}

/// PUT /api/messages/:id/action — 给一条消息设标记。
pub(crate) async fn set_message_action(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<SetActionBody>,
) -> Result<Json<serde_json::Value>, String> {
    let action = match &body.action {
        None => None,
        Some(s) => Some(
            MessageAction::from_str(s)
                .ok_or_else(|| format!("未知 action: {s}"))?
                .as_str(),
        ),
    };

    message::set_action(&state.sea_db, id, action)
        .await
        .map_err(|e| format!("db: {e}"))?;

    // summarize：写入简写文本（前端没给就先留空，下次渲染退回窗口默认）。
    if action == Some("summarize") {
        if let Some(text) = body.summarize_text.filter(|s| !s.is_empty()) {
            message::set_summarize_text(&state.sea_db, id, &text)
                .await
                .map_err(|e| format!("db: {e}"))?;
        }
    }

    // compress：有客户端就后台起压缩任务。
    if action == Some("compress") {
        if let Some(compress_llm) = &state.compress_llm {
            let Some(msg) = message::find_by_id(&state.sea_db, id)
                .await
                .map_err(|e| format!("db: {e}"))?
            else {
                return Err("message not found".into());
            };
            let db = state.sea_db.clone();
            let compress_llm = compress_llm.clone();
            let session_id = msg.session_id;
            tokio::spawn(async move {
                crate::agent::run_compress_jobs(&db, &compress_llm, session_id).await;
            });
        }
    }

    Ok(Json(serde_json::json!({ "ok": true, "action": action })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SetWindowsBody {
    win_from: i32,
    win_summarize: i32,
}

/// PUT /api/sessions/:id/windows — 设窗口两阈值。
pub(crate) async fn set_windows(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<SetWindowsBody>,
) -> Result<Json<serde_json::Value>, String> {
    SessionRepository::set_windows(&state.sea_db, id, body.win_from, body.win_summarize)
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SetActionsBody {
    ids: Vec<Uuid>,
    /// `keep` / `compress` / `summarize` / `exclude`；`null` = 清除标记。
    action: Option<String>,
}

/// PUT /api/messages/actions — 批量设标记（面板拖选后一次改）。语义同单条接口。
pub(crate) async fn set_message_actions(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SetActionsBody>,
) -> Result<Json<serde_json::Value>, String> {
    let action = match &body.action {
        None => None,
        Some(s) => Some(
            MessageAction::from_str(s)
                .ok_or_else(|| format!("未知 action: {s}"))?
                .as_str(),
        ),
    };

    let mut compress_session = None;
    for id in &body.ids {
        message::set_action(&state.sea_db, *id, action)
            .await
            .map_err(|e| format!("db: {e}"))?;
        // 批量只给锚点打标记时，compress 的摘要由后台任务按会话统一补
        if action == Some("compress") && compress_session.is_none() {
            if let Some(m) = message::find_by_id(&state.sea_db, *id)
                .await
                .map_err(|e| format!("db: {e}"))?
            {
                compress_session = Some(m.session_id);
            }
        }
    }

    if let (Some(llm), Some(sid)) = (&state.compress_llm, compress_session) {
        let db = state.sea_db.clone();
        let llm = llm.clone();
        tokio::spawn(async move {
            crate::agent::run_compress_jobs(&db, &llm, sid).await;
        });
    }

    Ok(Json(
        serde_json::json!({ "ok": true, "action": action, "count": body.ids.len() }),
    ))
}

/// GET /api/sessions/:id/context-tokens — 当前窗口 + 标记下的上下文 token 估算。
pub(crate) async fn session_context_tokens(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, String> {
    let total = context_token_estimate(&state.sea_db, id, &state.registry).await?;
    Ok(Json(serde_json::json!({ "total": total })))
}
