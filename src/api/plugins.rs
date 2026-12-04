use crate::plugins::connection::{outbound_channel, Outgoing, PluginConnection};
use crate::plugins::probe;
use crate::plugins::protocol as proto;
use crate::repositories;
use crate::AppState;
use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::StatusCode,
    Json,
};
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;

// ── 插件接入（WebSocket） ─────────────────────────────────────────────────
//
// v1 的接入方式是两个 HTTP 端点：插件 `POST /api/plugins/register` 报备，
// 系统再回调 `POST {base_url}/invoke` 执行。v2 换成一条长连接
// （`GET /api/plugin-ws`）：同一个 socket 上双向走消息，插件不必是可被访问的服务。
//
// 下面这一节只负责 **socket 的收发与分派**；「谁在线」「工具怎么注册」都在
// `plugins::manager`，协议类型在 `plugins::protocol`。

/// 定长比较，避免通过响应时间逐字节试探令牌
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `GET /api/plugin-ws` 的查询参数。
#[derive(Deserialize)]
pub(crate) struct PluginWsQuery {
    /// 令牌的**兜底**通道。
    ///
    /// 浏览器不能给 WebSocket 握手设置自定义请求头（这是平台硬限制，不是选择），
    /// 所以前端 SDK 只能把令牌放在 query 里；后端插件应当用 `Authorization`。
    /// 代价是它可能出现在代理/服务端日志里 —— 因此本文件的握手日志刻意不打印 query。
    token: Option<String>,
}

/// 校验插件接入的令牌：优先 `Authorization: Bearer`，回退 `?token=`。
///
/// 这是全项目唯一一处鉴权，也是 v2 里**唯一**一处 —— v1 需要它两次（注册一次、
/// 回调一次），现在一条连接握手一次就够。
pub(crate) fn check_plugin_ws_auth(
    state: &AppState,
    headers: &axum::http::HeaderMap,
    query: &PluginWsQuery,
) -> Result<(), (axum::http::StatusCode, String)> {
    let Some(expected) = state.plugin_register_token.as_deref() else {
        return Err((
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "服务端未配置 PLUGIN_REGISTER_TOKEN，插件接入已禁用".to_string(),
        ));
    };
    let provided = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .or(query.token.as_deref())
        .map(str::trim)
        .unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        return Err((
            axum::http::StatusCode::UNAUTHORIZED,
            "无效的令牌".to_string(),
        ));
    }
    Ok(())
}

/// GET /api/plugin-ws — 插件接入的**唯一**入口
pub(crate) async fn plugin_ws(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PluginWsQuery>,
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<axum::response::Response, (axum::http::StatusCode, String)> {
    check_plugin_ws_auth(&state, &headers, &query)?;
    Ok(ws.on_upgrade(move |socket| plugin_socket(state, socket)))
}

/// 一帧处理完后该怎么办。
pub(crate) enum Control {
    Continue,
    /// 发关闭帧并结束连接。`code` 用 `proto::close_code` 里的值。
    Close {
        code: u16,
        reason: String,
    },
}

/// 一条插件连接的完整生命周期：`hello` → 若干 `register` / 通知 → 断开。
///
/// socket 由这个函数独占。拆成 sink/stream 两半是因为 `select!` 的两个分支要
/// 同时用到收发两侧；`PluginConnection` 只是这条连接的下行队列出口，真正发帧的是这里。
pub(crate) async fn plugin_socket(state: Arc<AppState>, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (out_tx, mut out_rx) = outbound_channel();

    // `hello` 之前为 None
    let mut conn: Option<Arc<PluginConnection>> = None;

    loop {
        tokio::select! {
            // 系统 → 插件
            outgoing = out_rx.recv() => match outgoing {
                Some(Outgoing::Request { id, method, params }) => {
                    let frame = proto::SystemRequest { id: &id, method, params };
                    let text = match serde_json::to_string(&frame) {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("⚠️ 序列化下行请求失败: {e}");
                            continue;
                        }
                    };
                    if let Err(e) = sink.send(Message::Text(text.into())).await {
                        eprintln!("⚠️ 向插件发送消息失败: {e}");
                        break;
                    }
                }
                Some(Outgoing::Close { code, reason }) => {
                    let _ = sink
                        .send(Message::Close(Some(CloseFrame { code, reason: reason.into() })))
                        .await;
                    break;
                }
                // 所有发送端都没了 = 这条连接已被从注册表摘掉
                None => break,
            },

            // 插件 → 系统
            frame = stream.next() => match frame {
                Some(Ok(Message::Text(text))) => {
                    match handle_frame(&state, &mut sink, &out_tx, &mut conn, text.as_str()).await {
                        Control::Continue => {}
                        Control::Close { code, reason } => {
                            let _ = sink
                                .send(Message::Close(Some(CloseFrame { code, reason: reason.into() })))
                                .await;
                            break;
                        }
                    }
                }
                // 协议是纯文本；二进制帧没有定义用途
                Some(Ok(Message::Binary(_))) => {}
                Some(Ok(Message::Ping(payload))) => {
                    let _ = sink.send(Message::Pong(payload)).await;
                }
                Some(Ok(Message::Pong(_))) => {}
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(e)) => {
                    eprintln!("⚠️ 插件连接读取失败: {e}");
                    break;
                }
            },
        }
    }

    // 收尾。被顶替过的连接在这里什么也不会做（见 `PluginManager::detach`）
    if let Some(conn) = conn {
        state.plugins.detach(&conn).await;
    }
}

