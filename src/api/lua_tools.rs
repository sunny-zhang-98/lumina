//! 组合工具的 HTTP API：CRUD + 写库后即时刷新注册表。
//!
//! 页面直连写库（人操作，不走审批）；与 `luamgr.*` 工具操作的是同一张表、同一套
//! 「写库 → 刷 registry」流程。

use crate::repositories::lua_tool::{self, ActiveModel};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use sea_orm::{ActiveModelTrait, Set};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

type R = Result<Json<Value>, (StatusCode, String)>;

fn sea(state: &Arc<AppState>) -> sea_orm::DatabaseConnection {
    state.sea_db.clone()
}

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn bad(msg: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.to_string())
}

/// GET /api/lua-tools
pub(crate) async fn list(State(state): State<Arc<AppState>>) -> R {
    let rows = lua_tool::list(&sea(&state)).await.map_err(err)?;
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
pub(crate) struct Body {
    name: String,
    #[serde(default)]
    chinese_name: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    description: String,
    #[serde(default = "empty_obj")]
    parameters: Value,
    script: String,
    #[serde(default)]
    params_html: Option<String>,
    #[serde(default)]
    result_html: Option<String>,
}

fn empty_obj() -> Value {
    json!({"type": "object", "properties": {}})
}

/// POST /api/lua-tools
pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    Json(b): Json<Body>,
) -> R {
    let db = sea(&state);
    let name = b.name.trim();
    if name.is_empty() {
        return Err(bad("缺少 name"));
    }
    let full = crate::tools::luatool::full_name(name).map_err(bad)?;
    if b.script.trim().is_empty() {
        return Err(bad("缺少 script"));
    }
    if lua_tool::find_by_name(&db, name).await.map_err(err)?.is_some() {
        return Err((StatusCode::CONFLICT, format!("工具 `{full}` 已存在")));
    }
    let row = ActiveModel {
        name: Set(name.to_string()),
        chinese_name: Set(if b.chinese_name.is_empty() { name.to_string() } else { b.chinese_name }),
        group: Set(b.group),
        description: Set(b.description),
        parameters: Set(b.parameters),
        script: Set(b.script),
        params_html: Set(b.params_html.filter(|s| !s.is_empty())),
        result_html: Set(b.result_html.filter(|s| !s.is_empty())),
        ..Default::default()
    }
    .insert(&db)
    .await
    .map_err(err)?;
    crate::tools::luatool::register_row(&state.registry, &row, &db)
        .map_err(|e| err(e))?;
    Ok(Json(json!(row)))
}

/// PUT /api/lua-tools/{id}
pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(b): Json<Body>,
) -> R {
    let db = sea(&state);
    let old = lua_tool::find(&db, id).await.map_err(err)?
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("组合工具 {id} 不存在")))?;
    let old_name = old.name.clone();
    let new_name = b.name.trim().to_string();
    if new_name.is_empty() {
        return Err(bad("缺少 name"));
    }
    let full = crate::tools::luatool::full_name(&new_name).map_err(bad)?;
    if new_name != old.name
        && lua_tool::find_by_name(&db, &new_name).await.map_err(err)?.is_some()
    {
        return Err((StatusCode::CONFLICT, format!("工具 `{full}` 已存在")));
    }
    let mut am: ActiveModel = old.into();
    am.name = Set(new_name);
    am.chinese_name = Set(b.chinese_name);
    am.group = Set(b.group);
    am.description = Set(b.description);
    am.parameters = Set(b.parameters);
    am.script = Set(b.script);
    am.params_html = Set(b.params_html.filter(|s| !s.is_empty()));
    am.result_html = Set(b.result_html.filter(|s| !s.is_empty()));
    am.updated_at = Set(chrono::Utc::now().into());
    let row = am.update(&db).await.map_err(err)?;
    // 元信息（名字/描述/参数）在 def 里是定死的 → 删旧注册新
    crate::tools::luatool::unregister_row(&state.registry, &old_name);
    crate::tools::luatool::register_row(&state.registry, &row, &db).map_err(|e| err(e))?;
    Ok(Json(json!(row)))
}

/// DELETE /api/lua-tools/{id}
pub(crate) async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> R {
    let db = sea(&state);
    let name = lua_tool::find(&db, id).await.map_err(err)?
        .ok_or_else(|| (StatusCode::NOT_FOUND, format!("组合工具 {id} 不存在")))?
        .name;
    lua_tool::delete(&db, id).await.map_err(err)?;
    crate::tools::luatool::unregister_row(&state.registry, &name);
    Ok(Json(json!({ "deleted": id, "name": name })))
}
