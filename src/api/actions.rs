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
    /// `keep` / `summarize` / `exclude`；`null` = 清除标记。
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
    /// `keep` / `summarize` / `exclude`；`null` = 清除标记。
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

    for id in &body.ids {
        message::set_action(&state.sea_db, *id, action)
            .await
            .map_err(|e| format!("db: {e}"))?;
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
