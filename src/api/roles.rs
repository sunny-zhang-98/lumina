use crate::models;
use crate::repositories;
use crate::AppState;
use axum::{extract::{Path, State}, Json};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

/// GET /api/roles
pub(crate) async fn list_roles(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<models::role::Role>>, String> {
    repositories::role::RoleRepository::find_all(&state.sea_db)
        .await
        .map(Json)
        .map_err(|e| format!("Failed to fetch roles: {e}"))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateRoleBody {
    name: String,
    system_prompt: String,
    tools: Vec<models::role::ToolSetting>,
    default_model_id: Option<String>,
    #[serde(default)]
    state_selection: Vec<String>,
    /// 默认工作模式（放行策略）。可空。
    #[serde(default)]
    default_mode_id: Option<Uuid>,
    /// 是否下发四个元工具。缺省 = 不开。
    #[serde(default)]
    meta_tools: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateRoleBody {
    system_prompt: Option<String>,
    tools: Option<Vec<models::role::ToolSetting>>,
    default_model_id: Option<String>,
    state_selection: Option<Vec<String>>,
    /// 默认工作模式。`Some(None)` 才是「清空」—— 这里用双层 Option 是为了区分
    /// 「没传」和「传了 null」，和流程的 `start_step_id` 同一个套路。
    #[serde(default, deserialize_with = "double_option")]
    default_mode_id: Option<Option<Uuid>>,
    /// 是否下发元工具。`None` = 不改。
    meta_tools: Option<bool>,
}

/// 把 JSON 的 `null` 和「字段缺失」区分开。
fn double_option<'de, D>(d: D) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(d)?))
}

/// POST /api/roles
pub(crate) async fn create_role(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateRoleBody>,
) -> Result<Json<models::role::Role>, String> {
    let role = repositories::role::RoleRepository::create(&state.sea_db, &body.name, &body.system_prompt, &body.tools, body.default_model_id.as_deref(), &body.state_selection, body.meta_tools)
        .await
        .map(Json)
        .map_err(|e| format!("Create failed: {e}"))?;
    // 默认工作模式是新建时就能填的（和 update 同一列），单独写一发。
    if let Some(mid) = body.default_mode_id {
        crate::repositories::role_flow::set_mode(&state.sea_db, role.id, Some(mid))
            .await
            .map_err(|e| format!("set default mode: {e}"))?;
    }
    Ok(role)
}

/// PUT /api/roles/:id
pub(crate) async fn update_role(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateRoleBody>,
) -> Result<Json<models::role::Role>, String> {
    let role = repositories::role::RoleRepository::find_by_id(&state.sea_db, id)
        .await
        .map_err(|e| format!("Database error: {e}"))?
        .ok_or_else(|| "Role not found".to_string())?;

    let system_prompt = body.system_prompt.unwrap_or(role.system_prompt);
    let tools = body.tools.unwrap_or(role.tools);

    let default_model_id = body.default_model_id.or(role.default_model_id);

    let state_selection = body.state_selection.unwrap_or(role.state_selection);

    let meta_tools = body.meta_tools.unwrap_or(role.meta_tools);

    let role = repositories::role::RoleRepository::update(&state.sea_db, id, &system_prompt, &tools, default_model_id.as_deref(), &state_selection, meta_tools)
        .await
        .map_err(|e| format!("Update failed: {e}"))?
        .ok_or_else(|| "Role not found after update".to_string())?;

    // 默认工作模式单独写一列
    if let Some(m) = body.default_mode_id {
        crate::repositories::role_flow::set_mode(&state.sea_db, id, m)
            .await
            .map_err(|e| format!("set default mode: {e}"))?;
    }

    // 先更新缓存再返回：下一次 LLM call 就该看到新策略，不必等下一轮对话。
    crate::refresh_role_cache(&state, id).await;
    Ok(Json(role))
}

/// DELETE /api/roles/:id
pub(crate) async fn delete_role(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, String> {
    let deleted = repositories::role::RoleRepository::delete(&state.sea_db, id)
        .await
        .map_err(|e| format!("Delete failed: {e}"))?;
    if deleted {
        // 摘掉缓存，别让已删除的角色还能被会话切过去
        crate::refresh_role_cache(&state, id).await;
        Ok(Json(serde_json::json!({"ok": true})))
    } else {
        Err("Role not found".to_string())
    }
}

