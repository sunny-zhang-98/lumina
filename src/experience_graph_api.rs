//! 经验图结构（灵感 / 目标）的 REST 接口。
//!
//! 与 `experience_api.rs` 并存的第二条经验 API。
//! 两者都全量走 SeaORM 实体（`state.sea_db`）。

use crate::repositories::experience::{capital, goal, idea};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// SeaORM 错误 → 500。
fn db_err(e: sea_orm::DbErr) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// 未找到 → 404。
fn not_found(msg: &str) -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, msg.to_string())
}

// ── 灵感 ──────────────────────────────────────────────────────────────────

/// GET /api/exp/ideas — 灵感列表（按时间倒序）。
pub async fn list_ideas(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let ideas = idea::list(&state.sea_db).await.map_err(db_err)?;
    Ok(Json(json!({ "ideas": ideas })))
}

#[derive(Deserialize)]
pub struct CreateIdeaBody {
    pub content: String,
}

/// POST /api/exp/ideas — 记一条灵感。
pub async fn create_idea(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateIdeaBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let id = idea::create(&state.sea_db, &body.content)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "id": id })))
}

/// DELETE /api/exp/ideas/:id — 丢弃灵感。
pub async fn discard_idea(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    idea::discard(&state.sea_db, id).await.map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct PromoteIdeaBody {
    /// 升级后的目标标题（缺省用灵感原文）。
    pub title: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub expected_value: f32,
}

/// POST /api/exp/ideas/:id/promote — 灵感升级为目标（事务）。
pub async fn promote_idea(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<PromoteIdeaBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let fallback = idea::find(&state.sea_db, id)
        .await
        .map_err(db_err)?
        .map(|i| i.content)
        .ok_or_else(|| not_found("灵感不存在"))?;
    let title = body.title.unwrap_or(fallback);
    let goal_id = idea::promote(
        &state.sea_db,
        id,
        &title,
        &body.description,
        body.expected_value,
    )
    .await
    .map_err(db_err)?;
    Ok(Json(json!({ "goal_id": goal_id })))
}

// ── 目标 ──────────────────────────────────────────────────────────────────

/// GET /api/exp/goals — 目标列表。
pub async fn list_goals(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let goals = goal::list(&state.sea_db).await.map_err(db_err)?;
    Ok(Json(json!({ "goals": goals })))
}

/// GET /api/exp/goals/graph — 图数据：当前层的目标节点 + 依赖边。
///
/// `parent_id` 缺省 = 顶层。边只在两端同属当前层时返回（依赖不跨层）。
/// 附带每个目标的直接子目标数 `child_count` 与从顶到当前层的 `breadcrumb`。
pub async fn goals_graph(
    State(state): State<Arc<AppState>>,
    Query(q): Query<GraphQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let all = goal::list(&state.sea_db).await.map_err(db_err)?;
    let edges = goal::all_edges(&state.sea_db).await.map_err(db_err)?;
    let counts = goal::children_count(&state.sea_db).await.map_err(db_err)?;

    let parent = q.parent_id;
    let goals: Vec<Value> = all
        .into_iter()
        .filter(|g| g.parent_id == parent)
        .map(|g| {
            let mut v = serde_json::to_value(&g).unwrap_or(Value::Null);
            v["child_count"] = json!(counts.get(&g.id).copied().unwrap_or(0));
            v
        })
        .collect();
    let ids: std::collections::HashSet<i32> = goals
        .iter()
        .filter_map(|g| g.get("id").and_then(|i| i.as_i64()).map(|i| i as i32))
        .collect();
    let edges: Vec<(i32, i32)> = edges
        .into_iter()
        .filter(|(a, b)| ids.contains(a) && ids.contains(b))
        .collect();

    // 面包屑 = 祖先链 + 当前层本身（当前层是路径的最后一段）
    let breadcrumb = match parent {
        Some(p) => {
            let mut chain = goal::ancestors(&state.sea_db, p).await.map_err(db_err)?;
            if let Some(cur) = goal::find(&state.sea_db, p).await.map_err(db_err)? {
                chain.push(cur);
            }
            chain
        }
        None => Vec::new(),
    };
    // 当前层就是面包屑的最后一段
    let current = breadcrumb.last().cloned();

    Ok(Json(json!({
        "goals": goals,
        "edges": edges,
        "breadcrumb": breadcrumb,
        "current": current,
    })))
}

/// 图接口的查询参数。
#[derive(Deserialize)]
pub struct GraphQuery {
    pub parent_id: Option<i32>,
}

/// GET /api/exp/goals/ready — 跨层的「可执行目标」清单。
///
/// 可执行 = 状态 open/doing + 直接子目标全部 done（无子目标视为满足）+ 自身与祖先链的依赖全部 done。
/// 子目标全完成、只差翻状态的那些，`finish_only = true`（收尾项）。
/// 同时返回被阻塞的目标：缺哪些依赖、哪些子目标还没完成。
pub async fn goals_ready(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let all = goal::list(&state.sea_db).await.map_err(db_err)?;
    let report = goal::readiness(&state.sea_db).await.map_err(db_err)?;

    // id → 目标本体，用于把 id 补成 {id,title,status}
    let by_id: std::collections::HashMap<i32, &goal::entity::Model> =
        all.iter().map(|g| (g.id, g)).collect();
    let brief = |id: i32| -> Value {
        match by_id.get(&id) {
            Some(g) => json!({ "id": g.id, "title": g.title, "status": g.status }),
            None => json!({ "id": id, "title": format!("#{id}"), "status": "" }),
        }
    };
    let briefs = |ids: &[i32]| -> Vec<Value> { ids.iter().map(|&i| brief(i)).collect() };

    let ready: Vec<Value> = report
        .ready
        .iter()
        .filter_map(|r| {
            let g = by_id.get(&r.id)?;
            Some(json!({
                "goal": g,
                "finish_only": r.finish_only,
                "ancestors": briefs(&r.ancestors),
            }))
        })
        .collect();
    let blocked: Vec<Value> = report
        .blocked
        .iter()
        .filter_map(|b| {
            let g = by_id.get(&b.id)?;
            Some(json!({
                "goal": g,
                "missing_deps": briefs(&b.missing_deps),
                "pending_children": briefs(&b.pending_children),
                "ancestors": briefs(&b.ancestors),
            }))
        })
        .collect();

    Ok(Json(json!({ "ready": ready, "blocked": blocked })))
}

/// GET /api/exp/goals/:id — 目标详情（含该目标下的结论）。
pub async fn get_goal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let g = goal::find(&state.sea_db, id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| not_found("目标不存在"))?;
    let conclusions = crate::repositories::experience::conclusion::list_by_goal(&state.sea_db, id)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({
        "goal": g,
        "conclusions": conclusions,
    })))
}

