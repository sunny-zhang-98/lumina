//! 流程 API：启动、点下游、取当前状态。
//!
//! - `POST /api/flows/{id}/start`  在会话里启动流程
//! - `POST /api/flows/next`        用户点一个下游
//! - `GET  /api/flows/state/{session_id}`  当前节点 + 下游卡片 + 轨迹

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
pub struct StartBody {
    pub session_id: String,
}

/// POST /api/roles/{id}/start —— 启动这个角色的流。
///
/// **不等它跑完**：`drive` 可能一路推到 user_talk 之前，中间还要发消息跑
/// agent loop（几十秒）。请求只保证「已经记下起点并把推进任务发出去了」，
/// 后续进度由前端订阅 WS 的 `flow_state`，或刷新后查 `/api/flows/state`。
/// 这和 `chat_stream` / `post_message` 是同一个原则。
pub async fn start_flow(
    State(state): State<Arc<AppState>>,
    Path(role_id): Path<String>,
    Json(body): Json<StartBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let role_id = Uuid::parse_str(&role_id).map_err(|_| bad("invalid role_id"))?;
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;

    let engine = state.flow_engine.clone();
    let ctx = state.flow_ctx();
    tokio::spawn(async move {
        if let Err(e) = engine.start_flow(&ctx, role_id, session_id).await {
            // 没配 start 节点是常态（纯对话角色），只记一行
            eprintln!("ℹ️ [flow] 未启动 {session_id}: {e}");
        }
    });
    Ok(Json(serde_json::json!({ "started": true })))
}

#[derive(Deserialize)]
pub struct NextBody {
    pub session_id: String,
    pub target_step_id: String,
}

