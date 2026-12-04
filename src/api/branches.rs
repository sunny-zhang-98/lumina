//! 消息分叉（branch）的 HTTP handler。

use crate::repositories::branch;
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
pub(crate) struct ForkBody {
    /// 分叉点：父分支里的某条消息 id。
    fork_at: Uuid,
}

/// POST /api/sessions/:id/branches — 从某条消息分叉出一个新分支，并切过去。
pub(crate) async fn create_branch(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<ForkBody>,
) -> Result<Json<serde_json::Value>, String> {
    // 分叉点必须是**用户消息**：新分支的第一条输入是用户的新提问，
    // 从助手回复处分叉会让新线以「没头没尾的模型独白」开头。
    let fork_msg = message::find_by_id(&state.sea_db, body.fork_at)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "分叉点消息不存在".to_string())?;
    if fork_msg.role != "user" {
        return Err("只能从用户消息处分叉".into());
    }

    let branch_id = branch::create(&state.sea_db, id, body.fork_at)
        .await
        .map_err(|e| format!("db: {e}"))?;
    SessionRepository::set_active_branch(&state.sea_db, id, Some(branch_id))
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(serde_json::json!({ "branch_id": branch_id })))
}

/// GET /api/sessions/:id/branches — 列会话的全部分支。
pub(crate) async fn list_branches(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, String> {
    let rows = branch::list_by_session(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(serde_json::json!({ "branches": rows })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SetActiveBranchBody {
    /// `null` = 回到根分支。
    branch_id: Option<Uuid>,
}

/// PUT /api/sessions/:id/active-branch — 切换当前分支。
pub(crate) async fn set_active_branch(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<SetActiveBranchBody>,
) -> Result<Json<serde_json::Value>, String> {
    SessionRepository::set_active_branch(&state.sea_db, id, body.branch_id)
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(
        serde_json::json!({ "ok": true, "active_branch_id": body.branch_id }),
    ))
}

/// GET /api/sessions/:id/path — 当前分支的完整消息路径（前端渲染用）。
pub(crate) async fn session_path(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, String> {
    let branch = SessionRepository::active_branch(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?;
    // 前端渲染用，带上 scene。
    let msgs = message::find_path(&state.sea_db, id, branch, true)
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(serde_json::json!({ "messages": msgs })))
}
