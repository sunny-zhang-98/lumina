//! 工作模式 API：元工具（`tool.invoke`）路径的放行策略。
//!
//! 与角色的工具策略是两条互不叠加的路径 —— 这里的规则只管「模型通过
//! `tool.invoke` 间接调用某个工具时放不放行」。

use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

fn bad(msg: impl Into<String>) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.into())
}

fn internal(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// GET /api/work-modes —— 全部工作模式。
pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let rows = crate::repositories::work_mode::list(&state.sea_db)
        .await
        .map_err(internal)?;
    Ok(Json(serde_json::json!(rows)))
}

/// GET /api/work-modes/{id} —— 单个工作模式。编辑器要拿它回填表单。
pub async fn get(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let id = Uuid::parse_str(&id).map_err(|_| bad("invalid mode id"))?;
    let row = crate::repositories::work_mode::find(&state.sea_db, id)
        .await
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "work mode not found".to_string()))?;
    Ok(Json(serde_json::json!(row)))
}

#[derive(Deserialize)]
pub struct ModeBody {
    pub name: String,
    /// `{ "工具名": bool }`。缺省 = 空表（什么都不放行）。
    #[serde(default)]
    pub tool_auto_run: Option<serde_json::Value>,
    /// `{ "工具名": ["策略id"] }`。缺省 = 空表。
    #[serde(default)]
    pub tool_policies: Option<serde_json::Value>,
}

/// POST /api/work-modes
pub async fn create(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ModeBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let auto_run = body.tool_auto_run.unwrap_or_else(|| serde_json::json!({}));
    let policies = body.tool_policies.unwrap_or_else(|| serde_json::json!({}));
    let row = crate::repositories::work_mode::create(&state.sea_db, &body.name, auto_run, policies)
        .await
        .map_err(|e| bad(format!("创建工作模式失败: {e}")))?;
    Ok(Json(serde_json::json!(row)))
}

/// PUT /api/work-modes/{id} —— 三个字段任意子集，没传的不动。
pub async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<ModeBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let id = Uuid::parse_str(&id).map_err(|_| bad("invalid mode id"))?;
    let row = crate::repositories::work_mode::update(
        &state.sea_db,
        id,
        Some(&body.name),
        body.tool_auto_run,
        body.tool_policies,
    )
    .await
    .map_err(|e| bad(format!("更新工作模式失败: {e}")))?;
    Ok(Json(serde_json::json!(row)))
}

/// DELETE /api/work-modes/{id}
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let id = Uuid::parse_str(&id).map_err(|_| bad("invalid mode id"))?;
    let ok = crate::repositories::work_mode::delete(&state.sea_db, id)
        .await
        .map_err(internal)?;
    Ok(Json(serde_json::json!({ "deleted": ok })))
}
