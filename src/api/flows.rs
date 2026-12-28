//! 流程 API：点下游、提交输入、进入 scene、取当前状态。

use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

fn internal(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn bad(msg: &str) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.to_string())
}

#[derive(Deserialize)]
pub struct NextBody {
    pub session_id: String,
    pub target_step_id: String,
}

/// POST /api/flows/next —— 用户点一张出口卡片。
pub async fn next(
    State(state): State<Arc<AppState>>,
    Json(body): Json<NextBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;
    let target_step_id =
        Uuid::parse_str(&body.target_step_id).map_err(|_| bad("invalid target_step_id"))?;

    let Some((_, scene)) = state.sops.locate_step(target_step_id) else {
        return Err(bad("目标节点不存在"));
    };
    let target = crate::flow::ResolvedNext {
        scene,
        node: target_step_id,
    };
    let engine = state.flow_engine.clone();
    tokio::spawn(async move {
        if let Err(e) = engine.choose_next(&state, session_id, target).await {
            eprintln!("⚠️ [flow] 推进 {session_id} 失败: {e}");
        }
    });
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct InputBody {
    pub session_id: String,
    pub text: String,
}

/// POST /api/flows/input —— 给等输入的 `send_command` 节点补一句话。
pub async fn submit_input(
    State(state): State<Arc<AppState>>,
    Json(body): Json<InputBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;
    if body.text.trim().is_empty() {
        return Err(bad("输入不能为空"));
    }

    let engine = state.flow_engine.clone();
    tokio::spawn(async move {
        if let Err(e) = engine.submit_input(&state, session_id, body.text).await {
            eprintln!("⚠️ [flow] 提交输入 {session_id} 失败: {e}");
        }
    });
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct SceneOpBody {
    pub session_id: String,
    /// push / pop / replace / reset
    pub op: crate::flow::SceneOp,
    /// `pop` 不需要；其余三种必填
    #[serde(default)]
    pub scene: Option<String>,
}

/// POST /api/flows/scene —— 场景栈操作。
///
/// 请求体 `{ session_id, op: push|pop|replace|reset, scene? }`。
/// `scene` 只有 `pop` 不需要。返回改完后的栈（栈顶 = 当前场景）。
pub async fn scene_op(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SceneOpBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;
    state
        .flow_engine
        .scene_op(&state, session_id, body.op, body.scene.as_deref())
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let stack = state.runs.live(&session_id, &state).await.scene_stack();
    Ok(Json(serde_json::json!({
        "ok": true,
        "scene_stack": stack,
        "scene": stack.last(),
    })))
}

/// GET /api/flows/state/{session_id} —— 当前 scene + 节点 + 出口卡片。
pub async fn flow_state(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&session_id).map_err(|_| bad("invalid session_id"))?;

    let Some((scene, step)) = state
        .flow_engine
        .current(&state, session_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Ok(Json(serde_json::json!({})));
    };

    let sop_name =
        crate::repositories::session::SessionRepository::sop_name(&state.sea_db, session_id)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
    let Some(sop) = state.sops.get(&sop_name) else {
        return Ok(Json(serde_json::json!({})));
    };

    // 空场景：没有当前节点，只有 scene。
    let Some(step) = step else {
        return Ok(Json(serde_json::json!({
            "scene": scene,
            "current_step": null,
            "choices": [],
            "history": [],
            "chain": [],
            "at_type": null,
            "at_id": null,
            "is_user_talk": false,
            "error": null,
        })));
    };

    let entry_map: std::collections::HashMap<String, Uuid> = sop
        .scenes
        .iter()
        .map(|(name, s)| (name.clone(), s.spec.entry))
        .collect();

    let mut choices = Vec::new();
    if step.r#type == crate::sop::StepType::UserTalk {
        for next in &step.next {
            let Some(resolved) = crate::flow::ResolvedNext::resolve(next, &scene, &entry_map)
            else {
                continue;
            };
            let label = sop
                .scene(&resolved.scene)
                .and_then(|s| s.spec.steps.iter().find(|n| n.id == resolved.node))
                .map(|n| n.title.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| resolved.node.to_string().chars().take(8).collect());
            let ty = sop
                .scene(&resolved.scene)
                .and_then(|s| s.spec.steps.iter().find(|n| n.id == resolved.node))
                .map(|n| n.r#type)
                .unwrap_or(crate::sop::StepType::UserTalk);
            choices.push(serde_json::json!({
                "target_scene": resolved.scene,
                "target_step_id": resolved.node,
                "label": label,
                "type": ty,
                "title": label,
            }));
        }
    }

    let history = crate::repositories::flow::FrameRepository::history(&state.sea_db, session_id)
        .await
        .map_err(internal)?;

    let last_error = crate::repositories::flow::FrameRepository::current(&state.sea_db, session_id)
        .await
        .ok()
        .flatten()
        .and_then(|f| {
            f.payload
                .get("error")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });

    // 当前场景的节点链：按 scene 的 steps 顺序全列出来（不是历史轨迹）。
    let mut chain: Vec<serde_json::Value> = Vec::new();
    if let Some(sc) = sop.scene(&scene) {
        for node in &sc.spec.steps {
            chain.push(serde_json::json!({
                "step_id": node.id,
                "title": node.title,
                "type": node.r#type,
                "scene": scene,
            }));
        }
    }
    let scene_stack = state
        .runs
        .sessions
        .get(session_id)
        .map(|l| l.scene_stack())
        .unwrap_or_else(|| vec![scene.clone()]);
    Ok(Json(serde_json::json!({
        "scene": scene,
        "scene_stack": scene_stack,
        "current_step": step,
        "choices": choices,
        "history": history,
        "chain": chain,
        "at_type": step.r#type,
        "at_id": step.id,
        "is_user_talk": step.r#type == crate::sop::StepType::UserTalk,
        "error": last_error,
    })))
}
