//! SOP 查询与写入接口（scene 化）。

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
            scenes,
            spec: serde_json::to_value(&s.spec).unwrap_or(Value::Null),
            fingerprint: Some(crate::sop::store::fingerprint_sop(&s.spec)),
            errors: s.errors.clone(),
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
                errors: s.errors.clone(),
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
pub(crate) struct SopCreateBody {
    name: String,
}

/// POST /api/sops —— 新建 SOP，只收一个 `name`。
///
/// 其余字段由后端填默认值，并同时建好入口场景（同名 `start`，带一个
/// `user_talk` 节点）—— 新建完就是一个能跑的 SOP。
pub(crate) async fn create_sop(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SopCreateBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "SOP 名不能为空".to_string()));
    }
    if name.contains('/') || name.contains('\\') {
        return Err((
            StatusCode::BAD_REQUEST,
            "SOP 名不能包含 / 或 \\".to_string(),
        ));
    }
    if state.sops.get(&name).is_some() {
        return Err((StatusCode::CONFLICT, format!("SOP `{name}` 已存在")));
    }

    let entry_scene = "start".to_string();
    let spec = sop::spec::SopSpec {
        api_version: 2,
        name: name.clone(),
        title: None,
        description: None,
        version: None,
        prompt: sop::spec::PromptSpec {
            layout: "你是助手".to_string(),
        },
        default_model: None,
        meta_tools: false,
        enable_invoke: false,
        enable_request: false,
        entry_scene,
    };
    state.sops.save_sop(&spec, None).map_err(|e| sop_err(e, &name))?;

    let entry = uuid::Uuid::new_v4();
    let scene = sop::spec::SceneSpec {
        api_version: 2,
        name: "start".to_string(),
        title: None,
        persona: None,
        extends: vec![],
        inherit_only: false,
        remove: vec![],
        tools: Default::default(),
        policies: vec![],
        resources: vec![],
        resource_default: Some(sop::spec::ResourceMode::Ask),
        entry,
        steps: vec![sop::spec::StepNode {
            id: entry,
            r#type: sop::spec::StepType::UserTalk,
            title: "开始".to_string(),
            config: serde_json::json!({}),
            next: vec![],
            position: None,
        }],
    };
    state
        .sops
        .create_scene(&name, &scene)
        .map_err(|e| sop_err(e, &name))?;

    Ok(Json(json!({ "created": true, "name": name })))
}

/// PATCH /api/sops/{name}/meta —— 只改 SOP 壳的元信息。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct MetaPatch {
    title: String,
    prompt: String,
    description: String,
    entry_scene: String,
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
