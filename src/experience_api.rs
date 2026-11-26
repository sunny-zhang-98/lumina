//! 经验系统的 REST 接口。
//!
//! 工具（`tools/exp`）是给 **LLM** 用的；这一组是给**人**用的 —— 独立页面
//! `/experience` 靠它做搜索、推荐、勾选、记录，复刻原经验系统的 `/guide`。
//!
//! 本模块已全面改走 SeaORM 实体（`state.sea_db`）。

use crate::models::experience::ExperienceConclusion;
use crate::tools::exp::engine;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::AppState;

// ── 概览 ──────────────────────────────────────────────────────────────────

/// GET /api/exp/stats — 顶部概览数字。
pub async fn stats(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let goals = crate::repositories::experience::goal::list(&state.sea_db).await.map_err(sea_err)?;
    let conclusions = crate::repositories::experience::conclusion::list(&state.sea_db, None, None, None)
        .await
        .map_err(sea_err)?;

    let verified = conclusions.iter().filter(|c| c.status == "verified").count();
    let unverified = conclusions.len() - verified;
    Ok(Json(json!({
        "total_goals": goals.len(),
        "open_goals": goals.iter().filter(|g| g.status == "open").count(),
        "doing_goals": goals.iter().filter(|g| g.status == "doing").count(),
        "done_goals": goals.iter().filter(|g| g.status == "done").count(),
        "total_conclusions": conclusions.len(),
        "verified_conclusions": verified,
        "unverified_conclusions": unverified,
    })))
}

// ── 搜索 / 推荐 ────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
}

/// GET /api/exp/search?q=… — 关键词搜索行动和结论。
pub async fn search(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let keyword = query.q.unwrap_or_default();
    if keyword.trim().is_empty() {
        return Ok(Json(json!({ "keyword": "", "goals": [], "conclusions": [] })));
    }

    let goals = crate::repositories::experience::goal::list(&state.sea_db).await.map_err(sea_err)?;
    let conclusions = crate::repositories::experience::conclusion::list(&state.sea_db, None, None, None)
        .await
        .map_err(sea_err)?;

    let mut goal_hits: Vec<Value> = goals
        .iter()
        .map(|g| {
            (
                engine::match_score(&keyword, &g.title, &g.description, &[]),
                g,
            )
        })
        .filter(|(s, _)| *s > 0.0)
        .map(|(s, g)| json!({ "score": s, "entity": g }))
        .collect();
    goal_hits.sort_by(|a, b| {
        b["score"].as_f64().partial_cmp(&a["score"].as_f64()).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut conclusion_hits: Vec<Value> = conclusions
        .iter()
        .map(|c| {
            (
                engine::match_score(&keyword, &c.title, &c.description, &c.tags),
                c,
            )
        })
        .filter(|(s, _)| *s > 0.0)
        .map(|(s, c)| json!({ "score": s, "entity": c }))
        .collect();
    conclusion_hits.sort_by(|a, b| {
        b["score"].as_f64().partial_cmp(&a["score"].as_f64()).unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(Json(json!({
        "keyword": keyword,
        "goals": goal_hits,
        "conclusions": conclusion_hits,
    })))
}


// ── 写入 ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct AddBody {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    /// 1-5，缺省 3
    #[serde(default = "default_level")]
    urgency: i16,
    #[serde(default = "default_level")]
    importance: i16,
    #[serde(default = "default_level")]
    difficulty: i16,
    /// 挂到哪个目标（可空）
    goal_id: Option<i32>,
}

/// 三个等级的默认值。
fn default_level() -> i16 {
    3
}

/// POST /api/exp/conclusions — 新增结论。
pub async fn add_conclusion(
    State(state): State<Arc<AppState>>,
    Json(body): Json<AddBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if body.title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "标题不能为空".into()));
    }
    let id = crate::repositories::experience::conclusion::add(
        &state.sea_db,
        body.title.trim(),
        &body.description,
        &body.tags,
        body.goal_id,
    )
    .await
    .map_err(sea_err)?;
    Ok(Json(json!({ "id": id })))
}

/// 列表筛选参数。`status` / `tag` / `q`（关键词）都是可选。
#[derive(Deserialize)]
pub struct FilterQuery {
    status: Option<String>,
    tag: Option<String>,
    q: Option<String>,
}


