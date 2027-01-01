//! 历史消息候选 API：输入框 `#` 的补全来源。
//!
//! 指令库（`/api/instructions*`）已删除，候选只剩「我发过的话」。

use crate::repositories::message;
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

type R = Result<Json<Value>, (StatusCode, String)>;

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

#[derive(Deserialize)]
pub(crate) struct HistoryQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

/// GET /api/history/user?q=&limit=10 —— 历史 user 消息正文候选。
pub(crate) async fn user_texts(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HistoryQuery>,
) -> R {
    let limit = query.limit.unwrap_or(10).min(200);
    let texts = message::user_texts(&state.sea_db, &query.q, limit)
        .await
        .map_err(err)?;

    let items: Vec<Value> = texts
        .into_iter()
        .map(|text| serde_json::json!({ "text": text }))
        .collect();
    Ok(Json(serde_json::json!(items)))
}