/// POST /api/flows/next —— 用户点一张出口卡片。
///
/// 同样 fire-and-forget：点完就返回，界面靠 WS / 重拉拿新状态。
pub async fn next(
    State(state): State<Arc<AppState>>,
    Json(body): Json<NextBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;
    let target_step_id =
        Uuid::parse_str(&body.target_step_id).map_err(|_| bad("invalid target_step_id"))?;

    let engine = state.flow_engine.clone();
    let ctx = state.flow_ctx();
    tokio::spawn(async move {
        if let Err(e) = engine.next(&ctx, session_id, target_step_id).await {
            eprintln!("⚠️ [flow] 推进 {session_id} 失败: {e}");
        }
    });
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// GET /api/roles/{id}/flow —— 整张图（角色上的流：节点 + 连线）一次给前端。
///
/// **没有「流程列表」了**：角色就是流，选角色的地方就是选流的地方。
pub async fn get_flow(
    State(state): State<Arc<AppState>>,
    Path(role_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let role_id = Uuid::parse_str(&role_id).map_err(|_| bad("invalid role_id"))?;
    let steps = crate::repositories::flow::StepRepository::list_by_role(&state.sea_db, role_id)
        .await
        .map_err(internal)?;
    let connects =
        crate::repositories::flow::ConnectRepository::list_by_role(&state.sea_db, role_id)
            .await
            .map_err(internal)?;
    Ok(Json(serde_json::json!({
        "role_id": role_id,
        "start_step_id": crate::repositories::role_flow::start_step_id(&state.sea_db, role_id)
            .await
            .map_err(internal)?
            .flatten(),
        "steps": steps,
        "connects": connects,
    })))
}

#[derive(Deserialize)]
pub struct UpdateFlowBody {
    /// 明确区分「不动」和「清空」：不传 = 不动，传 null = 清空。
    #[serde(default, deserialize_with = "double_option")]
    pub start_step_id: Option<Option<Uuid>>,
}

/// 把 JSON 的 `null` 和「字段缺失」区分开。
fn double_option<'de, D>(d: D) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<Uuid>::deserialize(d)?))
}

/// PUT /api/roles/{id}/flow —— 目前只改 start 节点。
pub async fn update_flow(
    State(state): State<Arc<AppState>>,
    Path(role_id): Path<String>,
    Json(body): Json<UpdateFlowBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let role_id = Uuid::parse_str(&role_id).map_err(|_| bad("invalid role_id"))?;
    if let Some(start) = body.start_step_id {
        crate::repositories::role_flow::set_start(&state.sea_db, role_id, start)
            .await
            .map_err(internal)?;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct StepBody {
    #[serde(rename = "type")]
    pub r#type: Option<String>,
    pub title: Option<String>,
    pub config: Option<serde_json::Value>,
}

/// POST /api/roles/{id}/steps
pub async fn create_step(
    State(state): State<Arc<AppState>>,
    Path(role_id): Path<String>,
    Json(body): Json<StepBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let role_id = Uuid::parse_str(&role_id).map_err(|_| bad("invalid role_id"))?;
    let ty = body.r#type.unwrap_or_else(|| "user_talk".to_string());
    if crate::models::flow::StepType::parse(&ty).is_none() {
        return Err(bad("未知节点类型"));
    }
    let step = crate::repositories::flow::StepRepository::create(
        &state.sea_db,
        role_id,
        &ty,
        body.title.as_deref().unwrap_or(""),
        body.config.unwrap_or_else(|| serde_json::json!({})),
    )
    .await
    .map_err(internal)?;
    Ok(Json(serde_json::json!(step)))
}

/// PUT /api/flows/steps/{step_id}
pub async fn update_step(
    State(state): State<Arc<AppState>>,
    Path(step_id): Path<String>,
    Json(body): Json<StepBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let step_id = Uuid::parse_str(&step_id).map_err(|_| bad("invalid step_id"))?;
    if let Some(ty) = &body.r#type {
        if crate::models::flow::StepType::parse(ty).is_none() {
            return Err(bad("未知节点类型"));
        }
    }
    let step = crate::repositories::flow::StepRepository::update(
        &state.sea_db,
        step_id,
        body.r#type,
        body.title,
        body.config,
    )
    .await
    .map_err(internal)?;
    Ok(Json(serde_json::json!(step)))
}

/// DELETE /api/flows/steps/{step_id}
pub async fn delete_step(
    State(state): State<Arc<AppState>>,
    Path(step_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let step_id = Uuid::parse_str(&step_id).map_err(|_| bad("invalid step_id"))?;
    crate::repositories::flow::StepRepository::delete(&state.sea_db, step_id)
        .await
        .map_err(internal)?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct ConnectBody {
    pub source_step_id: Uuid,
    pub target_step_id: Uuid,
    pub label: Option<String>,
}

/// POST /api/roles/{id}/connects
pub async fn create_connect(
    State(state): State<Arc<AppState>>,
    Path(role_id): Path<String>,
    Json(body): Json<ConnectBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let role_id = Uuid::parse_str(&role_id).map_err(|_| bad("invalid role_id"))?;
    if body.source_step_id == body.target_step_id {
        return Err(bad("不能连自己"));
    }
    let exists = crate::repositories::flow::ConnectRepository::exists(
        &state.sea_db,
        body.source_step_id,
        body.target_step_id,
    )
    .await
    .map_err(internal)?;
    if exists {
        return Err(bad("这条连线已存在"));
    }
    let connect = crate::repositories::flow::ConnectRepository::create(
        &state.sea_db,
        role_id,
        body.source_step_id,
        body.target_step_id,
        body.label,
    )
    .await
    .map_err(internal)?;
    Ok(Json(serde_json::json!(connect)))
}

#[derive(Deserialize)]
pub struct UpdateConnectBody {
    pub label: Option<String>,
}

/// PUT /api/flows/connects/{connect_id}
pub async fn update_connect(
    State(state): State<Arc<AppState>>,
    Path(connect_id): Path<String>,
    Json(body): Json<UpdateConnectBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let connect_id = Uuid::parse_str(&connect_id).map_err(|_| bad("invalid connect_id"))?;
    let connect = crate::repositories::flow::ConnectRepository::update_label(
        &state.sea_db,
        connect_id,
        body.label,
    )
    .await
    .map_err(internal)?;
    Ok(Json(serde_json::json!(connect)))
}

/// DELETE /api/flows/connects/{connect_id}
pub async fn delete_connect(
    State(state): State<Arc<AppState>>,
    Path(connect_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let connect_id = Uuid::parse_str(&connect_id).map_err(|_| bad("invalid connect_id"))?;
    crate::repositories::flow::ConnectRepository::delete(&state.sea_db, connect_id)
        .await
        .map_err(internal)?;
    Ok(Json(serde_json::json!({ "deleted": true })))
}

pub async fn flow_state(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&session_id).map_err(|_| bad("invalid session_id"))?;

    // 进度只看 DB：`flow_frames` 最后一条就是当前位置；没记录就是角色的
    // start 节点。这套判断全在 `current_step` 里，这里不再各补一遍。
    // 没有内存态要读，所以服务重启后这里照样是对的。
    let ctx = state.flow_ctx();
    let Some(step) = state
        .flow_engine
        .current_step(&ctx, session_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Ok(Json(serde_json::json!({})));
    };
    let role_id = step.role_id;
    let step = Some(step);

    let is_user_talk = step
        .as_ref()
        .and_then(|s| s.step_type())
        .map(|t| t == crate::models::flow::StepType::UserTalk)
        .unwrap_or(false);

    let choices = if is_user_talk {
        let cur_step = step.as_ref().unwrap().id;
        let connects =
            crate::repositories::flow::ConnectRepository::downstream(&state.sea_db, cur_step)
                .await
                .map_err(internal)?;
        let mut out = Vec::new();
        for c in connects {
            let target =
                crate::repositories::flow::StepRepository::find_by_id(&state.sea_db, c.target_step_id)
                    .await
                    .map_err(internal)?;
            let (label, ty, title) = match &target {
                Some(t) => (
                    c.label.clone().unwrap_or_else(|| t.title.clone()),
                    t.r#type.clone(),
                    t.title.clone(),
                ),
                None => (c.label.clone().unwrap_or_default(), String::new(), String::new()),
            };
            // 切工作模式节点：把目标模式名拼进 label，让流程条按钮上直接显示「切到谁」。
            let label = if ty == "switch_mode" {
                let mid = target
                    .as_ref()
                    .and_then(|t| t.config.get("mode_id"))
                    .and_then(|v| v.as_str())
                    .and_then(|s| Uuid::parse_str(s).ok());
                match mid {
                    Some(mid) => match crate::repositories::work_mode::find(&state.sea_db, mid).await {
                        Ok(Some(m)) => format!("{label} → {}", m.name),
                        _ => label,
                    },
                    None => label,
                }
            } else {
                label
            };
            out.push(serde_json::json!({
                "target_step_id": c.target_step_id,
                "label": label,
                "type": ty,
                "title": title,
            }));
        }

        // 「直达」也是出口：user_talk 节点可以额外指定一个别的 user_talk 节点，
        // 不画连线就能跳过去。它和连线出口并列，用户看到的是同一排卡片。
        if let Some(step) = &step {
            let jump = step
                .config
                .get("jump_to")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok());
            if let Some(target_id) = jump {
                if let Ok(Some(t)) =
                    crate::repositories::flow::StepRepository::find_by_id(&state.sea_db, target_id)
                        .await
                {
                    // 防重：用户可能同时画了连线又配了直达，指向同一个节点
                    if !out.iter().any(|c| c["target_step_id"] == t.id.to_string()) {
                        out.push(serde_json::json!({
                            "target_step_id": t.id.to_string(),
                            "label": if t.title.is_empty() { "直达".to_string() } else { t.title.clone() },
                            "type": t.r#type.clone(),
                            "title": t.title.clone(),
                        }));
                    }
                }
            }
        }
        out
    } else {
        Vec::new()
    };

    let history = crate::repositories::flow::FrameRepository::history(&state.sea_db, session_id)
        .await
        .map_err(internal)?;

    Ok(Json(serde_json::json!({
        "role_id": role_id,
        "current_step": step,
        "choices": choices,
        "history": history,
    })))
}
