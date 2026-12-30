//! 本 SOP 的工具 / 策略 CRUD。
//!
//! 工具住 `sops/<sop>/tools/<name>.yaml`，策略住 `sops/<sop>/policies/<name>.yaml`。
//! 没有「包」：场景直接引用这两处。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::sop::{PolicySpec, StoreError, ToolSpec};
use crate::AppState;

pub type R = Result<Json<Value>, (StatusCode, String)>;
pub type ApiErr = (StatusCode, String);

fn bad(msg: impl Into<String>) -> ApiErr {
    (StatusCode::BAD_REQUEST, msg.into())
}

fn not_found(msg: impl Into<String>) -> ApiErr {
    (StatusCode::NOT_FOUND, msg.into())
}

fn map_err(e: StoreError) -> ApiErr {
    match e {
        StoreError::Stale => (
            StatusCode::CONFLICT,
            "磁盘内容已被外部修改，请刷新后再改".to_string(),
        ),
        StoreError::NotFound(n) => not_found(n),
        StoreError::Invalid(errs) => bad(errs.join("\n")),
        e => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ── 工具 ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolBody {
    pub name: String,
    #[serde(default)]
    pub chinese_name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "empty_obj")]
    pub parameters: Value,
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub tpl: Option<crate::tools::ToolTpl>,
    #[serde(default)]
    pub expect_hash: Option<String>,
}

fn empty_obj() -> Value {
    json!({"type": "object", "properties": {}})
}

fn to_tool(name: &str, b: ToolBody) -> ToolSpec {
    ToolSpec {
        api_version: 2,
        name: if b.name.trim().is_empty() {
            name.to_string()
        } else {
            b.name
        },
        chinese_name: b.chinese_name,
        group: b.group,
        description: b.description,
        parameters: b.parameters,
        script: b.script,
        tpl: b.tpl,
        resources: Vec::new(),
        write: false,
    }
}

pub async fn list_tools(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
) -> R {
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    let mut out = Vec::new();
    for name in s.tool_names() {
        if let Some(t) = s.tools.get(&name) {
            let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
            if let Some(o) = v.as_object_mut() {
                o.insert("sop".to_string(), json!(sop));
            }
            out.push(v);
        }
    }
    Ok(Json(json!(out)))
}

pub async fn get_tool(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
) -> R {
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    let t = s
        .tools
        .get(&name)
        .ok_or_else(|| not_found(format!("工具不存在: {name}")))?;
    Ok(Json(serde_json::to_value(t).unwrap_or(Value::Null)))
}

pub async fn create_tool(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
    Json(b): Json<ToolBody>,
) -> R {
    let name = b.name.trim().to_string();
    if name.is_empty() {
        return Err(bad("工具名不能为空"));
    }
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    if s.tools.contains_key(&name) {
        return Err(bad(format!("工具 `{name}` 已存在")));
    }
    let spec = to_tool(&name, b);
    state
        .sops
        .save_tool(&sop, &spec, None)
        .map_err(map_err)?;
    sync_lua(&state, &sop);
    Ok(Json(json!({ "sop": sop, "name": name, "full_name": format!("lua.{name}") })))
}

pub async fn update_tool(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
    Json(b): Json<ToolBody>,
) -> R {
    let new_name = if b.name.trim().is_empty() {
        name.clone()
    } else {
        b.name.trim().to_string()
    };
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    if !s.tools.contains_key(&name) {
        return Err(not_found(format!("工具不存在: {name}")));
    }
    if new_name != name && s.tools.contains_key(&new_name) {
        return Err(bad(format!("工具 `{new_name}` 已存在")));
    }

    let expect = b.expect_hash.clone();
    let spec = to_tool(&new_name, b);
    state
        .sops
        .save_tool(&sop, &spec, expect.as_deref())
        .map_err(map_err)?;

    if new_name != name {
        state.sops.remove_item(&sop, "tools", &name).map_err(map_err)?;
        state.registry.unregister(&format!("lua.{name}"));
    }
    sync_lua(&state, &sop);
    Ok(Json(json!({ "sop": sop, "name": new_name, "full_name": format!("lua.{new_name}") })))
}

