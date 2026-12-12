use crate::models::agent_types::SseEvent;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::sse::{Event, Sse},
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

/// 流式和非流式聊天的公共查询参数
#[derive(Debug, Deserialize)]
pub(crate) struct ChatQuery {
    /// 要跑的会话。**必填** —— 建会话与写用户消息在
    /// `POST /api/chat/message`，这里只负责「跑」。
    session_id: Option<String>,
    /// 是否启用思考模式，默认 true
    thinking_enabled: Option<bool>,
    /// 模型 ID（如 "deepseek:deepseek-chat"），可选
    model_id: Option<String>,
    /// 信任度档位 1..=5。
    ///
    /// 走查询参数而不是只从 DB 读，是因为控件就在输入框边上、管的是**即将发起**
    /// 的这一轮；而新建会话时 `POST /api/chat/message` 才建出会话行，用户选档位
    /// 的那一刻还没有行可以写。缺省时回落会话已存的档位，再缺省则默认档。
    trust_level: Option<u8>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApproveBody {
    tool_use_id: String,
    approved: bool,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewQuery {
    session_id: String,
    tool_use_id: String,
}

/// GET /api/preview — 重新取一次工具预览
///
/// 存在的理由是「预览不进 DB」：工具历史里存的是**原始参数**，预览是运行时的、
/// 可随时重新问插件要的效果。所以刷新页面后卡片上那块就没了，前端在加载会话时
/// 对有 `pending` 审批的 tool_use 逐个调这里补回来。
///
/// 它是个**尽力而为**的补屏动作，因此没有错误路径：找不到 tool_use、已经审批过、
/// 工具不支持预览、插件离线、算不出来 —— 一律回空对象，前端当作「没有预览」。
/// 这跟审批本身无关，审批该走走。
pub(crate) async fn tool_preview(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PreviewQuery>,
) -> Result<Json<serde_json::Value>, String> {
    let session_id =
        Uuid::parse_str(&q.session_id).map_err(|_| "invalid session_id".to_string())?;
    let none = Json(serde_json::json!({}));

    let msgs = MessageRepository::find_by_session(&state.sea_db, session_id)
        .await
        .map_err(|e| format!("db: {e}"))?;

    // 一次扫描同时判两件事：定位目标 tool_use 块，以及**确认它还没有 tool_result**。
    // 后者不是多余的防御 —— 批准之后 tool_result 已经落库，页面却可能还拿着旧状态
    // 来要预览，那会把插件白跑一遍。预览无副作用，但没意义的事也不该做。
    let mut target: Option<(String, Value)> = None;
    let mut settled = false;
    for m in &msgs {
        for b in m.content.iter() {
            if b["type"] == "tool_result" && b["tool_use_id"] == q.tool_use_id {
                settled = true;
            }
            if b["type"] == "tool_use" && b["id"] == q.tool_use_id {
                target = Some((
                    b["name"].as_str().unwrap_or_default().to_string(),
                    b["input"].clone(),
                ));
            }
        }
    }
    if settled {
        return Ok(none);
    }
    let Some((api_name, input)) = target else {
        return Ok(none);
    };
    // 元工具要解包：`tool.invoke` 的落库块是 name=tool.invoke、input={name, params}，
    // 直接拿去预览只会落到 tool.invoke 本身（它不声明 preview，永远拿不到）。
    // 和 tool_exec 的主路径保持一致——预览的是内层工具 + 内层参数。
    //
    // 注意两边取名的方式不同：普通工具的落库 `name` 是模型侧下划线名，查
    // `lookup_by_api_name`；而 `tool.invoke` 的内层 `name` 是内部名（带点），
    // 只能查 `get`。用反了会静默拿不到工具、预览回空。
    let tool = if api_name == "tool.invoke" {
        let inner = input.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let params = input
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        state.registry.get(inner).map(|t| (t, params))
    } else {
        state
            .registry
            .lookup_by_api_name(&api_name)
            .map(|t| (t, input))
    };
    let Some((tool, input)) = tool else {
        return Ok(none);
    };

    // 工作目录落库，`SessionLive` 是进程内状态 —— 刷新页面后补取预览时，
    // 内存里可能还没有值（进程重启过），先跟库对齐一次。
    let Ok(sid) = uuid::Uuid::parse_str(&q.session_id) else {
        return Ok(none);
    };
    state.runs.live(&sid, &state).await;
    // 只算预览，不执行元工具 —— 不需要真工具表和授权表。
    let ctx = state.tool_context(sid, &q.tool_use_id);
    let Some(outcome) = tool.preview(input, &ctx).await else {
        return Ok(none);
    };

    Ok(Json(serde_json::json!({
        "summary": outcome.content,
        "render": outcome.render,
    })))
}

/// POST /api/chat/approve — 审批工具调用
///
/// 统一逻辑：从 DB 找到 tool_use 块 → 执行/拒绝 → 结果写 DB。
/// 前端收到响应后调用 /api/chat/resume（或 /api/chat/stream）继续对话。
pub(crate) async fn approve_tool(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ApproveBody>,
) -> Result<Json<serde_json::Value>, String> {
    // 审批**只给决定、不执行**。决定写进内存表，唤醒 agent loop 里等着的
    // `resolve_tool_uses`；执行统一发生在那里（带 runner 的标准执行段），
    // 顶层与内层一致 —— 不再有 `execute_rich` 这类审批专用的执行路径。

    // 顶层审批有 message_id、内层没有，但两者都落到同一张决定表。
    // 校验：这条调用确实在等着被审批（pending_notifies 里有它的 key）。
    let waiting = {
        let map = state.pending_notifies.lock().unwrap();
        map.contains_key(&body.tool_use_id)
    };
    if !waiting {
        return Err("这条审批已经不在了（可能已处理完或已过期）".to_string());
    }

    // 幂等：同一条 tool_use 只接受一次决定。重复审批（双击、刷新后仍显示待确认、
    // 会话重放）用 approvals 里是否已有记录来挡。
    {
        let mut decisions = state.approvals.lock().unwrap();
        if decisions.contains_key(&body.tool_use_id) {
            return Ok(Json(serde_json::json!({ "ok": true, "duplicated": true })));
        }
        decisions.insert(
            body.tool_use_id.clone(),
            crate::agent::ApprovalDecision {
                approved: body.approved,
                reason: body.reason.clone(),
            },
        );
    }

    if let Some(notify) = state
        .pending_notifies
        .lock()
        .unwrap()
        .get(&body.tool_use_id)
    {
        notify.notify_one();
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `POST /api/chat/abort` 的请求体。
#[derive(Deserialize)]
pub(crate) struct AbortBody {
    session_id: String,
}

/// POST /api/chat/abort — 中断某会话正在跑的这一轮。
///
/// 以前「中断」就等于关掉 SSE（`tx.closed()` 触发）。现在 agent loop 不跟连接
/// 同生共死了 —— 关流只影响自己看不看得见，不影响 loop 干什么 —— 所以中断必须
/// 显式发一次。`aborted` 为 false 表示没在跑（中止一个已结束的会话是正常操作）。
pub(crate) async fn abort_run(
    State(state): State<Arc<AppState>>,
    Json(body): Json<AbortBody>,
) -> Result<Json<serde_json::Value>, String> {
    let session_id =
        Uuid::parse_str(&body.session_id).map_err(|_| "invalid session_id".to_string())?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "aborted": state.runs.cancel(&session_id),
    })))
}

