//! SOP 查询与写入接口（v2 scene 化）。

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    Json,
};
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::sop;
use crate::AppState;

fn sop_err(e: sop::StoreError, name: &str) -> (StatusCode, String) {
    match e {
        sop::StoreError::Stale => (
            StatusCode::CONFLICT,
            "磁盘内容已被外部修改，请刷新后再改".to_string(),
        ),
        sop::StoreError::NotFound(_) => (StatusCode::NOT_FOUND, format!("SOP 不存在: {name}")),
        sop::StoreError::Invalid(errs) => (StatusCode::BAD_REQUEST, errs.join("\n")),
        e => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct SopItem {
    name: String,
    ok: bool,
    path: String,
    title: Option<String>,
    description: Option<String>,
    version: Option<String>,
    scene_count: Option<usize>,
    entry_scene: Option<String>,
    errors: Vec<String>,
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct SceneItem {
    name: String,
    title: Option<String>,
    node_count: usize,
    is_entry: bool,
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct SopDetail {
    name: String,
    ok: bool,
    path: String,
    title: Option<String>,
    description: Option<String>,
    version: Option<String>,
    prompt: Option<String>,
    entry_scene: Option<String>,
    requires: Value,
    scenes: Vec<SceneItem>,
    spec: Value,
    fingerprint: Option<String>,
    errors: Vec<String>,
}

impl SopDetail {
    fn from_loaded(s: &sop::LoadedSop) -> Self {
        let scenes = s
            .scene_order
            .iter()
            .filter_map(|name| {
                let sc = s.scene(name)?;
                Some(SceneItem {
                    name: name.clone(),
                    title: sc.spec.title.clone(),
                    node_count: sc.spec.steps.len(),
                    is_entry: s.spec.entry_scene == *name,
                })
            })
            .collect();

        Self {
            name: s.spec.name.clone(),
            ok: true,
            path: s.root.display().to_string(),
            title: s.spec.title.clone(),
            description: s.spec.description.clone(),
            version: s.spec.version.clone(),
            prompt: Some(s.spec.prompt.layout.clone()),
            entry_scene: Some(s.spec.entry_scene.clone()),
            requires: serde_json::to_value(&s.spec.requires).unwrap_or(Value::Null),
            scenes,
            spec: serde_json::to_value(&s.spec).unwrap_or(Value::Null),
            fingerprint: Some(crate::sop::store::fingerprint_sop(&s.spec)),
            errors: Vec::new(),
        }
    }

    fn from_failure(f: &sop::LoadFailure) -> Self {
        Self {
            name: f.name.clone(),
            ok: false,
            path: f.path.display().to_string(),
            title: None,
            description: None,
            version: None,
            prompt: None,
            entry_scene: None,
            requires: Value::Null,
            scenes: Vec::new(),
            spec: Value::Null,
            fingerprint: None,
            errors: f.errors.clone(),
        }
    }
}

/// GET /api/sops
pub(crate) async fn list_sops(State(state): State<Arc<AppState>>) -> Json<Vec<SopItem>> {
    let entries = sop::load_dir(state.sops.root());

    let items = entries
        .into_iter()
        .map(|entry| match entry {
            sop::SopEntry::Ok(s) => SopItem {
                name: s.spec.name.clone(),
                ok: true,
                path: s.root.display().to_string(),
                title: s.spec.title.clone(),
                description: s.spec.description.clone(),
                version: s.spec.version.clone(),
                scene_count: Some(s.scene_order.len()),
                entry_scene: Some(s.spec.entry_scene.clone()),
                errors: Vec::new(),
            },
            sop::SopEntry::Failed(f) => SopItem {
                name: f.name.clone(),
                ok: false,
                path: f.path.display().to_string(),
                title: None,
                description: None,
                version: None,
                scene_count: None,
                entry_scene: None,
                errors: f.errors.clone(),
            },
        })
        .collect();

    Json(items)
}

/// GET /api/sops/{name}
pub(crate) async fn get_sop(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<SopDetail>, StatusCode> {
    let root = state.sops.root();
    for entry in sop::load_dir(root) {
        match entry {
            sop::SopEntry::Ok(s) if s.spec.name == name => {
                return Ok(Json(SopDetail::from_loaded(&s)));
            }
            sop::SopEntry::Failed(f) if f.name == name => {
                return Ok(Json(SopDetail::from_failure(&f)));
            }
            _ => {}
        }
    }
    Err(StatusCode::NOT_FOUND)
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct SaveBody {
    spec: sop::SopSpec,
    #[serde(default)]
    expect_hash: Option<String>,
}

/// PUT /api/sops/{name} —— 保存 SOP 壳（元信息）。
pub(crate) async fn save_sop(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(body): Json<SaveBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if body.spec.name != name {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "路径里的 name（{name}）与 spec.name（{}）不一致",
                body.spec.name
            ),
        ));
    }

    let errs = sop::validate::validate_sop(&body.spec, &name);
    if !errs.is_empty() {
        return Err((StatusCode::BAD_REQUEST, errs.join("\n")));
    }

    match state.sops.save_sop(&body.spec, body.expect_hash.as_deref()) {
        Ok(()) => Ok(Json(json!({ "saved": true, "name": name }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// PATCH /api/sops/{name}/meta —— 只改 SOP 壳的元信息。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct MetaPatch {
    title: String,
    prompt: String,
    description: String,
    entry_scene: String,
    requires: sop::spec::Requires,
    meta_tools: bool,
    enable_invoke: bool,
    enable_request: bool,
    default_model: String,
    #[serde(default)]
    expect_hash: Option<String>,
}

pub(crate) async fn patch_meta(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(patch): Json<MetaPatch>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let default_model = match patch.default_model.trim() {
        "" => None,
        s => Some(s.to_string()),
    };

    // 直接读当前 spec 再保存（SopRegistry 的写锁在 save_sop 里）。
    let Some(current) = state.sops.get(&name) else {
        return Err((StatusCode::NOT_FOUND, format!("SOP 不存在: {name}")));
    };
    let mut spec = current.spec.clone();
    spec.title = Some(patch.title.clone()).filter(|s| !s.trim().is_empty());
    spec.prompt.layout = patch.prompt.clone();
    spec.description = Some(patch.description.clone()).filter(|s| !s.trim().is_empty());
    spec.entry_scene = patch.entry_scene.clone();
    spec.requires = patch.requires.clone();
    spec.meta_tools = patch.meta_tools;
    spec.enable_invoke = patch.enable_invoke;
    spec.enable_request = patch.enable_request;
    spec.default_model = default_model;

    match state.sops.save_sop(&spec, patch.expect_hash.as_deref()) {
        Ok(()) => Ok(Json(json!({ "saved": true, "name": name }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// POST /api/sops/reload
pub(crate) async fn reload_sops(State(state): State<Arc<AppState>>) -> Json<Value> {
    let report = state.sops.reload();
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for entry in report {
        match entry {
            sop::SopEntry::Ok(s) => ok.push(s.spec.name.clone()),
            sop::SopEntry::Failed(f) => failed.push(json!({
                "name": f.name,
                "errors": f.errors,
            })),
        }
    }
    Json(json!({ "loaded": ok, "failed": failed }))
}

/// DELETE /api/sops/{name}
pub(crate) async fn delete_sop(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    match state.sops.remove(&name) {
        Ok(()) => Ok(Json(json!({ "deleted": true, "name": name }))),
        Err(sop::StoreError::NotFound(_)) => {
            Err((StatusCode::NOT_FOUND, format!("SOP 不存在: {name}")))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}