/// 分派一条插件发来的消息。
pub(crate) async fn handle_frame(
    state: &Arc<AppState>,
    sink: &mut futures::stream::SplitSink<WebSocket, Message>,
    out_tx: &mpsc::Sender<Outgoing>,
    conn: &mut Option<Arc<PluginConnection>>,
    text: &str,
) -> Control {
    if text.len() > proto::MAX_MESSAGE_BYTES {
        return Control::Close {
            code: proto::close_code::PROTOCOL_ERROR,
            reason: format!("消息超过 {} 字节上限", proto::MAX_MESSAGE_BYTES),
        };
    }

    let call = match serde_json::from_str::<proto::Frame>(text) {
        // 插件对我们下行请求的回应。此刻 `conn` 必定是 Some（只有 hello 之后
        // 系统才会发下行请求），拿不到就只可能是已经断开，丢弃即可。
        Ok(proto::Frame::Response(f)) => {
            if let Some(c) = conn.as_ref() {
                c.resolve_response(&f.id, f.result);
            }
            return Control::Continue;
        }
        Ok(proto::Frame::Failure(f)) => {
            if let Some(c) = conn.as_ref() {
                c.resolve_failure(&f.id, f.error);
            }
            return Control::Continue;
        }
        Ok(proto::Frame::Call(call)) => call,
        Err(e) => {
            return Control::Close {
                code: proto::close_code::PROTOCOL_ERROR,
                reason: format!("无法解析的消息帧: {e}"),
            };
        }
    };

    if call.method == proto::method::HELLO {
        return handle_hello(state, sink, out_tx, conn, call).await;
    }

    // 除 hello 外的一切都要求先握手
    let Some(connection) = conn.clone() else {
        if let Some(id) = &call.id {
            send_failure(
                sink,
                id,
                proto::ProtocolErrorCode::NotHelloed,
                "首条消息必须是 hello",
            )
            .await;
        }
        return Control::Close {
            code: proto::close_code::PROTOCOL_ERROR,
            reason: "尚未 hello".to_string(),
        };
    };

    match call.method.as_str() {
        proto::method::REGISTER => {
            match serde_json::from_value::<proto::RegisterParams>(call.params) {
                Ok(params) => match state.plugins.register(&connection, params).await {
                    Ok(result) => {
                        if let Some(id) = &call.id {
                            send_result(sink, id, &result).await;
                        }
                    }
                    Err(e) => {
                        if let Some(id) = &call.id {
                            send_failure(sink, id, proto::ProtocolErrorCode::Internal, e).await;
                        }
                    }
                },
                Err(e) => {
                    if let Some(id) = &call.id {
                        send_failure(
                            sink,
                            id,
                            proto::ProtocolErrorCode::InvalidParams,
                            format!("register 参数不合法: {e}"),
                        )
                        .await;
                    }
                }
            }
        }

        // 通知，无 id，不回响应
        proto::method::STATE_UPDATE => {
            match serde_json::from_value::<proto::StateUpdateParams>(call.params) {
                Ok(params) => connection.merge_snapshot(params.values),
                Err(e) => eprintln!(
                    "⚠️ 插件 `{}` 的 state.update 不合法: {e}",
                    connection.plugin_id()
                ),
            }
        }

        proto::method::INSTANCE_UPDATE => {
            match serde_json::from_value::<proto::InstanceUpdateParams>(call.params) {
                Ok(params) => state.plugins.rename(&connection, params.label),
                Err(e) => eprintln!(
                    "⚠️ 插件 `{}` 的 instance.update 不合法: {e}",
                    connection.plugin_id()
                ),
            }
        }

        proto::method::BYE => {
            if let Some(id) = &call.id {
                send_result(sink, id, &serde_json::json!({ "ok": true })).await;
            }
            return Control::Close {
                code: proto::close_code::NORMAL,
                reason: "插件主动下线".to_string(),
            };
        }

        // 不认识的方法：回一个错误但**不断开**。插件可能用了更新的协议版本，
        // 为一个未知通知掐掉整条连接不合理。
        other => {
            eprintln!(
                "⚠️ 插件 `{}` 发来了未知方法 `{other}`",
                connection.plugin_id()
            );
            if let Some(id) = &call.id {
                send_failure(
                    sink,
                    id,
                    proto::ProtocolErrorCode::UnknownMethod,
                    format!("本系统不支持方法 `{other}`"),
                )
                .await;
            }
        }
    }

    Control::Continue
}