/// `POST /api/chat/message` 的请求体。
#[derive(Deserialize)]
pub(crate) struct PostMessageBody {
    session_id: Option<String>,
    /// 文本内容。**允许为空** —— 只发图不配文字是合法用例。
    /// 校验是「文本与图片至少一个」，见下方 handler。
    #[serde(default)]
    message: String,
    /// 随这条消息一起发出去的图片素材 id（来自 `POST /api/assets`）。
    ///
    /// 只带 id 不带数据：图片本体早就在上传时分开了（见 `assets` 模块），
    /// 这里再塞 base64 等于让消息接口背上几 MB 的 body。
    /// 顺序即图片在消息里的顺序，前端图上文下的约定由前端自己排。
    #[serde(default)]
    image_asset_ids: Vec<String>,
    /// 新建会话时一并写入的实例绑定：`plugin_id` → `instance_id`。
    ///
    /// 实例选择是「会话存在之前」做的，那时没有 `session_id` 可写
    /// （[`plugins::binding::BindingTable::set`] 对空 id 早退）。所以前端把
    /// 选择随第一条消息一起带过来，在这里落进绑定表 —— 只此一次，不追加请求。
    /// 已有会话（`session_id` 非空）时忽略：那种情况走
    /// `PUT /api/sessions/:id/plugin-bindings`。
    #[serde(default)]
    bindings: Option<HashMap<String, String>>,
}

