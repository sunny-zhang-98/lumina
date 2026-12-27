//! 包（pack）CRUD。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::pack;
use crate::sop::StoreError;
use crate::AppState;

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

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackScope {
    Global,
    Private,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackKind {
    Tools,
    Policies,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackMeta {
    pub name: String,
    pub kind: PackKind,
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub struct ListPacksQuery {
    pub scope: PackScope,
    pub kind: PackKind,
    pub sop: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PackSopQuery {
    pub sop: Option<String>,
}

fn pack_dir(
    state: &AppState,
    scope: PackScope,
    kind: PackKind,
    sop: Option<&str>,
) -> Result<std::path::PathBuf, ApiErr> {
    let kind_name = match kind {
        PackKind::Tools => "tools",
        PackKind::Policies => "policies",
    };
    match scope {
        PackScope::Global => Ok(crate::config::data_dir().join("packs").join(kind_name)),
        PackScope::Private => {
            let sop_name = sop.ok_or_else(|| bad("private 包需要 ?sop=<sop_name>"))?;
            Ok(state.sops.root().join(sop_name).join("packs").join(kind_name))
        }
    }
}

pub async fn list_packs(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListPacksQuery>,
) -> Result<Json<Vec<PackMeta>>, ApiErr> {
    let dir = pack_dir(&state, query.scope, query.kind, query.sop.as_deref())?;
    let mut out = Vec::new();
    if dir.is_dir() {
        for entry in std::fs::read_dir(&dir).map_err(|e| {
            (StatusCode::INTERNAL_SERVER_ERROR, format!("读目录失败: {e}"))
        })? {
            let path = entry
                .map_err(|e| {
                    (StatusCode::INTERNAL_SERVER_ERROR, format!("读目录项失败: {e}"))
                })?
                .path();
            if path.extension().and_then(|s| s.to_str()) != Some("yaml") {
                continue;
            }
            let Some(name) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let description = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_yaml::from_str::<serde_yaml::Value>(&t).ok())
                .and_then(|v| {
                    v.get("description")
                        .and_then(|d| d.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            out.push(PackMeta {
                name,
                kind: query.kind,
                description,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(out))
}

pub async fn get_pack(
    State(state): State<Arc<AppState>>,
    Path((scope, kind, name)): Path<(PackScope, PackKind, String)>,
    Query(query): Query<PackSopQuery>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    let dir = pack_dir(&state, scope, kind, query.sop.as_deref())?;
    let path = dir.join(format!("{name}.yaml"));
    let text =
        std::fs::read_to_string(&path).map_err(|_| not_found(format!("包不存在: {name}")))?;
    let value: serde_yaml::Value =
        serde_yaml::from_str(&text).map_err(|e| bad(format!("包解析失败: {e}")))?;
    serde_json::to_value(value).map(Json).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("转 JSON 失败: {e}"),
        )
    })
}

#[derive(Debug, Deserialize)]
pub struct PackPutBody {
    pub spec: serde_json::Value,
    pub expect_hash: Option<String>,
}

pub async fn put_pack(
    State(state): State<Arc<AppState>>,
    Path((scope, kind, name)): Path<(PackScope, PackKind, String)>,
    Query(query): Query<PackSopQuery>,
    Json(body): Json<PackPutBody>,
) -> Result<Json<()>, ApiErr> {
    let spec_name = body
        .spec
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if spec_name != name {
        return Err(bad(format!(
            "路径里的 name（{name}）与 spec.name（{spec_name}）不一致"
        )));
    }

    let sop = query.sop.as_deref();
    match kind {
        PackKind::Tools => {
            let spec: pack::spec::ToolPackSpec = serde_json::from_value(body.spec.clone())
                .map_err(|e| bad(format!("工具包解析失败: {e}")))?;
            state
                .sops
                .save_tool_pack(sop, &spec, body.expect_hash.as_deref())
                .map_err(map_err)?;
        }
        PackKind::Policies => {
            let spec: pack::spec::PolicyPackSpec = serde_json::from_value(body.spec.clone())
                .map_err(|e| bad(format!("策略包解析失败: {e}")))?;
            state
                .sops
                .save_policy_pack(sop, &spec, body.expect_hash.as_deref())
                .map_err(map_err)?;
        }
    }
    Ok(Json(()))
}

pub async fn delete_pack(
    State(state): State<Arc<AppState>>,
    Path((scope, kind, name)): Path<(PackScope, PackKind, String)>,
    Query(query): Query<PackSopQuery>,
) -> Result<Json<()>, ApiErr> {
    let kind_name = match kind {
        PackKind::Tools => "tools",
        PackKind::Policies => "policies",
    };
    state
        .sops
        .remove_pack(query.sop.as_deref(), kind_name, &name)
        .map_err(map_err)?;
    Ok(Json(()))
}