/// `hello` 的处理。必须恰好一次，且必须是首条消息。
pub(crate) async fn handle_hello(
    state: &Arc<AppState>,
    sink: &mut futures::stream::SplitSink<WebSocket, Message>,
    out_tx: &mpsc::Sender<Outgoing>,
    conn: &mut Option<Arc<PluginConnection>>,
    call: proto::Incoming,
) -> Control {
    if conn.is_some() {
        if let Some(id) = &call.id {
            send_failure(
                sink,
                id,
                proto::ProtocolErrorCode::InvalidParams,
                "已经 hello 过了",
            )
            .await;
        }
        return Control::Close {
            code: proto::close_code::PROTOCOL_ERROR,
            reason: "重复 hello".to_string(),
        };
    }

    let params = match serde_json::from_value::<proto::HelloParams>(call.params) {
        Ok(p) => p,
        Err(e) => {
            let message = format!("hello 参数不合法: {e}");
            if let Some(id) = &call.id {
                send_failure(
                    sink,
                    id,
                    proto::ProtocolErrorCode::InvalidParams,
                    message.clone(),
                )
                .await;
            }
            return Control::Close {
                code: proto::close_code::PROTOCOL_ERROR,
                reason: message,
            };
        }
    };

    // 身份非法时不接受这条连接：让它带着明确的 code 失败，而不是连上但永远不可用
    match state.plugins.attach(&params, out_tx.clone()) {
        Ok(attached) => {
            if let Some(id) = &call.id {
                send_result(
                    sink,
                    id,
                    &proto::HelloResult {
                        ok: true,
                        plugin_id: params.plugin_id.clone(),
                        instance_id: params.instance_id.clone(),
                    },
                )
                .await;
            }
            *conn = Some(attached.connection);
            Control::Continue
        }
        Err((code, message)) => {
            if let Some(id) = &call.id {
                send_failure(sink, id, code, message.clone()).await;
            }
            Control::Close {
                code: proto::close_code::PROTOCOL_ERROR,
                reason: message,
            }
        }
    }
}

