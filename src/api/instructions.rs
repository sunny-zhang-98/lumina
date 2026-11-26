//! 指令库 HTTP API：列表搜索 / 新建 / 编辑 / 删除 / 计次 / 候选。

use crate::repositories::instruction::{self, Order, Sort};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

type R = Result<Json<Value>, (StatusCode, String)>;

fn sea(state: &Arc<AppState>) -> sea_orm::DatabaseConnection {
    state.sea_db.clone()
}

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    #[serde(default)]
    q: String,
    /// count | last_used | created（默认 count）
    #[serde(default)]
    sort: Option<String>,
    /// desc | asc（默认 desc）
    #[serde(default)]
    order: Option<String>,
    #[serde(default)]
    limit: Option<u64>,
}

fn sort_of(s: Option<&str>) -> Sort {
    match s.unwrap_or("count") {
        "last_used" => Sort::LastUsed,
        "created" => Sort::Created,
        _ => Sort::Count,
    }
}

fn order_of(o: Option<&str>) -> Order {
    match o.unwrap_or("desc") {
        "asc" => Order::Asc,
        _ => Order::Desc,
    }
}

/// GET /api/instructions?q=&limit=10 —— 输入框搜索：已存指令 + 历史候选补位。
pub(crate) async fn list(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListQuery>,
) -> R {
    let limit = q.limit.unwrap_or(20).min(1000) as usize;
    let rows = instruction::list(
        &sea(&state),
        &q.q,
        sort_of(q.sort.as_deref()),
        order_of(q.order.as_deref()),
        limit as u64,
    )
    .await
    .map_err(err)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "content": m.content,
                "note": m.note,
                "use_count": m.use_count,
                "last_used_at": m.last_used_at,
                "created_at": m.created_at,
                "from_history": false,
            })
        })
        .collect();
    Ok(Json(serde_json::json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct Body {
    content: String,
    #[serde(default)]
    note: String,
}

/// GET /api/instructions/suggest?q=&limit=10 —— 输入框候选：已存指令 + 历史补位。
pub(crate) async fn suggest(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListQuery>,
) -> R {
    let limit = q.limit.unwrap_or(10).min(200) as usize;
    let kw = q.q.trim().to_string();
    if kw.is_empty() {
        return Ok(Json(serde_json::json!([])));
    }

    let rows = instruction::list(&sea(&state), &kw, Sort::Count, Order::Desc, limit as u64)
        .await
        .map_err(err)?;

    let mut items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "content": m.content,
                "note": m.note,
                "use_count": m.use_count,
                "last_used_at": m.last_used_at,
                "created_at": m.created_at,
                "from_history": false,
            })
        })
        .collect();

    // 已存指令不足 limit 时，用历史候选补满空位（不入库、不计次）。
    let remaining = limit.saturating_sub(items.len());
    if remaining > 0 {
        let extra = instruction::mine(&sea(&state), &kw, remaining)
            .await
            .map_err(err)?;
        for s in extra {
            items.push(serde_json::json!({
                "id": null,
                "content": s.text,
                "note": "",
                "use_count": 0,
                "last_used_at": null,
                "created_at": null,
                "from_history": true,
            }));
        }
    }
    Ok(Json(serde_json::json!(items)))
}

/// POST /api/instructions —— 新建。
pub(crate) async fn create(State(state): State<Arc<AppState>>, Json(b): Json<Body>) -> R {
    let model = instruction::create(&sea(&state), &b.content, &b.note)
        .await
        .map_err(err)?;
    Ok(Json(serde_json::json!(model)))
}

#[derive(Deserialize)]
pub(crate) struct PatchBody {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// PATCH /api/instructions/{id}
pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(b): Json<PatchBody>,
) -> R {
    let model = instruction::update(&sea(&state), id, b.content.as_deref(), b.note.as_deref())
        .await
        .map_err(err)?;
    Ok(Json(serde_json::json!(model)))
}

/// DELETE /api/instructions/{id}
pub(crate) async fn remove(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> R {
    instruction::delete(&sea(&state), id).await.map_err(err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// POST /api/instructions/{id}/use —— 计一次使用。
pub(crate) async fn touch(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> R {
    let model = instruction::touch(&sea(&state), id).await.map_err(err)?;
    Ok(Json(serde_json::json!(model)))
}
