//! 工具策略的 HTTP API：策略 CRUD + 测试用例 CRUD。

use crate::repositories::{policy, policy_case};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

type R = Result<Json<Value>, (StatusCode, String)>;

/// 拿全局唯一的 SeaORM 句柄（`AppState.sea_db`）。
fn sea(state: &Arc<AppState>) -> sea_orm::DatabaseConnection {
    state.sea_db.clone()
}

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// GET /api/policies?tool=xxx —— 全部策略，带各自的测试用例；可按工具过滤。
pub(crate) async fn list_policies(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<ListQuery>,
) -> R {
    let rows = match q.tool.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => policy::list_by_tool(&sea(&state), t).await.map_err(err)?,
        None => policy::list(&sea(&state)).await.map_err(err)?,
    };
    let mut out = Vec::with_capacity(rows.len());
    for p in rows {
        let cases = policy_case::list(&sea(&state), p.id).await.map_err(err)?;
        out.push(serde_json::json!({ "policy": p, "cases": cases }));
    }
    Ok(Json(Value::Array(out)))
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    /// 可选：只返回归属该工具的策略
    #[serde(default)]
    tool: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct PolicyBody {
    name: String,
    /// 策略归属的工具名，如 `fs.run_command`
    #[serde(default)]
    tool: String,
    /// `danger` / `blacklist` / `whitelist`
    kind: String,
    script: String,
    /// 建策略时顺带写入的测试用例
    #[serde(default)]
    cases: Vec<CaseBody>,
    /// 是否用 `cases` 覆盖已有用例。PUT 不带此字段时不动用例。
    #[serde(default)]
    replace_cases: bool,
}

#[derive(Deserialize)]
pub(crate) struct CaseBody {
    /// 工具参数
    params: Value,
    /// 期望裁决：pass / ask / deny（black/whitelist）或 safe / risky（danger）
    expect: String,
}

fn check_kind(kind: &str) -> Result<(), (StatusCode, String)> {
    if policy::kind_ok(kind) {
        Ok(())
    } else {
        Err((StatusCode::BAD_REQUEST, format!("未知的策略类型: {kind}")))
    }
}

/// 策略必须归属一个真实存在的工具（空则拒绝，避免挂到不存在的工具上永不生效）。
fn check_tool(registry: &crate::tools::ToolRegistry, tool: &str) -> Result<(), (StatusCode, String)> {
    if tool.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "策略必须指定所属工具 tool".into()));
    }
    match registry.get(tool) {
        Some(_) => Ok(()),
        None => Err((StatusCode::BAD_REQUEST, format!("未知的工具: {tool}"))),
    }
}

/// POST /api/policies
pub(crate) async fn create_policy(
    State(state): State<Arc<AppState>>, Json(b): Json<PolicyBody>,
) -> R {
    check_kind(&b.kind)?;
    check_tool(&state.registry, &b.tool)?;
    let p = policy::create(&sea(&state), &b.name, &b.tool, &b.kind, &b.script).await.map_err(err)?;
    for c in &b.cases {
        policy_case::create(&sea(&state), p.id, c.params.clone(), c.expect.clone())
            .await
            .map_err(err)?;
    }
    crate::clear_role_cache(&state).await;
    Ok(Json(serde_json::json!(p)))
}

/// PUT /api/policies/{id} —— 改脚本/名字，并整体替换测试用例。
pub(crate) async fn update_policy(
    State(state): State<Arc<AppState>>, Path(id): Path<Uuid>, Json(b): Json<PolicyBody>,
) -> R {
    check_kind(&b.kind)?;
    if !b.tool.is_empty() {
        check_tool(&state.registry, &b.tool)?;
    }
    let tool = if b.tool.is_empty() { None } else { Some(b.tool.as_str()) };
    let p = policy::update_script(&sea(&state), id, Some(&b.name), tool, Some(&b.kind), &b.script)
        .await
        .map_err(err)?;
    if b.replace_cases {
        policy_case::delete_by_policy(&sea(&state), id).await.map_err(err)?;
        for c in &b.cases {
            policy_case::create(&sea(&state), id, c.params.clone(), c.expect.clone())
                .await
                .map_err(err)?;
        }
    }
    crate::clear_role_cache(&state).await;
    Ok(Json(serde_json::json!(p)))
}