pub(crate) async fn send_result(
    sink: &mut futures::stream::SplitSink<WebSocket, Message>,
    id: &str,
    result: &impl Serialize,
) {
    let frame = proto::Success {
        id: id.to_string(),
        result: serde_json::to_value(result).unwrap_or(Value::Null),
    };
    send_json(sink, &frame).await;
}

pub(crate) async fn send_failure(
    sink: &mut futures::stream::SplitSink<WebSocket, Message>,
    id: &str,
    code: proto::ProtocolErrorCode,
    message: impl Into<String>,
) {
    let frame = proto::Failure {
        id: id.to_string(),
        error: proto::ProtocolError::new(code, message),
    };
    send_json(sink, &frame).await;
}

pub(crate) async fn send_json(
    sink: &mut futures::stream::SplitSink<WebSocket, Message>,
    frame: &impl Serialize,
) {
    match serde_json::to_string(frame) {
        Ok(text) => {
            if let Err(e) = sink.send(Message::Text(text.into())).await {
                eprintln!("⚠️ 向插件发送消息失败: {e}");
            }
        }
        Err(e) => eprintln!("⚠️ 序列化响应失败: {e}"),
    }
}

/// GET /api/plugins — 插件列表，**以连接为视角**。
///
/// 在线插件的信息来自活连接（含实例列表与状态快照）；从未在线的插件由
/// `plugins` 表里上次见到的清单兜底展示，因此离线插件也看得到它提供过什么。
///
/// 带上 `session_id` 时，响应里额外回一份该会话的实例绑定（`bindings`）。面板本来
/// 就在轮询这个端点，绑定顺路带回来，就不用再开一条通道去同步了 —— 后端可能在
/// **用户没操作时**自己改绑定（`BindingTable::resolve` 规则 3：只剩一个在线实例就
/// 自动绑上它并写表），前端只靠打开时拷的那份快照会显示成过期值。
///
/// # 为什么是查询参数而不是路径
///
/// 「看插件列表」和「顺便看本会话绑了什么」是**同一个视图**的两种详略程度，
/// 没有会话（比如刚打开页面还没选）也该能拉到纯净的插件列表。做成可选参数，
/// 无会话时退化成原来的行为，调用方不必分支。
#[derive(Debug, Deserialize)]
pub(crate) struct PluginQuery {
    #[serde(default)]
    session_id: Option<String>,
}

