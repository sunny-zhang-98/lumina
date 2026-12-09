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
    tokio::spawn(async move {
        if let Err(e) = engine.start_flow(&state, role_id, session_id).await {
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
    tokio::spawn(async move {
        if let Err(e) = engine.next(&state, session_id, target_step_id).await {
            eprintln!("⚠️ [flow] 推进 {session_id} 失败: {e}");
        }
    });
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct InputBody {
    pub session_id: String,
    /// 用户在「等输入」的节点上填的那句话。
    pub text: String,
}

/// POST /api/flows/input —— 给等输入的 `send_command` 节点补一句话。
///
/// 同样 fire-and-forget：一句话补完，后面可能是一整轮 agent loop。
/// 空串在这里直接挡掉，免得白白占一次 `flow_lock`。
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

/// GET /api/roles/{id}/flow —— 整张图（角色上的流：节点 + 连线）一次给前端。
///
/// **没有「流程列表」了**：角色就是流，选角色的地方就是选流的地方。
pub async fn flow_state(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&session_id).map_err(|_| bad("invalid session_id"))?;

    // 进度只看 DB：当前位置在 `sessions.step_id`，没记录就是 SOP 的 entry。
    // 这套判断全在 `current_step` 里，这里不再各补一遍。
    let Some(step) = state
        .flow_engine
        .current_step(&state, session_id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Ok(Json(serde_json::json!({})));
    };
    let step = Some(step);

    let is_user_talk = step
        .as_ref()
        .and_then(|s| s.step_type())
        .map(|t| t == crate::models::flow::StepType::UserTalk)
        .unwrap_or(false);

    let choices = if is_user_talk {
        let cur = step.as_ref().unwrap();
        let mut out = Vec::new();
        let mut seen: Vec<Uuid> = Vec::new();

        for target_id in &cur.next {
            let target_id = *target_id;
            let Some(t) = state.sops.node(target_id) else {
                continue;
            };
            // 分支按钮的文字就是目标节点的标题 —— 连线本身不存名字。
            let mut label = t.title.clone();
            // 切工作模式节点：把目标模式名拼进 label，让流程条按钮上直接显示「切到谁」。
            if t.r#type == "switch_mode" {
                if let Some(mid) = t
                    .config
                    .get("mode_id")
                    .and_then(|v| v.as_str())
                    .and_then(|s| Uuid::parse_str(s).ok())
                {
                    if let Some(m) = state
                        .sops
                        .get_by_step(target_id)
                        .and_then(|s| s.spec.modes.get(&mid).cloned())
                    {
                        label = format!("{label} → {}", m.name);
                    }
                }
            }
            seen.push(target_id);
            out.push(serde_json::json!({
                "target_step_id": target_id,
                "label": label,
                "type": t.r#type,
                "title": t.title,
            }));
        }

        // 走到底了（没有任何下游）：补一张「回到起点」的卡片。
        //
        // 否则界面上就只剩一行「这里没有下一步」，用户除了开新会话没别的路。
        // 给一张能点的卡片，等于把「这一轮结束了，可以重来」做成一个动作。
        if out.is_empty() {
            if let Some(sop) = state.sops.get_by_step(cur.id) {
                let e = sop.entry();
                out.push(serde_json::json!({
                    "target_step_id": e.id,
                    "label": if e.title.trim().is_empty() { "Start".to_string() } else { e.title.clone() },
                    "type": e.r#type,
                    "title": e.title,
                }));
            }
        }

        out
    } else {
        Vec::new()
    };

    let history = crate::repositories::flow::FrameRepository::history(&state.sea_db, session_id)
        .await
        .map_err(internal)?;

    // 上一次推进失败的原因。`drive` 会把它写进当前位置那条 frame 的 payload，
    // 所以刷新页面也还在 —— 光靠广播的话，用户刷新时早就错过了。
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

    // 为什么没有出口卡片？把判断依据原样给出去。
    //
    // 以前这里只回 `choices: []`，前端就「没有任何可点的按钮」，用户只能猜是
    // 卡住了还是走完了。`at_type` 让人一眼看出是不是停在中间节点上（那本来就不该有卡片）。
    Ok(Json(serde_json::json!({
        "current_step": step,
        "choices": choices,
        "history": history,
        // 给界面看的诊断：当前位置的类型。
        "at_type": step.as_ref().map(|s| s.r#type.clone()),
        "at_id": step.as_ref().map(|s| s.id),
        "is_user_talk": is_user_talk,
        "error": last_error,
    })))
}
