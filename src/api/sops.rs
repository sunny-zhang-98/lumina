//! SOP 查询接口。
//!
//! 只读。SOP 是纯文件（`<data_dir>/sops/`，开发模式是 `.lumina-dev/sops/`），这里每次请求现扫一遍目录，
//! 不缓存、不建索引 —— SOP 数量少，扫盘比维护缓存更可靠。

use std::sync::Arc;

use indexmap::IndexMap;
use reqwest::StatusCode;
use serde_json::Value;

use crate::sop;
use axum::{Json, extract::{Path, State}};
use uuid::Uuid;
use serde_json::json;

/// 写盘类接口共用的错误映射：`SopRegistry::update` 的 `StoreError` → HTTP 响应。
///
/// `Stale` 一律 409 —— 磁盘被外部改过，前端要刷新重来，不自动重试。
fn sop_err(e: sop::StoreError, name: &str) -> (StatusCode, String) {
    match e {
        sop::StoreError::Stale => (
            StatusCode::CONFLICT,
            "磁盘内容已被外部修改，请刷新后再改".to_string(),
        ),
        sop::StoreError::NotFound(_) => {
            (StatusCode::NOT_FOUND, format!("SOP 不存在: {name}"))
        }
        sop::StoreError::Invalid(errs) => (StatusCode::BAD_REQUEST, errs.join("\n")),
        e => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// 列表里的一项。成功和失败用同一个形状，用 `ok` 区分。
#[derive(Debug, serde::Serialize)]
pub(crate) struct SopItem {
    /// 名字。成功时是 `spec.name`，失败时是目录名。
    name: String,
    /// 能不能用。`false` 时只有 `name` / `path` / `errors` 有意义。
    ok: bool,
    /// 所在目录的绝对路径。
    path: String,
    title: Option<String>,
    description: Option<String>,
    version: Option<String>,
    /// 节点数。失败时为 `None`。
    node_count: Option<usize>,
    /// 起点节点的标题，列表页拿来当副标题。
    entry_title: Option<String>,
    /// 失败原因，可能多条（一次报完）。成功时是空数组。
    errors: Vec<String>,
}

/// 一个节点，给画布用。
#[derive(Debug, serde::Serialize)]
pub(crate) struct NodeItem {
    id: Uuid,
    #[serde(rename = "type")]
    type_: String,
    title: String,
    config: Value,
    /// 是不是起点。
    is_entry: bool,
}

/// 一条连线。
///
/// 节点里只记了「我指向谁」，画布还得知道「从谁出发」，所以把 source 补上。
#[derive(Debug, serde::Serialize)]
pub(crate) struct ConnectItem {
    source: Uuid,
    target: Uuid,
}

/// GET /api/sops/{name} 的响应。
#[derive(Debug, serde::Serialize)]
pub(crate) struct SopDetail {
    name: String,
    ok: bool,
    path: String,
    title: Option<String>,
    description: Option<String>,
    version: Option<String>,
    /// 系统提示词。
    prompt: Option<String>,
    /// 起点节点 id。
    entry: Option<Uuid>,
    /// 工具放行配置。
    tools: Value,
    /// 模式，key 是模式 id。
    modes: Value,
    /// 节点，按 `sop.yaml` 里的声明顺序。
    nodes: Vec<NodeItem>,
    /// 连线，由各节点的 `next` 展开。
    connects: Vec<ConnectItem>,
    /// 原始 `SopSpec`，**可以直接改完原样回传**给 `PUT /api/sops/{name}`。
    ///
    /// 上面的 `nodes` / `connects` / `modes` 是给画布看图用的扁平化视图，
    /// 丢了信息（`next` 里的 label、`scripts`、`policies`…），不能拿来回写。
    /// 要编辑就用这一份。
    spec: Value,
    /// 内容指纹。回写时带在 `expect_hash` 里，磁盘被别人改过就会 409。
    fingerprint: Option<String>,
    /// 加载失败的原因，一次报完。成功时是空数组。
    errors: Vec<String>,
}

impl SopDetail {
    fn from_loaded(s: &sop::LoadedSop) -> Self {
        let nodes: Vec<NodeItem> = s
            .order
            .iter()
            .filter_map(|id| s.node(*id))
            .map(|n| NodeItem {
                id: n.id,
                type_: n.r#type.clone(),
                title: n.title.clone(),
                config: n.config.clone(),
                is_entry: n.id == s.spec.entry,
            })
            .collect();

        let connects: Vec<ConnectItem> = s
            .order
            .iter()
            .filter_map(|id| s.node(*id))
            .flat_map(|n| {
                n.next.iter().map(move |target| ConnectItem {
                    source: n.id,
                    target: *target,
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
            entry: Some(s.spec.entry),
            tools: serde_json::to_value(&s.spec.tools).unwrap_or(Value::Null),
            modes: serde_json::to_value(&s.spec.modes).unwrap_or(Value::Null),
            nodes,
            connects,
            spec: serde_json::to_value(&s.spec).unwrap_or(Value::Null),
            // 指纹按 `spec` 算，与 `PUT` 里 `expect_hash` 的口径一致 ——
            // 两边都走 `store::fingerprint` 的序列化路径，前端只是原样传递。
            fingerprint: Some(crate::sop::store::fingerprint(&s.spec)),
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
            entry: None,
            tools: Value::Null,
            modes: Value::Null,
            nodes: Vec::new(),
            connects: Vec::new(),
            spec: Value::Null,
            fingerprint: None,
            errors: f.errors.clone(),
        }
    }
}

/// GET /api/sops/{name}
///
/// 返回一个 SOP 的完整内容。
/// 名字找不到返回 404；找到了但加载失败返回 200 + `ok=false` + `errors`，
/// 这样前端能显示「这份 SOP 为什么坏了」，而不是只有一句 404。
pub(crate) async fn get_sop(
    State(state): State<Arc<crate::AppState>>,
    Path(name): Path<String>,
) -> Result<Json<SopDetail>, StatusCode> {
    // 用注册表记下的那个根目录，不重新算 `default_root()` —— 它每次都读
    // HOME/USERPROFILE，算出来的可能和写入侧不是同一个目录。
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

/// GET /api/sops
///
/// 返回全部 SOP：能加载的 + 加载失败的，一个列表。
/// 目录不存在 = 还没有任何 SOP，返回空数组。
pub(crate) async fn list_sops(
    State(state): State<Arc<crate::AppState>>,
) -> Json<Vec<SopItem>> {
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
                node_count: Some(s.order.len()),
                entry_title: Some(s.entry().title.clone()),
                errors: Vec::new(),
            },
            sop::SopEntry::Failed(f) => SopItem {
                name: f.name.clone(),
                ok: false,
                path: f.path.display().to_string(),
                title: None,
                description: None,
                version: None,
                node_count: None,
                entry_title: None,
                errors: f.errors.clone(),
            },
        })
        .collect();

    Json(items)
}

// ── 写入 ────────────────────────────────────────────────────────────────

/// PUT 请求体。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct SaveBody {
    /// 完整的 SOP。前端把画布上的改动序列化成这份结构送上来。
    spec: sop::SopSpec,
    /// 打开编辑时拿到的指纹。传了就在写前比对，不符返回 409。
    /// 首次创建传 `null`。
    #[serde(default)]
    expect_hash: Option<String>,
}

/// PUT /api/sops/{name} —— 保存一份 SOP。
///
/// 路径里的 `name` 必须与 `spec.name` 一致：目录名就是这个，改名得另开接口。
pub(crate) async fn save_sop(
    State(state): State<Arc<crate::AppState>>,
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

    // 先校验，不合格的绝不落盘 —— 免得磁盘上出现一份读不回来的文件。
    let errs = sop::validate::validate(&body.spec, &name);
    if !errs.is_empty() {
        return Err((StatusCode::BAD_REQUEST, errs.join("\n")));
    }

    match state.sops.save(&body.spec, body.expect_hash.as_deref()) {
        Ok(()) => Ok(Json(json!({ "saved": true, "name": name }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// PATCH /api/sops/{name}/meta 的请求体。
///
/// **只收元信息那几项**，不收 `nodes` / `next` / `modes` / `policies` / `scripts`。
/// 那些属于别的编辑面（画布、模式栏），由各自的接口改 —— 各改各的，
/// 才不会出现「保存角色设置把画布上的节点全抹了」这种事。
///
/// **全部必填**：传什么就设什么，没有「不传 = 不动」这一说。
/// 前端每次提交这几个字段的完整当前值，空就是空。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct MetaPatch {
    /// 显示标题。空字符串 = 退回用 `name` 显示。
    title: String,
    /// 系统提示词（`prompt.layout`）。
    prompt: String,
    /// 工具放行表，整表替换。`{ "fs.read_file": { "auto_run": true } }`。
    /// 顺序就是界面上排的顺序，原样保序写回。
    tools: IndexMap<String, sop::ToolPerm>,
    meta_tools: bool,
    /// 是否下发 `tool.invoke`。依赖 `meta_tools`。
    enable_invoke: bool,
    /// 是否下发 `tool.request`。依赖 `meta_tools`。
    enable_request: bool,
    /// 默认模型。空字符串 = 用系统默认。
    default_model: String,
    /// 默认工作模式。空字符串 = 不指定。
    default_mode: String,
    /// 打开时拿到的指纹。传了就先比对，不符返回 409。
    #[serde(default)]
    expect_hash: Option<String>,
}

/// PATCH /api/sops/{name}/meta —— 只改元信息（标题 / 提示词 / 工具 / 元工具 / 模型 / 默认模式）。
///
/// 流程节点、模式定义、策略库一概不碰 —— 那些归别的接口。
pub(crate) async fn patch_meta(
    State(state): State<Arc<crate::AppState>>,
    Path(name): Path<String>,
    Json(patch): Json<MetaPatch>,
) -> Result<Json<Value>, (StatusCode, String)> {

    // 两个字符串字段要转成 UUID。空 = 不指定。非法值当场报 400，
    // 别让 `unwrap_or_default` 把错的东西悄悄写进文件。
    let default_mode = match patch.default_mode.trim() {
        "" => None,
        s => match Uuid::parse_str(s) {
            Ok(id) => Some(id),
            Err(_) => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("default_mode 不是合法 UUID: {s}"),
                ))
            }
        },
    };
    let default_model = match patch.default_model.trim() {
        "" => None,
        s => Some(s.to_string()),
    };

    let result = state
        .sops
        .update(&name, patch.expect_hash.as_deref(), |spec| {
            // 传什么就设什么 —— 没有「不传 = 不动」。
            spec.title = Some(patch.title.clone()).filter(|s| !s.trim().is_empty());
            spec.prompt.layout = patch.prompt.clone();
            spec.tools = patch.tools.clone();
            spec.meta_tools = patch.meta_tools;
            spec.enable_invoke = patch.enable_invoke;
            spec.enable_request = patch.enable_request;
            spec.default_model = default_model.clone();
            spec.default_mode = default_mode;

            // 改完的整份 spec 才谈得上合法（比如 `default_mode` 必须在 `modes` 里），
            // 所以校验放在这里，不合格就不写盘。
            let errs = sop::validate::validate(spec, &name);
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs)
            }
        });

    match result {
        Ok(()) => Ok(Json(json!({ "saved": true, "name": name }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// PATCH /api/sops/{name}/modes/{mode_id} 的请求体。
///
/// 只收「一个模式」能改的那几项。**改了哪几项就传哪几项** —— 没传的保持原值，
/// 所以换名不会把放行表冲掉，调放行表也不会把名字冲掉。
///
/// 这和 `patch_meta` 的「传什么就设什么」不同：那边是一个完整的编辑面板，
/// 每次提交整段；这边是模式列表里的就地编辑，前端未必持有整份定义。
///
/// `nodes` / `prompt` / `tools` / 顶层 `policies` / 其它模式一概不碰。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct ModePatch {
    /// 模式名。不传 = 不改。
    #[serde(default)]
    name: Option<String>,
    /// 工具名 → 是否免确认。传了就**整表替换**。
    #[serde(default)]
    auto_run: Option<IndexMap<String, bool>>,
    /// 工具名 → 策略名列表。传了就**整表替换**。
    #[serde(default)]
    policies: Option<IndexMap<String, Vec<String>>>,
    /// 打开时拿到的指纹。传了就先比对，不符返回 409。
    #[serde(default)]
    expect_hash: Option<String>,
}

/// PATCH /api/sops/{name}/modes/{mode_id} —— 只改一个工作模式。
///
/// 存在的理由和 `patch_meta` 一样：每个编辑面只改自己那段。画布整份 `PUT`
/// 改的是节点和连线，模式编辑器只改 `modes[mode_id]` —— 两边同时开着也不会
/// 互相把对方的改动抹掉。
pub(crate) async fn patch_mode(
    State(state): State<Arc<crate::AppState>>,
    Path((name, mode_id)): Path<(String, String)>,
    Json(patch): Json<ModePatch>,
) -> Result<Json<Value>, (StatusCode, String)> {

    // 模式 id 是 `spec.modes` 的 key，本身就是 UUID。非法值当场 400，
    // 别让它变成一次「找不到这个模式」的 404 掩盖真正的错。
    let mode_id = match Uuid::parse_str(&mode_id) {
        Ok(id) => id,
        Err(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("mode_id 不是合法 UUID: {mode_id}"),
            ))
        }
    };

    let result = state
        .sops
        .update(&name, patch.expect_hash.as_deref(), |spec| {
            let Some(mode) = spec.modes.get_mut(&mode_id) else {
                // 用 `Invalid` 而不是 `NotFound`：这不是「SOP 不存在」，
                // 是这份 SOP 里没有这个模式。
                return Err(vec![format!("这份 SOP 里没有模式 {mode_id}")]);
            };

            if let Some(name) = &patch.name {
                mode.name = name.clone();
            }
            if let Some(auto_run) = patch.auto_run {
                mode.auto_run = auto_run;
            }
            if let Some(policies) = patch.policies {
                mode.policies = policies;
            }

            // 改完的整份 spec 才谈得上合法（模式名不能空、策略名得在库里…），
            // 所以校验放在这里，不合格就不写盘。
            let errs = sop::validate::validate(spec, &name);
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs)
            }
        });

    match result {
        Ok(()) => Ok(Json(json!({
            "saved": true,
            "name": name,
            "mode_id": mode_id,
        }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// PATCH /api/sops/{name}/policies 的请求体。
/// `nodes` / `modes` / `prompt` / `tools` / 其它一概不碰。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct PoliciesPatch {
    /// 策略名 → 策略定义。**整表替换**，保序。
    policies: IndexMap<String, sop::spec::PolicyDef>,
    /// 打开时拿到的指纹。传了就先比对，不符返回 409。
    #[serde(default)]
    expect_hash: Option<String>,
}

/// PATCH /api/sops/{name}/policies —— 只替换顶层策略库。
pub(crate) async fn patch_policies(
    State(state): State<Arc<crate::AppState>>,
    Path(name): Path<String>,
    Json(patch): Json<PoliciesPatch>,
) -> Result<Json<Value>, (StatusCode, String)> {

    let result = state
        .sops
        .update(&name, patch.expect_hash.as_deref(), |spec| {
            spec.policies = patch.policies.clone();

            // 改完的整份 spec 才谈得上合法（模式里引用的策略名必须在新库里），
            // 所以校验放在这里，不合格就不写盘。
            let errs = sop::validate::validate(spec, &name);
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs)
            }
        });

    match result {
        Ok(()) => Ok(Json(json!({ "saved": true, "name": name }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// POST /api/sops/{name}/apply-after 的请求体。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct ApplyAfterBody {
    /// 插在哪个节点之后（必须属于这份 SOP）。
    after: Uuid,
    /// 新节点：`type` / `title` / `config`。`id` / `next` 由后端分配。
    node: NewNode,
    /// 打开时拿到的指纹。传了就先比对，不符返回 409（**不自动重试**）。
    #[serde(default)]
    expect_hash: Option<String>,
}

/// 待插入的节点——不带 `id` / `next` / `position`，那些由后端定。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct NewNode {
    #[serde(rename = "type")]
    type_: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    config: Value,
}

/// POST /api/sops/{name}/apply-after —— 在 `after` 之后加一个新节点。
///
/// **新节点是 `after` 的一个新出口，不是它的前置。** `next` 是**分支列表**，
/// 不是链：`after.next = [C]` 插完是 `[C, new]`，而不是 `[new]` + `new.next = [C]`。
/// 后者会把 `after` 原来的一串出口全部变成「必须先经过新节点」。
///
/// 写入在一次 `SopRegistry::update` 里做完（自带写锁 + 指纹比对）；
/// 前端分两步写会把中间状态留下来。
///
/// 只写文件，**不执行任何东西** —— 执行由前端另外调 `POST /api/tools/run`。
pub(crate) async fn apply_after(
    State(state): State<Arc<crate::AppState>>,
    Path(name): Path<String>,
    Json(body): Json<ApplyAfterBody>,
) -> Result<Json<Value>, (StatusCode, String)> {

    let new_id = Uuid::new_v4();

    let result = state
        .sops
        .update(&name, body.expect_hash.as_deref(), |spec| {
            let Some(pos) = spec.nodes.iter().position(|n| n.id == body.after) else {
                return Err(vec![format!("节点不存在: {}", body.after)]);
            };

            // 新节点是 after 的**新增出口**：原来那串出口原样保留，新节点追加到末尾。
            // 新节点自己不带下游 —— 它就是一条新的分支终点（和 C 是并列关系）。
            spec.nodes[pos].next.push(new_id);

            spec.nodes.push(sop::StepNode {
                id: new_id,
                r#type: body.node.type_.clone(),
                title: body.node.title.clone(),
                config: body.node.config.clone(),
                next: Vec::new(),
                position: None,
            });

            let errs = sop::validate::validate(spec, &name);
            if errs.is_empty() {
                Ok(())
            } else {
                Err(errs)
            }
        });

    match result {
        Ok(()) => Ok(Json(json!({ "node_id": new_id }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

/// PATCH /api/sops/{name}/nodes/{node_id} —— 改一个节点的显示名（只动 `title`）。
///
/// 和 `apply_after` 一样走 `SopRegistry::update`（写锁 + 校验），只改这一个字段，
/// 其余节点、`next`、`config` 原样保留。改名不改流程走向，不动任何运行态。
pub(crate) async fn rename_node(
    State(state): State<Arc<crate::AppState>>,
    Path((name, node_id)): Path<(String, String)>,
    Json(body): Json<RenameNodeBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let node_id: Uuid = node_id
        .parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid node_id".to_string()))?;
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "标题不能为空".to_string()));
    }

    let result = state
        .sops
        .update(&name, body.expect_hash.as_deref(), |spec| {
            let Some(pos) = spec.nodes.iter().position(|n| n.id == node_id) else {
                return Err(vec![format!("节点不存在: {node_id}")]);
            };
            spec.nodes[pos].title = title.clone();
            Ok(())
        });

    match result {
        Ok(()) => Ok(Json(json!({ "ok": true, "title": title }))),
        Err(e) => Err(sop_err(e, &name)),
    }
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct RenameNodeBody {
    title: String,
    #[serde(default)]
    expect_hash: Option<String>,
}

/// POST /api/sops/reload —— 重新扫描目录，刷新内存索引。
///
/// 手工改过文件后调它，不用重启进程。
pub(crate) async fn reload_sops(
    State(state): State<Arc<crate::AppState>>,
) -> Json<Value> {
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

/// DELETE /api/sops/{name} —— 删掉一份 SOP 的整个目录。
pub(crate) async fn delete_sop(
    State(state): State<Arc<crate::AppState>>,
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
