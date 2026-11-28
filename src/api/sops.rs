//! SOP 查询接口。
//!
//! 只读。SOP 是纯文件（`~/.lumina/sops/`），这里每次请求现扫一遍目录，
//! 不缓存、不建索引 —— SOP 数量少，扫盘比维护缓存更可靠。

use crate::sop;
use axum::Json;
use uuid::Uuid;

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
    config: serde_json::Value,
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
    label: Option<String>,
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
    tools: serde_json::Value,
    /// 模式，key 是模式 id。
    modes: serde_json::Value,
    /// 节点，按 `sop.yaml` 里的声明顺序。
    nodes: Vec<NodeItem>,
    /// 连线，由各节点的 `next` 展开。
    connects: Vec<ConnectItem>,
    /// 原始 `SopSpec`，**可以直接改完原样回传**给 `PUT /api/sops/{name}`。
    ///
    /// 上面的 `nodes` / `connects` / `modes` 是给画布看图用的扁平化视图，
    /// 丢了信息（`next` 里的 label、`scripts`、`policies`…），不能拿来回写。
    /// 要编辑就用这一份。
    spec: serde_json::Value,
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
                n.next.iter().map(move |edge| ConnectItem {
                    source: n.id,
                    target: edge.target(),
                    label: edge.label().map(str::to_string),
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
            tools: serde_json::to_value(&s.spec.tools).unwrap_or(serde_json::Value::Null),
            modes: serde_json::to_value(&s.spec.modes).unwrap_or(serde_json::Value::Null),
            nodes,
            connects,
            spec: serde_json::to_value(&s.spec).unwrap_or(serde_json::Value::Null),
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
            tools: serde_json::Value::Null,
            modes: serde_json::Value::Null,
            nodes: Vec::new(),
            connects: Vec::new(),
            spec: serde_json::Value::Null,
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
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Result<Json<SopDetail>, axum::http::StatusCode> {
    let root = sop::load::default_root();
    for entry in sop::load_dir(&root) {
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
    Err(axum::http::StatusCode::NOT_FOUND)
}

/// GET /api/sops
///
/// 返回全部 SOP：能加载的 + 加载失败的，一个列表。
/// 目录不存在 = 还没有任何 SOP，返回空数组。
pub(crate) async fn list_sops() -> Json<Vec<SopItem>> {
    let root = sop::load::default_root();
    let entries = sop::load_dir(&root);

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
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::AppState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(body): Json<SaveBody>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;

    if body.spec.name != name {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("路径里的 name（{name}）与 spec.name（{}）不一致", body.spec.name),
        ));
    }

    // 没抢到目录锁说明可能有另一个实例在管这些文件，写进去会互相覆盖。
    if state.sop_lock.is_none() {
        return Err((
            StatusCode::CONFLICT,
            "SOP 目录未加锁（可能有另一个实例在运行），本次不提供写入".to_string(),
        ));
    }

    // 先校验，不合格的绝不落盘 —— 免得磁盘上出现一份读不回来的文件。
    let errs = sop::validate::validate(&body.spec, &name);
    if !errs.is_empty() {
        return Err((StatusCode::BAD_REQUEST, errs.join("\n")));
    }

    match state.sops.save(&body.spec, body.expect_hash.as_deref()) {
        Ok(()) => Ok(Json(serde_json::json!({ "saved": true, "name": name }))),
        Err(sop::StoreError::Stale) => Err((
            StatusCode::CONFLICT,
            "磁盘内容已被外部修改，请刷新后再改".to_string(),
        )),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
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
    tools: indexmap::IndexMap<String, sop::ToolPerm>,
    meta_tools: bool,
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
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::AppState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(patch): Json<MetaPatch>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;

    if state.sop_lock.is_none() {
        return Err((
            StatusCode::CONFLICT,
            "SOP 目录未加锁（可能有另一个实例在运行），本次不提供写入".to_string(),
        ));
    }

    // 两个字符串字段要转成 UUID。空 = 不指定。非法值当场报 400，
    // 别让 `unwrap_or_default` 把错的东西悄悄写进文件。
    let default_mode = match patch.default_mode.trim() {
        "" => None,
        s => match Uuid::parse_str(s) {
            Ok(id) => Some(id),
            Err(_) => {
                return Err((StatusCode::BAD_REQUEST, format!("default_mode 不是合法 UUID: {s}")))
            }
        },
    };
    let default_model = match patch.default_model.trim() {
        "" => None,
        s => Some(s.to_string()),
    };

    let result = state.sops.update(&name, patch.expect_hash.as_deref(), |spec| {
        // 传什么就设什么 —— 没有「不传 = 不动」。
        spec.title = Some(patch.title.clone()).filter(|s| !s.trim().is_empty());
        spec.prompt.layout = patch.prompt.clone();
        spec.tools = patch.tools.clone();
        spec.meta_tools = patch.meta_tools;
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
        Ok(()) => Ok(Json(serde_json::json!({ "saved": true, "name": name }))),
        Err(sop::StoreError::Stale) => Err((
            StatusCode::CONFLICT,
            "磁盘内容已被外部修改，请刷新后再改".to_string(),
        )),
        Err(sop::StoreError::NotFound(_)) => {
            Err((StatusCode::NOT_FOUND, format!("SOP 不存在: {name}")))
        }
        Err(sop::StoreError::Invalid(errs)) => {
            Err((StatusCode::BAD_REQUEST, errs.join("\n")))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

/// POST /api/sops/reload —— 重新扫描目录，刷新内存索引。
///
/// 手工改过文件后调它，不用重启进程。
pub(crate) async fn reload_sops(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::AppState>>,
) -> Json<serde_json::Value> {
    let report = state.sops.reload();
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for entry in report {
        match entry {
            sop::SopEntry::Ok(s) => ok.push(s.spec.name.clone()),
            sop::SopEntry::Failed(f) => failed.push(serde_json::json!({
                "name": f.name,
                "errors": f.errors,
            })),
        }
    }
    Json(serde_json::json!({ "loaded": ok, "failed": failed }))
}

/// DELETE /api/sops/{name} —— 删掉一份 SOP 的整个目录。
pub(crate) async fn delete_sop(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::AppState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;

    if state.sop_lock.is_none() {
        return Err((
            StatusCode::CONFLICT,
            "SOP 目录未加锁（可能有另一个实例在运行），本次不提供删除".to_string(),
        ));
    }

    match state.sops.remove(&name) {
        Ok(()) => Ok(Json(serde_json::json!({ "deleted": true, "name": name }))),
        Err(sop::StoreError::NotFound(_)) => {
            Err((StatusCode::NOT_FOUND, format!("SOP 不存在: {name}")))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}
