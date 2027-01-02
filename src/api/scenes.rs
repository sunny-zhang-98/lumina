//! 情景模式（scene）CRUD。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::sop::spec::{
    Next, PromptSpec, ResourceMode, ResourceRule, SceneSpec, StepNode, StepType, ToolGrant,
};
use crate::sop::DeleteMode;
use crate::sop::StoreError;
use crate::AppState;
use indexmap::IndexMap;
use uuid::Uuid;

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

#[derive(Debug, Clone, Serialize)]
pub struct SceneStepMeta {
    pub id: Uuid,
    pub title: String,
    #[serde(rename = "type")]
    pub r#type: StepType,
}

#[derive(Debug, Clone, Serialize)]
pub struct SceneMeta {
    pub name: String,
    pub title: Option<String>,
    pub node_count: usize,
    pub is_entry: bool,
    /// 只作父场景用，不能入栈。
    pub inherit_only: bool,
    /// 场景里的流链（按 steps 顺序）。
    pub chain: Vec<SceneStepMeta>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SceneSopMeta {
    pub name: String,
    pub title: Option<String>,
    pub scene_count: usize,
}

/// GET /api/scenes —— SOP 列表（供场景管理页选择）。
pub async fn list_sops(State(state): State<Arc<AppState>>) -> Result<Json<Vec<SceneSopMeta>>, ApiErr> {
    let mut out = Vec::new();
    for name in state.sops.names() {
        if let Some(s) = state.sops.get(&name) {
            out.push(SceneSopMeta {
                name,
                title: s.spec.title.clone(),
                scene_count: s.scene_order.len(),
            });
        }
    }
    Ok(Json(out))
}

pub async fn list_scenes(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
) -> Result<Json<Vec<SceneMeta>>, ApiErr> {
    let Some(s) = state.sops.get(&sop) else {
        return Err(not_found(format!("SOP 不存在: {sop}")));
    };
    let mut out = Vec::new();
    for name in &s.scene_order {
        if let Some(scene) = s.scene(name) {
            out.push(SceneMeta {
                name: name.clone(),
                title: scene.spec.title.clone(),
                node_count: scene.spec.steps.len(),
                is_entry: s.spec.entry_scene == *name,
                inherit_only: scene.spec.inherit_only,
                chain: scene
                    .spec
                    .steps
                    .iter()
                    .map(|n| SceneStepMeta {
                        id: n.id,
                        title: n.title.clone(),
                        r#type: n.r#type,
                    })
                    .collect(),
            });
        }
    }
    Ok(Json(out))
}

pub async fn get_scene(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
) -> Result<Json<SceneSpec>, ApiErr> {
    let Some(s) = state.sops.get(&sop) else {
        return Err(not_found(format!("SOP 不存在: {sop}")));
    };
    let Some(loaded) = s.scene(&scene) else {
        return Err(not_found(format!("scene 不存在: {scene}")));
    };
    Ok(Json(loaded.spec.clone()))
}

#[derive(Debug, Deserialize)]
pub struct SceneCreateBody {
    pub name: String,
}

/// POST /api/scenes/{sop} —— 新建场景（同名已存在则拒绝）。
///
/// 只收一个 `name`：其余字段由后端填默认值 —— 空场景的 `entry` 是一个
/// `user_talk` 节点，`tools` / `policies` / `resources` 都空。
pub async fn create_scene(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
    Json(body): Json<SceneCreateBody>,
) -> Result<Json<()>, ApiErr> {
    let name = body.name.trim().to_string();
    if !crate::sop::validate::is_valid_scene_name(&name) {
        return Err(bad(
            "场景名非法：只能用字母、数字、下划线，且不能以数字开头",
        ));
    }
    // 快路径：同名已存在直接 409（锁内 create_scene 仍会兜底拒绝）。
    let Some(loaded) = state.sops.get(&sop) else {
        return Err(not_found(format!("SOP 不存在: {sop}")));
    };
    if loaded.scene(&name).is_some() {
        return Err((StatusCode::CONFLICT, format!("场景 `{name}` 已存在")));
    }
    let entry = Uuid::new_v4();
    let spec = SceneSpec {
        api_version: 2,
        name,
        title: None,
        persona: None,
        extends: vec![],
        inherit_only: false,
        remove: vec![],
        tools: Default::default(),
        policies: vec![],
        resources: vec![],
        resource_default: Some(crate::sop::spec::ResourceMode::Ask),
        entry,
        steps: vec![StepNode {
            id: entry,
            r#type: StepType::UserTalk,
            title: "开始".to_string(),
            config: serde_json::json!({}),
            next: vec![],
            position: None,
        }],
    };
    state.sops.create_scene(&sop, &spec).map_err(map_err)?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
pub struct SceneMetaBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub persona: Option<PromptSpec>,
    #[serde(default)]
    pub extends: Vec<String>,
    #[serde(default)]
    pub inherit_only: bool,
}

/// PATCH /api/scenes/{sop}/{scene}/meta —— 改基础信息（链不动）。
pub async fn patch_scene_meta(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
    Json(body): Json<SceneMetaBody>,
) -> Result<Json<()>, ApiErr> {
    state
        .sops
        .update_scene_meta(
            &sop,
            &scene,
            body.title,
            body.persona,
            body.extends,
            body.inherit_only,
        )
        .map_err(map_err)?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
pub struct SceneToolsBody {
    #[serde(default)]
    pub tools: IndexMap<String, ToolGrant>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// PUT /api/scenes/{sop}/{scene}/tools —— 改工具授权 + remove（链不动）。
pub async fn put_scene_tools(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
    Json(body): Json<SceneToolsBody>,
) -> Result<Json<()>, ApiErr> {
    state
        .sops
        .update_scene_tools(&sop, &scene, body.tools, body.remove)
        .map_err(map_err)?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
pub struct ScenePoliciesBody {
    #[serde(default)]
    pub policies: Vec<String>,
}

/// PUT /api/scenes/{sop}/{scene}/policies —— 改场景引用的策略名（链不动）。
pub async fn put_scene_policies(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
    Json(body): Json<ScenePoliciesBody>,
) -> Result<Json<()>, ApiErr> {
    state
        .sops
        .update_scene_policies(&sop, &scene, body.policies)
        .map_err(map_err)?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
pub struct SceneResourcesBody {
    #[serde(default)]
    pub resources: Vec<ResourceRule>,
    #[serde(default)]
    pub resource_default: Option<ResourceMode>,
}

/// PUT /api/scenes/{sop}/{scene}/resources —— 改资源规则 + 默认档位（链不动）。
pub async fn put_scene_resources(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
    Json(body): Json<SceneResourcesBody>,
) -> Result<Json<()>, ApiErr> {
    state
        .sops
        .update_scene_resources(&sop, &scene, body.resources, body.resource_default)
        .map_err(map_err)?;
    Ok(Json(()))
}

pub async fn delete_scene(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
) -> Result<Json<()>, ApiErr> {
    state.sops.remove_scene(&sop, &scene).map_err(map_err)?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
pub struct SceneRenameBody {
    pub to: String,
}

/// POST /api/scenes/{sop}/{scene}/rename
pub async fn rename_scene(
    State(state): State<Arc<AppState>>,
    Path((sop, scene)): Path<(String, String)>,
    Json(body): Json<SceneRenameBody>,
) -> Result<Json<()>, ApiErr> {
    state
        .sops
        .rename_scene(&sop, &scene, &body.to)
        .map_err(map_err)?;
    Ok(Json(()))
}

/// DELETE /api/sops/{name}/steps/{step_id}?mode=self|cascade
///
/// `mode` 缺省 = `cascade`（连同下游子图一起删）。`self` = 只删自己，前驱接到后继。
pub async fn delete_step(
    State(state): State<Arc<AppState>>,
    Path((sop, step_id)): Path<(String, Uuid)>,
    Query(q): Query<DeleteStepQuery>,
) -> Result<StatusCode, ApiErr> {
    let mode = match q.mode.as_deref() {
        None | Some("cascade") => DeleteMode::Cascade,
        Some("self") => DeleteMode::SelfOnly,
        Some(other) => return Err(bad(format!("未知的删除方式: {other}"))),
    };
    state.sops.delete_step(&sop, step_id, mode).map_err(map_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct DeleteStepQuery {
    #[serde(default)]
    pub mode: Option<String>,
}

/// 一个待替换的节点内容（`patch_step` 用）。`id` / `position` 不从请求体取。
#[derive(Debug, Deserialize)]
pub struct StepPatchBody {
    #[serde(rename = "type")]
    pub r#type: StepType,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub config: serde_json::Value,
    /// `null` / 缺省 = 沿用原出口。只改标题时才不用把整份 next 传上来。
    #[serde(default)]
    pub next: Option<Vec<Next>>,
}

/// PATCH /api/sops/{name}/steps/{step_id} —— 改一个节点的内容。
///
/// 只换 `type` / `title` / `config` / `next`，`id` / `position` 保留。
/// `next` 缺省表示不动出口。节点所属 scene 由后端反查（前端不必传）。
pub async fn patch_step(
    State(state): State<Arc<AppState>>,
    Path((sop, step_id)): Path<(String, Uuid)>,
    Json(body): Json<StepPatchBody>,
) -> Result<Json<()>, ApiErr> {
    let replace_next = body.next.is_some();
    let node = StepNode {
        id: step_id,
        r#type: body.r#type,
        title: body.title,
        config: body.config,
        next: body.next.unwrap_or_default(),
        position: None,
    };
    state
        .sops
        .patch_step(&sop, step_id, node, replace_next)
        .map_err(map_err)?;
    Ok(Json(()))
}

/// 一个待插入的新节点（`apply-after` 用）。
#[derive(Debug, Deserialize)]
pub struct NewNodeBody {
    #[serde(rename = "type")]
    pub r#type: StepType,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub config: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct ApplyAfterBody {
    /// 插在哪个节点之后。`null` = 往空场景插第一个节点（新节点成为 entry）。
    #[serde(default)]
    pub after: Option<Uuid>,
    /// `after` 为 null 时用它指定目标 scene。
    #[serde(default)]
    pub scene: Option<String>,
    pub node: NewNodeBody,
    #[serde(default)]
    pub expect_hash: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ApplyAfterResp {
    pub node_id: Uuid,
}

/// POST /api/sops/{name}/apply-after —— 在 `after` 节点之后插一个新节点。
/// `after` 为 null 时：往 `scene` 指定的空场景插第一个节点，新节点成为 entry。
pub async fn apply_after(
    State(state): State<Arc<AppState>>,
    Path(sop): Path<String>,
    Json(body): Json<ApplyAfterBody>,
) -> Result<Json<ApplyAfterResp>, ApiErr> {
    let node = StepNode {
        id: Uuid::new_v4(),
        r#type: body.node.r#type,
        title: body.node.title,
        config: body.node.config,
        next: Vec::new(),
        position: None,
    };
    let node_id = state
        .sops
        .apply_after(&sop, body.scene.as_deref(), body.after, node)
        .map_err(map_err)?;
    Ok(Json(ApplyAfterResp { node_id }))
}