/// POST /api/chat/message — 把用户消息写进 DB，返回会话 id。
///
/// **消息必须走 body，不能走 URL。** 流的通道是 `EventSource`，而它只会发 GET，
/// 于是「消息」曾被迫塞进 query string —— 请求行因此有硬上限：Vite dev proxy
/// 16 KiB（node `maxHeaderSize`）、hyper `MAX_URI_LEN = 65 534`（超了回 414）。
/// 中文经百分号编码一个字占 9 个字符，所以实际只有约 1 800 / 7 200 个汉字可用；
/// 再长就在 HTTP 解析层被 431/414 拒掉，**压根进不到 router** —— 于是没日志、
/// 没 SSE、消息也不落库，前端只看到一条自己乐观画出来的用户气泡。
///
/// 所以拆成两步：这里 POST 落库拿到 `session_id`，前端再开
/// `GET /api/chat/stream?session_id=…` 跑流（只带短参数）。
pub(crate) async fn post_message(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PostMessageBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let (session_id, is_new) = match body.session_id.as_deref() {
        Some(sid) => (
            Uuid::parse_str(sid)
                .map_err(|_| (StatusCode::BAD_REQUEST, "invalid session_id".to_string()))?,
            false,
        ),
        None => (
            SessionRepository::create(&state.sea_db, "")
                .await
                .map_err(sea_internal)?
                .id,
            true,
        ),
    };

    // 实例绑定只在新建会话时写：它是「会话前选择」的落地，只此一次。
    // 已有会话的绑定走 PUT /api/sessions/:id/plugin-bindings。
    //
    // 离线实例**跳过而非报错**：消息已经要落库，为一个绑定失败让整条请求
    // 失败会把用户消息也挡掉。跳过后由 `resolve` 规则 3（只剩一个在线实例
    // 就自动绑上）兜底。
    if is_new {
        if let Some(bindings) = &body.bindings {
            let session_key = session_id.to_string();
            for (plugin_id, instance_id) in bindings {
                if state.plugins.table().get(plugin_id, instance_id).is_some() {
                    state
                        .plugins
                        .bindings()
                        .set(&session_key, plugin_id, instance_id);
                }
            }
        }
    }

    // 图与文字至少要有一个。以前 `message` 是必填 String，现在放开成可空
    // ——但「空消息」依然不该被接受，否则会写进去一条什么都不含的用户消息。
    if body.message.trim().is_empty() && body.image_asset_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "消息内容为空".to_string(),
        ));
    }

    // 图在前、文字在后：Anthropic 官方建议的顺序，模型对「先看到图再读问题」
    // 的理解明显好于反过来。
    let mut content_blocks: Vec<serde_json::Value> = Vec::new();
    for asset_id in &body.image_asset_ids {
        // 校验素材真实存在：id 是客户端传来的，可能已过期或压根是编的。
        // 已经在窗口里删掉的图不该能用「猜一个 id」的方式引进来。
        let Some(bytes) = crate::assets::read(asset_id) else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("图片不存在或已失效：{asset_id}"),
            ));
        };
        let (w, h, media_type) = match image::load_from_memory(&bytes) {
            Ok(img) => (
                img.width(),
                img.height(),
                image::guess_format(&bytes)
                    .ok()
                    .and_then(media_type_str)
                    .unwrap_or("image/png"),
            ),
            Err(_) => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("图片已损坏：{asset_id}"),
                ));
            }
        };
        content_blocks.push(serde_json::json!({
            "type": "image",
            "asset_id": asset_id,
            "media_type": media_type,
            "w": w,
            "h": h,
        }));
    }
    // 纯图消息不带空 text 块：空的 text 会让部分 provider 报参数错误。
    if !body.message.is_empty() {
        content_blocks.push(serde_json::json!({ "type": "text", "text": body.message }));
    }

    let saved = MessageRepository::create(
        &state.sea_db,
        session_id,
        "user",
        &content_blocks,
        None,
        None,
        None,
    )
    .await
    .map_err(sea_internal)?;

    // 首次对话设置标题
    if let Ok(Some(s)) = SessionRepository::find_by_id(&state.sea_db, session_id).await {
        if s.title.is_empty() {
            // 纯图消息没有文字可用，退化成「图片」——空标题会让会话列表
            // 出现一条什么都没有的条目。
            let title: String = if body.message.is_empty() {
                match body.image_asset_ids.len() {
                    1 => "图片".to_string(),
                    n => format!("{n} 张图片"),
                }
            } else {
                body.message.chars().take(50).collect()
            };
            let _ = SessionRepository::update_title(&state.sea_db, session_id, &title).await;
        }
    }

    // 用户消息**不经过流程**：`user_talk` 期间的自由对话跟流程无关，流程只等
    // 「点下游卡片」那一下（见 `UserTalkExecutor`）。这里统一返回 flow:false，
    // 前端照常开 `/api/chat/stream` 跑这一轮。
    Ok(Json(serde_json::json!({
        "session_id": session_id.to_string(),
        "message_id": saved.id.to_string(),
        "flow": false,
    })))
}