/// DELETE /api/policies/{id}
pub(crate) async fn delete_policy(
    State(state): State<Arc<AppState>>, Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    policy::delete(&sea(&state), id).await.map_err(err)?;
    crate::clear_role_cache(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

fn check_expect(kind: &str, expect: &str) -> Result<(), (StatusCode, String)> {
    let ok = match kind {
        "danger" => matches!(expect, "safe" | "risky"),
        _ => matches!(expect, "pass" | "ask" | "deny"),
    };
    if ok { Ok(()) } else { Err((StatusCode::BAD_REQUEST, format!("{kind} 策略不接受 expect={expect}"))) }
}

#[derive(Deserialize)]
pub(crate) struct HistoryQuery {
    tool: String,
    #[serde(default = "default_limit")]
    limit: u64,
}

fn default_limit() -> u64 {
    50
}

/// GET /api/policies/history-inputs?tool=xxx —— 某工具最近的真实调用参数。
pub(crate) async fn history_inputs(
    State(state): State<Arc<AppState>>, axum::extract::Query(q): axum::extract::Query<HistoryQuery>,
) -> R {
    let rows = crate::repositories::message::recent_tool_inputs(&sea(&state), &q.tool, q.limit)
        .await
        .map_err(err)?;
    Ok(Json(Value::Array(rows)))
}

/// POST /api/policies/{id}/cases —— 加一条用例。
pub(crate) async fn create_case(
    State(state): State<Arc<AppState>>, Path(id): Path<Uuid>, Json(c): Json<CaseBody>,
) -> R {
    let p = policy::find(&sea(&state), id).await.map_err(err)?
        .ok_or((StatusCode::NOT_FOUND, "策略不存在".to_string()))?;
    check_expect(&p.kind, &c.expect)?;
    let row = policy_case::add(&sea(&state), id, c.params, &c.expect, "user").await.map_err(err)?;
    Ok(Json(serde_json::json!(row)))
}

#[derive(Deserialize)]
pub(crate) struct CasePatch {
    #[serde(default)]
    params: Option<Value>,
    #[serde(default)]
    expect: Option<String>,
}

/// PUT /api/policies/cases/{case_id} —— 改用例的参数或期望。
pub(crate) async fn update_case(
    State(state): State<Arc<AppState>>, Path(case_id): Path<Uuid>, Json(b): Json<CasePatch>,
) -> R {
    let c = policy_case::find(&sea(&state), case_id).await.map_err(err)?
        .ok_or((StatusCode::NOT_FOUND, "用例不存在".to_string()))?;
    if let Some(e) = &b.expect {
        let p = policy::find(&sea(&state), c.policy_id).await.map_err(err)?
            .ok_or((StatusCode::NOT_FOUND, "策略不存在".to_string()))?;
        check_expect(&p.kind, e)?;
    }
    let row = policy_case::update(&sea(&state), case_id, b.params, b.expect.as_deref()).await.map_err(err)?;
    Ok(Json(serde_json::json!(row)))
}

/// DELETE /api/policies/cases/{case_id}
pub(crate) async fn delete_case(
    State(state): State<Arc<AppState>>, Path(case_id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    policy_case::delete(&sea(&state), case_id).await.map_err(err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/policies/{id}/test —— 跑该策略全部用例，逐条返回「实际 vs 预期」。
pub(crate) async fn test_policy(
    State(state): State<Arc<AppState>>, Path(id): Path<Uuid>,
) -> R {
    let p = policy::find(&sea(&state), id).await.map_err(err)?
        .ok_or((StatusCode::NOT_FOUND, "策略不存在".to_string()))?;
    let cases = policy_case::list(&sea(&state), id).await.map_err(err)?;
    let is_guard = p.kind != "danger";
    let mut results = Vec::with_capacity(cases.len());
    let mut passed = 0usize;
    for c in &cases {
        let v = if is_guard {
            crate::tools::lua::run_guard(&p.script, &c.params)
        } else {
            crate::tools::lua::run_danger(&p.script, &c.params)
        };
        let ok = v.verdict == c.expect;
        if ok {
            passed += 1;
        }
        results.push(serde_json::json!({
            "case_id": c.id,
            "params": c.params,
            "expect": c.expect,
            "actual": v.verdict,
            "reason": v.reason,
            "ok": ok,
        }));
    }
    Ok(Json(serde_json::json!({
        "total": cases.len(),
        "passed": passed,
        "all_passed": passed == cases.len(),
        "results": results,
    })))
}