pub(crate) async fn list_plugins(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PluginQuery>,
) -> Result<Json<Value>, String> {
    let rows = repositories::plugin::PluginRepository::list_all(&state.sea_db)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let online = state.plugins.table().all();

    // 并集：在线见过的 ∪ 库里记过的。
    //
    // `online` 是**按连接**来的（一个实例一条），所以同一个插件有 N 个实例就会
    // 在这份列表里出现 N 次 —— 必须先按 `plugin_id` 去重，否则每个实例都会长出一张
    // 一模一样的卡片（它们又共用同一份 `instances`，于是三张卡的实例下拉是同一个，
    // 改一张三张一起变）。
    let mut ids: Vec<String> = Vec::new();
    for c in &online {
        let pid = c.plugin_id().to_string();
        if !ids.contains(&pid) {
            ids.push(pid);
        }
    }
    for row in &rows {
        if !ids.iter().any(|id| id == &row.plugin_id) {
            ids.push(row.plugin_id.clone());
        }
    }
    // 在线的排前面。用户打开面板是为了「现在我手上的实例能干什么」，
    // 离线插件堆在最上面只会挡路 —— 把它们沉到后面，更符合使用顺序。
    //
    // 用 `online`（按连接的那份）判在线，别去查 DB 的 `last_seen_at`：
    // 「在线」的准确定义是「至少有一条活连接」，那是运行时事实，DB 不知道。
    // 同一组内保持字母序，顺序才是稳定的（否则每次请求都可能换位置）。
    ids.sort_by_key(|id| (!online.iter().any(|c| c.plugin_id() == id), id.clone()));

    let plugins: Vec<Value> = ids
        .iter()
        .map(|plugin_id| {
            let row = rows.iter().find(|r| &r.plugin_id == plugin_id);
            let manifest = state
                .plugins
                .manifest(plugin_id)
                .or_else(|| row.and_then(|r| serde_json::from_value(r.manifest.clone()).ok()));
            let manifest = manifest.unwrap_or_default();

            let instances: Vec<Value> = online
                .iter()
                .filter(|c| c.plugin_id() == plugin_id)
                .map(|c| {
                    let keys: Vec<String> = manifest.states.iter().map(|s| s.key.clone()).collect();
                    serde_json::json!({
                        "instance_id": c.instance_id(),
                        "label": c.label(),
                        // 插件推来的快照（`state.update`），面板可以直接显示。
                        // 它是兜底值，不是权威值 —— 权威值在插件那边，要用
                        // `state.get` 现取。
                        "state_values": c.snapshot_of(&keys),
                    })
                })
                .collect();

            serde_json::json!({
                "plugin_id": plugin_id,
                "version": row.map(|r| r.version.clone()).unwrap_or_default(),
                "protocol_version": row.map(|r| r.protocol_version.clone()).unwrap_or_default(),
                // 「在线」= 至少有一个实例连着。这是运行时事实，不来自 DB
                "online": !instances.is_empty(),
                "instances": instances,
                "tools": manifest.tools.iter().map(|t| &t.name).collect::<Vec<_>>(),
                "states": manifest.states,
                "tool_count": manifest.tools.len(),
                "last_seen_at": row.and_then(|r| r.last_seen_at),
            })
        })
        .collect();

    // 绑定只在带了 session_id 时回。它是**会话级**的运行时事实，没有会话就没有
    // 可回的东西 —— 回 `{}` 会让前端误以为「这个会话一条绑定都没有」。
    let bindings = query
        .session_id
        .as_deref()
        .map(|sid| state.plugins.bindings().bindings_of(sid))
        .unwrap_or_default();

    Ok(Json(serde_json::json!({
        "plugins": plugins,
        "bindings": bindings,
    })))
}