#[derive(Deserialize)]
pub struct CreateGoalBody {
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// 预期价值（越大越优先，仅用于排序）
    #[serde(default)]
    pub expected_value: f32,
    /// 时间成本（小时）
    #[serde(default)]
    pub time_cost: f64,
    /// 钱成本（元）
    #[serde(default)]
    pub money_cost: f64,
    /// 嵌套父目标（空 = 顶层）
    pub parent_id: Option<i32>,
    /// 紧急度 / 重要度 / 难度（1-5，空 = 非行动来源的节点）
    #[serde(default)]
    pub urgency: Option<i16>,
    #[serde(default)]
    pub importance: Option<i16>,
    #[serde(default)]
    pub difficulty: Option<i16>,
}

/// POST /api/exp/goals — 新建目标。
pub async fn create_goal(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateGoalBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let id = goal::create(
        &state.sea_db,
        &body.title,
        &body.description,
        body.expected_value,
        body.time_cost,
        body.money_cost,
        body.parent_id,
        body.urgency,
        body.importance,
        body.difficulty,
    )
    .await
    .map_err(db_err)?;
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub struct UpdateGoalBody {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub expected_value: f32,
    #[serde(default)]
    pub time_cost: f64,
    #[serde(default)]
    pub money_cost: f64,
    /// 嵌套父目标（缺省 = 不动；显式传 null 表示移到顶层）
    #[serde(default, deserialize_with = "double_option")]
    pub parent_id: Option<Option<i32>>,
    /// 三个度数（缺省 = 不动；显式 null = 清空）
    #[serde(default, deserialize_with = "double_option")]
    pub urgency: Option<Option<i16>>,
    #[serde(default, deserialize_with = "double_option")]
    pub importance: Option<Option<i16>>,
    #[serde(default, deserialize_with = "double_option")]
    pub difficulty: Option<Option<i16>>,
}

/// 区分「没传」与「传了 null」。
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

/// PUT /api/exp/goals/:id — 改标题/描述/价值/成本。
pub async fn update_goal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<UpdateGoalBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cur = goal::find(&state.sea_db, id).await.map_err(db_err)?;
    let cur = cur.ok_or((StatusCode::NOT_FOUND, format!("goal {id}")))?;
    goal::edit(
        &state.sea_db,
        id,
        &body.title,
        &body.description,
        body.expected_value,
        body.time_cost,
        body.money_cost,
        body.urgency.unwrap_or(cur.urgency),
        body.importance.unwrap_or(cur.importance),
        body.difficulty.unwrap_or(cur.difficulty),
    )
    .await
    .map_err(db_err)?;
    if let Some(p) = body.parent_id {
        goal::set_parent(&state.sea_db, id, p)
            .await
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct SetStatusBody {
    pub status: String,
}

/// PATCH /api/exp/goals/:id/status — 改状态。
pub async fn set_goal_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<SetStatusBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    goal::set_status(&state.sea_db, id, &body.status)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/exp/goals/:id — 删除目标。
pub async fn delete_goal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    goal::delete(&state.sea_db, id).await.map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct ParentBody {
    /// 新父目标（null = 提升到顶层）
    pub parent_id: Option<i32>,
}

/// PATCH /api/exp/goals/:id/parent — 换父级，**连同它的下游一起**挂过去（防环，成环 400）。
pub async fn set_goal_parent(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<ParentBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let moved = goal::adopt_subtree(&state.sea_db, id, body.parent_id)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(json!({ "ok": true, "moved": moved })))
}

/// POST /api/exp/goals/:id/promote-sibling — 提到父同级，并让父依赖它（事务）。
pub async fn promote_goal_sibling(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    goal::promote_sibling(&state.sea_db, id)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct DepBody {
    /// 前置目标 id（`goal` 依赖它）。
    pub depends_on_id: i32,
}

/// POST /api/exp/goals/:id/deps — 加依赖边（防环，成环返回 400）。
pub async fn add_goal_dep(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<DepBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    goal::add_dep(&state.sea_db, id, body.depends_on_id)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/exp/goals/:id/deps/:depends_on — 删依赖边。
pub async fn remove_goal_dep(
    State(state): State<Arc<AppState>>,
    Path((id, depends_on)): Path<(i32, i32)>,
) -> Result<Json<Value>, (StatusCode, String)> {
    goal::remove_dep(&state.sea_db, id, depends_on)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

// ── 资本 ──────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct CapitalBody {
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// GET /api/exp/capitals — 资本列表（按时间倒序）。
pub async fn list_capitals(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let capitals = capital::list(&state.sea_db).await.map_err(db_err)?;
    Ok(Json(json!({ "capitals": capitals })))
}

/// POST /api/exp/capitals — 新建资本。
pub async fn create_capital(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CapitalBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let id = capital::create(&state.sea_db, &body.title, &body.description)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "capital_id": id })))
}

/// PUT /api/exp/capitals/:id — 改标题/描述。
pub async fn update_capital(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<CapitalBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    capital::edit(&state.sea_db, id, &body.title, &body.description)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct CapitalStatusBody {
    /// pending / acquired
    pub status: String,
}

/// PATCH /api/exp/capitals/:id/status — 标记是否已获得。
pub async fn set_capital_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
    Json(body): Json<CapitalStatusBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    capital::set_status(&state.sea_db, id, &body.status)
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/exp/capitals/:id — 删除资本。
pub async fn delete_capital(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Result<Json<Value>, (StatusCode, String)> {
    capital::delete(&state.sea_db, id).await.map_err(db_err)?;
    Ok(Json(json!({ "ok": true })))
}
