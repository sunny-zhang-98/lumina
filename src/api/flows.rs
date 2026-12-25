//! 流程 API：点下游、提交输入、取当前状态。
//!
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
pub struct RouteBody {
    pub session_id: String,
    /// 边从这里连出去（通常是当前节点）。
    pub from_step_id: String,
    /// 走到哪儿。
    pub to_step_id: String,
}

/// POST /api/flows/route —— `>` 导航：连一条边，再走上去。
///
/// 和 `/api/flows/next` 的区别：这里**会写 `sop.yaml`**（在 `from` 后面接一条到
/// `to` 的边）。同样是 fire-and-forget，界面靠 WS / 重拉拿新状态。
pub async fn route(
    State(state): State<Arc<AppState>>,
    Json(body): Json<RouteBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let session_id = Uuid::parse_str(&body.session_id).map_err(|_| bad("invalid session_id"))?;
    let from_step_id =
        Uuid::parse_str(&body.from_step_id).map_err(|_| bad("invalid from_step_id"))?;
    let to_step_id = Uuid::parse_str(&body.to_step_id).map_err(|_| bad("invalid to_step_id"))?;

    let engine = state.flow_engine.clone();
    tokio::spawn(async move {
        if let Err(e) = engine
            .route_to(&state, session_id, from_step_id, to_step_id)
            .await
        {
            eprintln!("⚠️ [flow] 导航 {session_id} 失败: {e}");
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

/// GET /api/flows/state/{session_id} —— 当前节点 + 下游卡片 + 轨迹一次给前端。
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
            // 不再往 `switch_mode` 的标题后面拼模式名：按钮上只要节点名。
            let label = t.title.clone();
            seen.push(target_id);
            out.push(serde_json::json!({
                "target_step_id": target_id,
                "label": label,
                "type": t.r#type,
                "title": t.title,
            }));
        }

        // 走到底了（没有任何下游）：**不再补「回到起点」卡片**。
        //
        // 从前这里补一张卡片是因为无下游时流程会自动回写 entry，卡片只是把
        // 那个隐式行为露出来；现在位置就停在叶子上，再补卡片会误导用户
        // 以为「点它才算结束」。想从头开始走 `/route` 跳到某个用户节点。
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

    // 走过的路 + 当前位置 + 待选，串成一条给人看的链（从左到右）。
    //
    // 只取**当前 SOP 里还存在的节点**：轨迹是历史的，节点可能已经被删掉 / 改名，
    // 拿不存在的 id 画一个空心块只会让人以为流程断了。
    // 相邻重复合并：一步走同一个节点两遍（比如回跳）只显示一次，否则链上一串
    // 一模一样的方块，看不出走了几步。
    let mut chain: Vec<serde_json::Value> = Vec::new();
    let mut last_id: Option<Uuid> = None;
    for frame in &history {
        if Some(frame.step_id) == last_id {
            continue;
        }
        let Some(node) = state.sops.node(frame.step_id) else {
            continue;
        };
        last_id = Some(frame.step_id);
        chain.push(serde_json::json!({
            "step_id": node.id,
            "title": node.title,
            "type": node.r#type,
        }));
    }
    // 当前位置可能还没进 history（老会话 / 刚建），补上，不然链尾对不上。
    if let Some(cur) = step.as_ref() {
        if last_id != Some(cur.id) {
            chain.push(serde_json::json!({
                "step_id": cur.id,
                "title": cur.title,
                "type": cur.r#type,
            }));
        }
    }
    // 待选 = 即将执行的：跟 `choices` 同源，只是不用点、只画出来。
    for c in &choices {
        chain.push(serde_json::json!({
            "step_id": c["target_step_id"],
            "title": c["title"],
            "type": c["type"],
            "pending": true,
        }));
    }

    // 为什么没有出口卡片？把判断依据原样给出去。
    //
    // 以前这里只回 `choices: []`，前端就「没有任何可点的按钮」，用户只能猜是
    // 卡住了还是走完了。`at_type` 让人一眼看出是不是停在中间节点上（那本来就不该有卡片）。
    Ok(Json(serde_json::json!({
        "current_step": step,
        "choices": choices,
        "history": history,
        "chain": chain,
        // 给界面看的诊断：当前位置的类型。
        "at_type": step.as_ref().map(|s| s.r#type.clone()),
        "at_id": step.as_ref().map(|s| s.id),
        "is_user_talk": is_user_talk,
        "error": last_error,
    })))
}