/// 把 SeaORM 错误转成 500 响应
pub(crate) fn sea_internal(e: sea_orm::DbErr) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// 图片格式 → MIME。落库时记下来，`convert_messages` 直接拿它填 `media_type`。
fn media_type_str(f: image::ImageFormat) -> Option<&'static str> {
    match f {
        image::ImageFormat::Png => Some("image/png"),
        image::ImageFormat::Jpeg => Some("image/jpeg"),
        image::ImageFormat::Gif => Some("image/gif"),
        image::ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

/// GET /api/chat/stream — Streaming chat via SSE
///
/// 只负责「跑」：会话和用户消息都由 `POST /api/chat/message` 备好。
/// query 里只允许出现短参数（id、开关），消息本体必须走 body。
pub(crate) async fn chat_stream(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ChatQuery>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, (StatusCode, String)> {
    // session_id 必填。以前缺省时会静默新建一个空会话再跑 —— 但既然消息已经
    // 由 POST 落库，这里再建会话就只会得到一个没人说过的空会话。
    let Some(sid) = query.session_id.as_deref() else {
        return Err((StatusCode::BAD_REQUEST, "missing session_id".to_string()));
    };
    let session_id = Uuid::parse_str(sid)
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid session_id".to_string()))?;

    // ── 单会话单 run ──
    //
    // 已有对话在跑就**订阅它**，不再起第二个 loop。这顺带修掉了「刷新页面会另起一个
    // loop」那个老问题：刷新时 run 还活着，以前是重跑一遍，现在是接上去。
    //
    // 订阅只跟增量（`last_seq` = 当前 seq）：前端此刻已经把 DB 里的消息 load 出来了，
    // 从 0 重放会画出重复气泡。真·补发要等前端按会话归约之后（见 plan 的第 3 步）。
    // ── 起一轮 ──
    // 消息已由 `POST /api/chat/message` 落库，这里不重复落。事件走 WS。
    // 与原先「已有 run 就订阅」对齐：start_turn 不排队时，冲突返回 Err("run-conflict")。
    let app_state = Arc::clone(&state);
    match crate::agent::start_turn(
        &app_state,
        session_id,
        crate::agent::TurnRequest {
            sop_name: None,
            thinking: query.thinking_enabled,
            model_id: query.model_id.clone(),
            trust_level: query.trust_level,
            max_iterations: None,
            // 用户手打的消息：不来自任何流程节点，也不打 keep。
            step_id: None,
            keep_turn: false,
            wait_for_idle: false,
        },
    )
    .await
    {
        Ok(_handle) => {}
        Err(e) if e == "run-conflict" => {
            return match state.runs.get(&session_id) {
                Some(_) => Ok(empty_sse()),
                None => Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "上一轮刚结束，请重试".to_string(),
                )),
            };
        }
        Err(e) => {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, e));
        }
    }

    Ok(empty_sse())
}

/// 一条立刻结束的 SSE 流。
///
/// 事件已经改走 ws 了，这个接口现在只剩「把 run 启动起来」的作用。但返回类型
/// 必须还是 `Sse<…>`（前端 `startRun` 不读响应体，只要请求到达），所以给一条
/// 空流而不是干脆不返回。
fn empty_sse() -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    let (_events_tx, events) = mpsc::channel::<(u64, SseEvent)>(1);
    let (_status_tx, status) = mpsc::channel::<SseEvent>(1);
    sse_response(events, status)
}

/// 事件名。前端按这个名字 `addEventListener`，改一个字都是破坏性变更。
fn event_name(event: &SseEvent) -> &'static str {
    match event {
        SseEvent::Session { .. } => "session",
        SseEvent::MessageStart { .. } => "message_start",
        SseEvent::Thinking { .. } => "thinking",
        SseEvent::TextDelta { .. } => "text_delta",
        SseEvent::ToolCall { .. } => "tool_call",
        SseEvent::ToolResult { .. } => "tool_result",
        SseEvent::ToolApprovalRequired { .. } => "tool_approval_required",
        SseEvent::PluginStatus { .. } => "plugin_status",
        SseEvent::Truncated { .. } => "truncated",
        SseEvent::Usage { .. } => "usage",
        SseEvent::Done => "done",
        SseEvent::Error { .. } => "error",
    }
}

/// 两路来源合成一条 SSE：run 事件（带 `seq`）+ 插件状态（连接级的，不属于任何 run）。
///
/// `seq` 写进 SSE 的 `id:` 字段 —— `EventSource` 重连时会自动带 `Last-Event-ID`，
/// 这是「刷新不丢」在传输层唯一的抓手。插件状态没有 seq，`id` 留空。
pub(crate) fn sse_response(
    events: mpsc::Receiver<(u64, SseEvent)>,
    status: mpsc::Receiver<SseEvent>,
) -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    use futures::stream::{select, StreamExt as _};

    let from_run = ReceiverStream::new(events).map(|(seq, event)| (Some(seq), event));
    let from_status = ReceiverStream::new(status).map(|event| (None, event));

    let stream = select(from_run, from_status).map(|(seq, event)| {
        let mut out = Event::default().event(event_name(&event));
        if let Some(seq) = seq {
            out = out.id(seq.to_string());
        }
        Ok(out.data(serde_json::to_string(&event).unwrap_or_default()))
    });

    Sse::new(stream).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}
