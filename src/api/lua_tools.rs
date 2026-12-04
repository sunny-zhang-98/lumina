//! 组合工具的 HTTP API：CRUD。
//!
//! **写的是 SOP 文件**：脚本住在 `sop.yaml` 的 `scripts` 表里，与 `luamgr.*`
//! 工具操作的是同一处。所以所有写接口都必须带 `sop` 指定改哪份
//! （工具那边是从会话绑定推出来的，页面这边由用户显式选）。
//!
//! 写完同步 registry：不注册，模型就看不见这个工具。

use crate::sop::StoreError;
use crate::tools::luatool::tool::ScriptDef;
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type R = Result<Json<Value>, (StatusCode, String)>;

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// 把 `SopRegistry` 的错误转成合适的状态码。
fn store_err(e: StoreError) -> (StatusCode, String) {
    match e {
        StoreError::NotFound(_) => (StatusCode::NOT_FOUND, e.to_string()),
        StoreError::Invalid(errs) => (StatusCode::BAD_REQUEST, errs.join("；")),
        StoreError::Stale => (StatusCode::CONFLICT, e.to_string()),
        StoreError::Other(_) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn bad(msg: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.to_string())
}

/// 列表查询参数。
#[derive(Deserialize, Default)]
pub(crate) struct ListQuery {
    /// 只看某一份 SOP 的组合工具。省略 = 全部 SOP 的都列。
    #[serde(default)]
    sop: Option<String>,
}

/// 取一份 SOP 的 `scripts`，序列化成数组返回。
///
/// 每项带上 `sop`：调用方改完要回传它，否则不知道写回哪儿。
fn scripts_of(state: &Arc<AppState>, sop_name: &str) -> Vec<Value> {
    let Some(sop) = state.sops.get(sop_name) else {
        return Vec::new();
    };
    sop.spec
        .scripts
        .iter()
        .map(|(key, raw)| {
            let def = ScriptDef::parse(raw).unwrap_or_default();
            let full_name = format!("lua.{key}");
            json!({
                "sop": sop_name,
                "name": key,
                "full_name": full_name,
                "chinese_name": def.chinese_name,
                "group": def.group,
                "description": def.description,
                "parameters": def.parameters,
                "script": def.script,
                "params_html": def.params_html,
                "params_text": def.params_text,
                "result_html": def.result_html,
                // 在不在 `tools` 里，直接决定模型看不看得见它。
                "granted": sop.spec.tools.contains_key(&full_name),
            })
        })
        .collect()
}

/// 写完把这份 SOP 的脚本同步进 registry。不注册 = 模型看不见。
fn sync(state: &Arc<AppState>, sop_name: &str) {
    if let Some(sop) = state.sops.get(sop_name) {
        crate::tools::luatool::sync_spec(&state.registry, &state.sops, &sop.spec);
    }
}

/// GET /api/lua-tools[?sop=name]
pub(crate) async fn list(State(state): State<Arc<AppState>>, Query(q): Query<ListQuery>) -> R {
    let names = match q.sop.filter(|s| !s.trim().is_empty()) {
        Some(one) => vec![one],
        None => state.sops.names(),
    };
    let mut out = Vec::new();
    for n in names {
        out.extend(scripts_of(&state, &n));
    }
    Ok(Json(json!(out)))
}

#[derive(Deserialize)]
pub(crate) struct Body {
    /// 目标 SOP 名。页面没有会话上下文，只能显式给。
    #[serde(default)]
    sop: Option<String>,
    name: String,
    #[serde(default)]
    chinese_name: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    description: String,
    #[serde(default = "empty_obj")]
    parameters: Value,
    script: String,
    #[serde(default)]
    params_html: Option<String>,
    #[serde(default)]
    params_text: Option<String>,
    #[serde(default)]
    result_html: Option<String>,
}

fn empty_obj() -> Value {
    json!({"type": "object", "properties": {}})
}

/// POST /api/lua-tools
pub(crate) async fn create(State(state): State<Arc<AppState>>, Json(b): Json<Body>) -> R {
    let name = b.name.trim().to_string();
    let full = crate::tools::luatool::full_name(&name).map_err(bad)?;
    if b.script.trim().is_empty() {
        return Err(bad("缺少 script"));
    }
    let sop_name = b
        .sop
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| bad("必须指定 sop（要写进哪份 SOP）"))?;

    let Some(sop) = state.sops.get(&sop_name) else {
        return Err((StatusCode::NOT_FOUND, format!("SOP `{sop_name}` 不存在")));
    };
    if sop.spec.scripts.contains_key(&name) {
        return Err((
            StatusCode::CONFLICT,
            format!("工具 `{full}` 在该 SOP 里已存在"),
        ));
    }

    let def = ScriptDef {
        chinese_name: if b.chinese_name.is_empty() {
            name.clone()
        } else {
            b.chinese_name
        },
        group: b.group,
        description: b.description,
        parameters: b.parameters,
        script: b.script,
        params_html: b.params_html.filter(|s| !s.is_empty()),
        params_text: b.params_text.filter(|s| !s.is_empty()),
        result_html: b.result_html.filter(|s| !s.is_empty()),
    };
    let raw = serde_json::to_value(&def).map_err(err)?;

    let (n, r) = (name.clone(), raw);
    state
        .sops
        .update(&sop_name, None, move |spec| {
            spec.scripts.insert(n, r);
            Ok(())
        })
        .map_err(store_err)?;
    sync(&state, &sop_name);

    Ok(Json(
        json!({ "sop": sop_name, "name": name, "full_name": full }),
    ))
}