/// DELETE /api/plugins/{plugin_id} — 清理一个已离线插件的缓存记录。
///
/// 这不是「注销插件」：插件是否在线由连接决定，删一条缓存记录不会让任何东西下线。
/// 它只是给运维一个清理入口，免得 `plugins` 表只增不减。
pub(crate) async fn forget_plugin(
    State(state): State<Arc<AppState>>,
    Path(plugin_id): Path<String>,
) -> Result<Json<Value>, (axum::http::StatusCode, String)> {
    let deleted = state
        .plugins
        .forget(&plugin_id)
        .await
        .map_err(|e| (axum::http::StatusCode::CONFLICT, e))?;
    Ok(Json(
        serde_json::json!({ "ok": deleted, "plugin_id": plugin_id }),
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct StateProbeBody {
    /// 要取哪些状态（**局部名**）。省略或为空 = 取该插件声明的全部状态。
    #[serde(default)]
    keys: Vec<String>,
    /// 目标实例。缺省时若该插件只有一个实例在线就用它 —— 面板在还没选过实例时
    /// 也该能取值。
    #[serde(default)]
    instance_id: Option<String>,
}

/// POST /api/plugins/{plugin_id}/state-probe — 面板上的「现在取一次」。
///
/// 这是**读**操作，所以**不需要会话**：面板可能正在显示用户刚在下拉框里选中、
/// 还没保存的实例。因此它按 `(plugin_id, instance_id)` 直接查连接表，**不走**
/// `BindingTable`（绑定是会话级的，这里根本没有会话）。
///
/// 取值规则与每轮注入**共用** [`plugins::probe::resolve_keys`] —— 面板的全部意义
/// 就是「让你看到模型看到的东西」，两边各写一套迟早会分叉。
///
/// 超时也跟注入一致（500ms，见 [`proto::DEFAULT_STATE_GET_TIMEOUT_MS`]）。
/// 探测若比注入宽松，面板就会谎报「模型能看见」；一个稳定 600ms 才应答的插件
/// 在两处都显示「不可用」，才是诚实的信号。
pub(crate) async fn probe_plugin_states(
    State(state): State<Arc<AppState>>,
    Path(plugin_id): Path<String>,
    Json(body): Json<StateProbeBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let manifest = state.plugins.manifest(&plugin_id);
    let table = state.plugins.table();

    // 要问哪些 key：显式给的（过滤掉没声明过的）或该插件的全部声明。
    let declared: Vec<String> = manifest
        .as_ref()
        .map(|m| m.states.iter().map(|s| s.key.clone()).collect())
        .unwrap_or_default();
    let (keys, unknown_keys): (Vec<String>, Vec<String>) = if body.keys.is_empty() {
        (declared.clone(), Vec::new())
    } else {
        body.keys
            .iter()
            .cloned()
            .partition(|k| declared.contains(k))
    };

    // 目标实例：显式指定的优先，否则「只有一个在线实例」时用它。
    let conn = match &body.instance_id {
        Some(id) => table.get(&plugin_id, id),
        None => {
            let instances = table.instances_of(&plugin_id);
            match instances.len() {
                1 => instances.into_iter().next(),
                _ => None,
            }
        }
    };

    let Some(conn) = conn else {
        // 从没听过这个插件（进程起来之后它就没连过）—— 那是调用方拿错了 id，
        // 不是一种要渲染的状态。
        if manifest.is_none() {
            return Err((
                StatusCode::NOT_FOUND,
                format!("未知插件 `{plugin_id}`（当前既没有实例在线，也没有它的清单缓存）"),
            ));
        }

        // 插件认识、实例不在线。**200 而不是 4xx**：这是查看一个陈旧面板时的正常
        // 情况（用户打开面板之后那个标签页才关掉），4xx 会逼前端特判、还丢掉
        // 「插件没了」这条正要显示的信息。
        //
        // 注意这里**没有快照可退**：快照挂在连接上，而连接已经从表里移除了。
        // 面板只能留着上次显示的值并标「已离线」。
        let instance_id = body.instance_id.clone().unwrap_or_default();
        let mut res = probe::KeyResolution::default();
        res.missing = keys.clone();
        res.missing.sort_unstable();
        return Ok(Json(serde_json::json!({
            "ok": false,
            "online": false,
            "plugin_id": plugin_id,
            "instance_id": instance_id,
            "values": res.values,
            "live_keys": res.live_keys,
            "snapshot_keys": res.snapshot_keys,
            "missing": res.missing,
            "truncated": res.truncated,
            "omitted": Vec::<String>::new(),
            "unknown_keys": unknown_keys,
            "error": format!("实例 `{instance_id}` 已离线"),
        })));
    };

    // 实时值。`ok:false` 与 Err 都当作「这次没拿到」，区别只在提示里保留原因。
    let (live, failure): (HashMap<String, Value>, Option<String>) =
        match conn.state_get(keys.clone()).await {
            Ok(r) if r.ok => (r.values, None),
            Ok(r) => (
                HashMap::new(),
                Some(
                    r.error
                        .map(|e| {
                            if e.code.is_empty() {
                                e.message
                            } else {
                                format!("[{}] {}", e.code, e.message)
                            }
                        })
                        .unwrap_or_else(|| "插件未说明原因".to_string()),
                ),
            ),
            Err(e) => (HashMap::new(), Some(e)),
        };

    let snapshot = conn.snapshot_of(&keys);
    let mut res = probe::resolve_keys(live, snapshot, &keys);
    let omitted = probe::apply_total_cap(&mut res, proto::MAX_STATE_TOTAL_BYTES);

    Ok(Json(serde_json::json!({
        "ok": failure.is_none(),
        "online": true,
        "plugin_id": plugin_id,
        "instance_id": conn.instance_id(),
        // 原始 JSON —— 面板要拿它喂 `window.__AGENT_DATA` 渲染 view_html
        "values": res.values,
        "live_keys": res.live_keys,
        "snapshot_keys": res.snapshot_keys,
        "missing": res.missing,
        "truncated": res.truncated,
        "omitted": omitted,
        "unknown_keys": unknown_keys,
        "error": failure,
    })))
}
