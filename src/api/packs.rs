//! 策略用例的历史参数：某工具最近的真实调用参数，用来挑成用例。

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;

use crate::AppState;

pub type ApiErr = (StatusCode, String);

#[derive(Debug, Deserialize)]
pub struct ToolInputsQuery {
    pub tool: String,
    pub limit: Option<u64>,
}

/// GET /api/packs/tool-inputs?tool=xxx
pub async fn tool_inputs(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ToolInputsQuery>,
) -> Result<Json<Vec<serde_json::Value>>, ApiErr> {
    let rows = crate::repositories::message::recent_tool_calls(
        &state.sea_db,
        &q.tool,
        q.limit.unwrap_or(50).clamp(1, 200),
    )
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(rows.into_iter().map(|r| r.params).collect()))
}