/// PUT /api/lua-tools/{name}?sop=xxx
pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(q): Query<ListQuery>,
    Json(b): Json<Body>,
) -> R {
    let name = name.trim().to_string();
    let sop_name = b
        .sop
        .clone()
        .or(q.sop.clone())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| bad("必须指定 sop（要改哪份 SOP）"))?;
    if state.sops.get(&sop_name).is_none() {
        return Err((StatusCode::NOT_FOUND, format!("SOP `{sop_name}` 不存在")));
    }

    let new_name = b.name.trim().to_string();
    let full = crate::tools::luatool::full_name(&new_name).map_err(bad)?;
    if b.script.trim().is_empty() {
        return Err(bad("缺少 script"));
    }

    let def = ScriptDef {
        chinese_name: b.chinese_name,
        group: b.group,
        description: b.description,
        parameters: b.parameters,
        script: b.script,
        params_html: b.params_html.filter(|s| !s.is_empty()),
        params_text: b.params_text.filter(|s| !s.is_empty()),
        result_html: b.result_html.filter(|s| !s.is_empty()),
    };
    let raw = serde_json::to_value(&def).map_err(err)?;

    let (old, new, r) = (name.clone(), new_name.clone(), raw);
    state
        .sops
        .update(&sop_name, None, move |spec| {
            if old != new && spec.scripts.contains_key(&new) {
                return Err(vec![format!("`lua.{new}` 已存在")]);
            }
            if spec.scripts.shift_remove(&old).is_none() {
                return Err(vec![format!("`lua.{old}` 不存在")]);
            }
            // 改名要连带改 tools 白名单，否则等于把工具从模型视野里删掉。
            if old != new {
                let old_full = format!("lua.{old}");
                let new_full = format!("lua.{new}");
                if let Some(perm) = spec.tools.shift_remove(&old_full) {
                    spec.tools.insert(new_full, perm);
                }
            }
            spec.scripts.insert(new, r);
            Ok(())
        })
        .map_err(store_err)?;

    // 改名的语义是「删旧注册新」。
    if name != new_name {
        if let Ok(old_full) = crate::tools::luatool::full_name(&name) {
            state.registry.unregister(&old_full);
        }
    }
    sync(&state, &sop_name);

    Ok(Json(
        json!({ "sop": sop_name, "name": new_name, "full_name": full }),
    ))
}

/// DELETE /api/lua-tools/{name}?sop=xxx
pub(crate) async fn delete(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(q): Query<ListQuery>,
) -> R {
    let name = name.trim().to_string();
    let sop_name = q
        .sop
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| bad("必须指定 sop（要删哪份 SOP 里的）"))?;

    let n = name.clone();
    state
        .sops
        .update(&sop_name, None, move |spec| {
            if spec.scripts.shift_remove(&n).is_none() {
                return Err(vec![format!("`lua.{n}` 不存在")]);
            }
            spec.tools.shift_remove(&format!("lua.{n}"));
            Ok(())
        })
        .map_err(store_err)?;

    if let Ok(full) = crate::tools::luatool::full_name(&name) {
        state.registry.unregister(&full);
    }
    Ok(Json(json!({ "sop": sop_name, "deleted": name })))
}