/// GET /api/exp/conclusions?status=&tag= — 结论列表（可筛选）。
pub async fn list_conclusions(
    State(state): State<Arc<AppState>>,
    Query(q): Query<FilterQuery>,
) -> Result<Json<Vec<ExperienceConclusion>>, (StatusCode, String)> {
    crate::repositories::experience::conclusion::list(
        &state.sea_db,
        q.status.as_deref().filter(|s| !s.is_empty()),
        q.tag.as_deref().filter(|s| !s.is_empty()),
        q.q.as_deref().filter(|s| !s.is_empty()),
    )
    .await
    .map(Json)
    .map_err(sea_err)
}


/// GET /api/exp/conclusions/:id — 结论详情（含所属目标）。
pub async fn conclusion_detail(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let conclusion = crate::repositories::experience::conclusion::find(&state.sea_db, id)
        .await
        .map_err(sea_err)?
        .ok_or((StatusCode::NOT_FOUND, "结论不存在".to_string()))?;
    let goals = match conclusion.goal_id {
        Some(gid) => crate::repositories::experience::goal::find(&state.sea_db, gid)
            .await
            .map_err(sea_err)?,
        None => None,
    };
    Ok(Json(json!({ "conclusion": conclusion, "goal": goals })))
}

/// GET /api/exp/tags — 全部标签名（筛选下拉用）。
pub async fn list_tags(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<String>>, (StatusCode, String)> {
    let names = crate::repositories::experience::tag::all_names(&state.sea_db)
        .await
        .map_err(sea_err)?;
    Ok(Json(names))
}

/// GET /api/exp/tags/stats — 标签使用统计（管理弹窗用）。
pub async fn tag_stats(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let rows = crate::repositories::experience::tag::stats(&state.sea_db)
        .await
        .map_err(sea_err)?;
    let list: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, c)| json!({ "id": id, "name": name, "conclusion_count": c }))
        .collect();
    Ok(Json(json!(list)))
}

/// DELETE /api/exp/tags/:id — 删除未使用标签。
pub async fn delete_tag(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let ok = crate::repositories::experience::tag::delete_if_unused(&state.sea_db, id)
        .await
        .map_err(sea_err)?;
    if !ok {
        return Err((StatusCode::BAD_REQUEST, "该标签仍被引用，不能删除".into()));
    }
    Ok(Json(json!({ "ok": true })))
}

/// SeaORM 错误 → 500。
fn sea_err(e: sea_orm::DbErr) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// GET /api/exp/recent — 首页的最近目标 / 结论。
pub async fn recent(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let mut goals = crate::repositories::experience::goal::list(&state.sea_db).await.map_err(sea_err)?;
    let mut conclusions = crate::repositories::experience::conclusion::list(&state.sea_db, None, None, None)
        .await
        .map_err(sea_err)?;
    goals.truncate(5);
    conclusions.truncate(5);
    Ok(Json(json!({ "goals": goals, "conclusions": conclusions })))
}

// ── 更新 / 删除 ────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct EditBody {
    title: String,
    #[serde(default)]
    description: String,
    /// 省略 = 不改标签；给空数组 = 清空标签
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// 省略 = 不改；给了就更新（1-5）
    #[serde(default)]
    urgency: Option<i16>,
    #[serde(default)]
    importance: Option<i16>,
    #[serde(default)]
    difficulty: Option<i16>,
    /// 省略 = 不改；前端表单总会带（null = 清空目标）
    #[serde(default)]
    goal_id: Option<i32>,
}

/// PUT /api/exp/conclusions/:id — 编辑结论。
pub async fn edit_conclusion(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<EditBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if body.title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "标题不能为空".into()));
    }
    crate::repositories::experience::conclusion::update(
        &state.sea_db,
        id,
        body.title.trim(),
        &body.description,
        body.tags.as_deref(),
        body.goal_id,
    )
    .await
    .map_err(sea_err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct StatusBody {
    status: String,
}

/// POST /api/exp/conclusions/:id/status — 改结论状态。
pub async fn conclusion_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<StatusBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if !["unverified", "verified"].contains(&body.status.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "非法状态".into()));
    }
    crate::repositories::experience::conclusion::set_status(&state.sea_db, id, &body.status)
        .await
        .map_err(sea_err)?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/exp/conclusions/:id — 删除结论。
pub async fn delete_conclusion(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    crate::repositories::experience::conclusion::delete(&state.sea_db, id)
        .await
        .map_err(sea_err)?;
    Ok(Json(json!({ "ok": true })))
}