pub async fn delete_tool(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
) -> R {
    state
        .sops
        .remove_item(&sop, "tools", &name)
        .map_err(map_err)?;
    state.registry.unregister(&format!("lua.{name}"));
    sync_lua(&state, &sop);
    Ok(Json(json!({ "sop": sop, "deleted": name })))
}

// ── 策略 ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyBody {
    pub name: String,
    pub tool: String,
    #[serde(default)]
    pub chinese_name: String,
    #[serde(default)]
    pub description: String,
    pub kind: crate::sop::PolicyKind,
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub cases: Vec<crate::sop::CaseDef>,
    #[serde(default)]
    pub expect_hash: Option<String>,
}

fn to_policy(name: &str, b: PolicyBody) -> PolicySpec {
    PolicySpec {
        api_version: 2,
        name: if b.name.trim().is_empty() {
            name.to_string()
        } else {
            b.name
        },
        tool: b.tool,
        chinese_name: b.chinese_name,
        description: b.description,
        kind: b.kind,
        script: b.script,
        cases: b.cases,
    }
}

pub async fn list_policies(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
) -> R {
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    let mut out = Vec::new();
    for name in s.policy_names() {
        if let Some(p) = s.policies.get(&name) {
            let mut v = serde_json::to_value(p).unwrap_or(Value::Null);
            if let Some(o) = v.as_object_mut() {
                o.insert("sop".to_string(), json!(sop));
            }
            out.push(v);
        }
    }
    Ok(Json(json!(out)))
}

pub async fn get_policy(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
) -> R {
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    let p = s
        .policies
        .get(&name)
        .ok_or_else(|| not_found(format!("策略不存在: {name}")))?;
    Ok(Json(serde_json::to_value(p).unwrap_or(Value::Null)))
}

pub async fn create_policy(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
    Json(b): Json<PolicyBody>,
) -> R {
    let name = b.name.trim().to_string();
    if name.is_empty() {
        return Err(bad("策略名不能为空"));
    }
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    if s.policies.contains_key(&name) {
        return Err(bad(format!("策略 `{name}` 已存在")));
    }
    let spec = to_policy(&name, b);
    state
        .sops
        .save_policy(&sop, &spec, None)
        .map_err(map_err)?;
    Ok(Json(json!({ "sop": sop, "name": name })))
}

pub async fn update_policy(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
    Json(b): Json<PolicyBody>,
) -> R {
    let new_name = if b.name.trim().is_empty() {
        name.clone()
    } else {
        b.name.trim().to_string()
    };
    let s = state.sops.get(&sop).ok_or_else(|| not_found("SOP 不存在"))?;
    if !s.policies.contains_key(&name) {
        return Err(not_found(format!("策略不存在: {name}")));
    }
    if new_name != name && s.policies.contains_key(&new_name) {
        return Err(bad(format!("策略 `{new_name}` 已存在")));
    }

    let expect = b.expect_hash.clone();
    let spec = to_policy(&new_name, b);
    state
        .sops
        .save_policy(&sop, &spec, expect.as_deref())
        .map_err(map_err)?;

    if new_name != name {
        state
            .sops
            .remove_item(&sop, "policies", &name)
            .map_err(map_err)?;
    }
    Ok(Json(json!({ "sop": sop, "name": new_name })))
}

pub async fn delete_policy(
    State(state): State<Arc<AppState>>,
    Path((sop, name)): Path<(String, String)>,
) -> R {
    state
        .sops
        .remove_item(&sop, "policies", &name)
        .map_err(map_err)?;
    Ok(Json(json!({ "sop": sop, "deleted": name })))
}

/// 把这份 SOP 的 Lua 工具重新同步进 registry。
fn sync_lua(state: &Arc<AppState>, sop_name: &str) {
    if let Some(sop) = state.sops.get(sop_name) {
        crate::tools::luatool::sync_sop(&state.registry, &state.sops, &sop);
    }
}
