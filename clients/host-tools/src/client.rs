//! WebSocket 连接：握手、注册、处理下行调用、断线重连。
//!
//! 这是客户端**唯一**的对外通道。它不是一个 HTTP 服务 —— 它只连出去，不监听
//! 任何端口，所以放在 NAT 后面、容器里，或者用户的笔记本上都能用。
//!
//! # 三个任务
//!
//! 连接建立后拆成三条并发的线：
//!
//! ```text
//!   sink  ← 写任务        ← mpsc 通道 ← 下面两条往里丢帧
//!   stream → 读任务       → 分派：method 帧 = 服务端请求（可能很慢，spawn 出去）
//!                                id 帧     = 我方请求的应答（按 id 交给等待者）
//!   握手（本函数）          → hello / register，各等一个应答
//! ```
//!
//! 读任务必须在握手**之前**就跑起来。握手要等 `hello` 的应答，而应答只能由读任务
//! 从流里取出来 —— 先握手后起读任务的话，两边都在等对方，直接死锁。
//! 「一条很慢的 invoke 不该挡住 state.get」也靠它：请求在处理任务里跑，
//! 读任务只负责收帧和分派。
//!
//! # 为什么不用现成的 SDK
//!
//! JS / Python 两个 SDK 是为了让**插件作者**少写连接代码。这个客户端是同一个
//! 系统里的一端，它和 hub 共用 `plugin-protocol` crate 里的类型定义 ——
//! 再套一层 SDK 只会多一层翻译。协议本身很简单，这里是它的第三个实现，
//! 但**类型只有一份**。

use crate::tools::{Env, LocalTool, ToolCtx, ToolError};
use futures::{SinkExt, StreamExt};
use plugin_protocol::{method, InvokeParams};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_tungstenite::tungstenite::Message;

/// 工具全挂在这一个 `plugin_id` 下，但它同时占用 `fs` 和 `web` 两个命名空间。
///
/// 这正是协议里把 `plugin_id` 与 `namespace` 分开的原因：连接、会话绑定、状态
/// 快照全都按前者索引，而工具名用后者。
pub const PLUGIN_ID: &str = "host";

/// 握手应答的等待上限。超过就当服务端不对路。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct Config {
    /// WS 地址，**不含**令牌（如 `ws://127.0.0.1:3000/api/plugin-ws`）。
    ///
    /// 令牌走 `Authorization` 头而不是 `?token=` 查询串：客户端是后端进程，
    /// 能设自定义头（浏览器不能，那才是 SDK 走 query 的原因）。查询串会进
    /// 代理和服务端的访问日志，而令牌一进日志就等于泄漏。
    pub url: String,
    /// 与服务端 `PLUGIN_REGISTER_TOKEN` 一致的令牌。`None` = 不带凭据
    /// （服务端没配令牌时才连得上）。
    pub token: Option<String>,
    pub instance_id: String,
    /// 展示名，面板上用它区分同一台机器上开的两个客户端。
    pub label: String,
}

/// 一次会话是怎么结束的。决定要不要重连、重连时要不要换 `instance_id`。
#[derive(Debug)]
pub enum SessionEnd {
    /// 服务端关闭 / 网络断了。换同一个 `instance_id` 重连。
    Disconnected(String),
    /// 被同身份的更新连接顶替（4409）。
    ///
    /// **必须换一个 `instance_id` 再连**，否则会和新连接无限互顶 ——
    /// 两个客户端进程共用一份状态目录时会走到这里。
    Replaced,
    /// 用户按了 Ctrl-C。发过 `bye` 了，不要再重连。
    Shutdown,
    /// 鉴权失败 / 协议版本不符 / 配置错误。重连没有意义，直接退出。
    Fatal(String),
}

/// 幂等的递增请求号。协议只要求「在该方向内唯一」，两端各自计数即可。
static REQ: AtomicU64 = AtomicU64::new(0);

fn next_id() -> String {
    format!("c-{}", REQ.fetch_add(1, Ordering::Relaxed))
}

/// 一次连接里各处共用的东西。
struct Shared {
    tx: mpsc::UnboundedSender<Value>,
    /// 我方发出的请求（hello / register）的等待者。
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    env: Arc<Env>,
    tools: Arc<Vec<Arc<dyn LocalTool>>>,
}

impl Shared {
    fn send(&self, v: Value) {
        // 写任务没了说明连接已经废了；后续的读循环会自己发现并返回。
        let _ = self.tx.send(v);
    }

    /// 发一个请求并等它的应答。
    async fn request(&self, method: &str, params: Value) -> Result<Value, SessionEnd> {
        let id = next_id();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);
        self.send(json!({ "id": id, "method": method, "params": params }));

        match tokio::time::timeout(HANDSHAKE_TIMEOUT, rx).await {
            Ok(Ok(v)) => Ok(v),
            // 通道被丢 = 连接在读任务那边断了
            Ok(Err(_)) => Err(SessionEnd::Disconnected("等待应答时连接断开".into())),
            Err(_) => Err(SessionEnd::Disconnected(format!(
                "`{method}` 在 {} 秒内没有应答",
                HANDSHAKE_TIMEOUT.as_secs()
            ))),
        }
    }
}

/// 连一次，跑到断开为止。调用方负责重连与退避。
pub async fn run_once(
    cfg: Config,
    env: Arc<Env>,
    tools: Arc<Vec<Arc<dyn LocalTool>>>,
    shutdown: Arc<Notify>,
) -> SessionEnd {
    let ws = match connect(&cfg).await {
        Ok(ws) => ws,
        Err(e) => return classify_connect_error(&e),
    };

    let (mut sink, stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();

    // 写任务：把通道里的帧发出去。处理完一条很慢的 invoke 也不挡住别的回包，
    // 因为慢活儿在别的地方跑，这里只做发送。
    let mut writer = tokio::spawn(async move {
        while let Some(v) = rx.recv().await {
            if sink.send(Message::text(v.to_string())).await.is_err() {
                return;
            }
        }
    });

    let shared = Arc::new(Shared {
        tx,
        pending: Mutex::new(HashMap::new()),
        env,
        tools,
    });

    // 读任务先起来，握手才有应答可等（见文件头）。
    let reader = tokio::spawn(read_loop(stream, shared.clone()));

    let end = match handshake(&shared, &cfg).await {
        Ok(()) => {
            push_state_snapshot(&shared);
            println!(
                "🔌 已连接 · plugin_id={PLUGIN_ID} · instance={} · 工作目录 {}",
                cfg.instance_id,
                shared.env.sandbox.root().display()
            );
            println!("   已注册 {} 个工具：", shared.tools.len());
            for t in shared.tools.iter() {
                println!(
                    "     {}{}",
                    t.meta().full_name(),
                    if t.previews() { "  （有预览）" } else { "" }
                );
            }

            // 握手成功后才等读循环 —— 它结束时整条会话就结束了。
            // 同时听 Ctrl-C：主动 `bye` 能让服务端**立刻**摘掉工具，
            // 而不是等 TCP 超时发现连接没了。
            let mut reader = reader;
            tokio::select! {
                r = &mut reader => {
                    r.unwrap_or_else(|e| SessionEnd::Disconnected(format!("读任务崩溃: {e}")))
                }
                _ = shutdown.notified() => {
                    println!("\n⏹  收到中断信号，正在下线…");
                    shared.send(json!({ "method": method::BYE, "params": {} }));
                    // 先 abort 再 await：等它真的结束，它持有的 `Arc<Shared>`
                    // 才会释放，写任务那边的通道才可能关闭。
                    reader.abort();
                    let _ = reader.await;
                    SessionEnd::Shutdown
                }
            }
        }
        Err(e) => {
            reader.abort();
            e
        }
    };

    // 让写任务把 `bye` 发出去再结束。通道在**所有**发送端都丢掉后才关闭，
    // 所以还得放掉自己这一份（读任务那份已经在上面释放了）。
    // 挂着长命令的处理任务会拖住它，因此加了超时 —— 那种情况下不等了。
    drop(shared);
    let _ = tokio::time::timeout(Duration::from_secs(2), &mut writer).await;
    writer.abort();

    end
}

/// 把连接失败的文案分成「重连有用」和「重连没用」两类。
///
/// 401/403 是令牌不对、503 是服务端根本没开插件接入 —— 这两类重连一万次也是
/// 同样的结果，早点报出真因比无限退避有用得多。
///
/// 按**状态码**判断而不是按错误文案找 `"401"` 子串：文案是 tungstenite 的实现
/// 细节，改个版本就可能对不上，而对不上的后果是「该退出的时候一直在重连」。
fn classify_connect_error(e: &ConnectError) -> SessionEnd {
    use tokio_tungstenite::tungstenite::Error as WsError;

    if let ConnectError::BadToken(m) = e {
        return SessionEnd::Fatal(m.clone());
    }
    let ConnectError::Ws(e) = e else { unreachable!() };

    if let WsError::Http(resp) = e {
        let code = resp.status().as_u16();
        return match code {
            401 | 403 => SessionEnd::Fatal(format!(
                "鉴权失败（HTTP {code}）。检查 --token / PLUGIN_REGISTER_TOKEN 是否与服务端一致。"
            )),
            503 => SessionEnd::Fatal(format!(
                "服务端没有配置 PLUGIN_REGISTER_TOKEN（HTTP {code}），插件接入是关闭的。"
            )),
            404 => SessionEnd::Fatal(format!(
                "地址不对（HTTP 404）。检查 --url 是否指向 /api/plugin-ws。"
            )),
            _ => SessionEnd::Disconnected(format!("服务端拒绝连接: HTTP {code}")),
        };
    }
    SessionEnd::Disconnected(format!("连接失败: {e}"))
}

/// 连接失败的两类原因。分开是因为**处理方式完全不同**：网络问题要重连，
/// 配置问题重连一万次也是同样的结果。
enum ConnectError {
    Ws(tokio_tungstenite::tungstenite::Error),
    BadToken(String),
}

/// 建立连接，令牌放 `Authorization` 头（见 [`Config::url`]）。
async fn connect(
    cfg: &Config,
) -> Result<
    tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    ConnectError,
> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::{header::AUTHORIZATION, HeaderValue};

    let mut req = cfg.url.as_str().into_client_request().map_err(ConnectError::Ws)?;
    if let Some(token) = &cfg.token {
        // 显式校验，**不能依赖 `HeaderValue::from_str`**：按 RFC 7230，头的值允许
        // `obs-text`（0x80–0xFF），所以它接受中文。而服务端那头用 `HeaderValue::to_str()`
        // 读，非可见 ASCII 一律拿不到，结果就是「令牌一字不差却 401」。
        // 这种错最难查 —— 所以在这一端就拦下来，把原因说清楚。
        if !token.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
            return Err(ConnectError::BadToken(
                "令牌含有非法字符：HTTP 头的值只能是可见 ASCII（不能有空格、换行或中文）。"
                    .into(),
            ));
        }
        let value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
            ConnectError::BadToken("令牌无法作为 HTTP 头的值".into())
        })?;
        req.headers_mut().insert(AUTHORIZATION, value);
    }

    let (ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(ConnectError::Ws)?;
    Ok(ws)
}

async fn handshake(shared: &Shared, cfg: &Config) -> Result<(), SessionEnd> {
    let reply = shared
        .request(
            method::HELLO,
            json!({
                "protocol_version": plugin_protocol::PROTOCOL_VERSION,
                "plugin_id": PLUGIN_ID,
                "instance_id": cfg.instance_id,
                "label": cfg.label,
                "version": env!("CARGO_PKG_VERSION"),
            }),
        )
        .await?;

    if let Some(err) = reply.get("error") {
        return Err(SessionEnd::Fatal(format!(
            "hello 被拒 [{}/{}]：{}\n\
             提示：plugin_id 须匹配 ^[a-z0-9][a-z0-9-]*$，instance_id 须匹配 \
             ^[a-zA-Z0-9_-]{{1,64}}$，protocol_version 必须等于 {}。",
            err["code"].as_str().unwrap_or("?"),
            err["message"].as_str().unwrap_or("(无说明)"),
            err["message"].as_str().unwrap_or(""),
            plugin_protocol::PROTOCOL_VERSION
        )));
    }

    let reply = shared
        .request(
            method::REGISTER,
            json!({
                "tools": tool_payloads(&shared.tools),
                "states": state_payloads(),
            }),
        )
        .await?;

    if let Some(err) = reply.get("error") {
        return Err(SessionEnd::Fatal(format!(
            "register 被拒 [{}]：{}",
            err["code"].as_str().unwrap_or("?"),
            err["message"].as_str().unwrap_or("(无说明)")
        )));
    }

    // 逐条被拒的条目**必须打出来**。它们不会让整次注册失败，所以「有几个工具
    // 安静地不见了」是这里唯一可能的症状 —— 而那是最难查的一类问题。
    if let Some(rejected) = reply["rejected"].as_array() {
        for r in rejected {
            eprintln!(
                "⚠️  工具 `{}` 注册被拒：{}",
                r["name"].as_str().unwrap_or("?"),
                r["reason"].as_str().unwrap_or("?")
            );
        }
    }
    Ok(())
}

fn tool_payloads(tools: &[Arc<dyn LocalTool>]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            let m = t.meta();
            let mut v = json!({
                "name": m.name,
                "namespace": m.namespace,
                "chinese_name": m.chinese_name,
                "group": m.group,
                "description": m.description,
                "parameters": m.parameters,
            });
            // 只有真的实现了预览才声明。声明了却没实现，hub 会在每张审批卡片上
            // 白等一次 10 秒超时，而卡片上还是什么都没有。
            if t.previews() {
                v["preview"] = json!(true);
            }
            v
        })
        .collect()
}

fn state_payloads() -> Vec<Value> {
    vec![json!({
        "key": "pwd",
        "chinese_name": "工作目录",
        "description": "客户端所在机器上的启动目录。所有文件工具的路径都相对它解析，且不可更改。",
        "schema": { "type": "string" },
        // 这个模板走沙箱 iframe，和工具视图同一条通路，所以也必须自包含。
        "view_html": "<div style=\"font-family:ui-monospace,SFMono-Regular,monospace;word-break:break-all;padding:4px\">{{ value }}</div>",
    })]
}

/// 连接建立后先推一次快照，面板不用等到第一次 `state.get` 才有值。
///
/// 通知帧 = 没有 `id`。推它是可选的（`state.get` 会兜底），但推了体验更好。
fn push_state_snapshot(shared: &Shared) {
    shared.send(json!({
        "method": method::STATE_UPDATE,
        "params": { "values": { "pwd": shared.env.sandbox.root().display().to_string() } }
    }));
}

/// 读循环：收帧 → 分派。
///
/// 两种帧靠**有没有 `method`** 区分，与协议 `Frame` 的判别顺序一致。
async fn read_loop<S>(mut stream: S, shared: Arc<Shared>) -> SessionEnd
where
    S: futures::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(msg) = stream.next().await {
        let msg = match msg {
            Ok(m) => m,
            Err(e) => return SessionEnd::Disconnected(format!("连接出错: {e}")),
        };

        match msg {
            Message::Text(text) => {
                let v: Value = match serde_json::from_str(text.as_str()) {
                    Ok(v) => v,
                    // 一帧解析不了不该拖垮整条连接：协议层错误由服务端负责，
                    // 这里记一笔继续读。
                    Err(e) => {
                        eprintln!("⚠️  收到无法解析的帧（已忽略）: {e}");
                        continue;
                    }
                };
                dispatch(v, &shared);
            }
            Message::Close(frame) => {
                let code = frame.as_ref().map(|f| u16::from(f.code)).unwrap_or(0);
                let reason = frame
                    .as_ref()
                    .map(|f| f.reason.to_string())
                    .unwrap_or_default();
                return match code {
                    // 被同身份的更新连接顶替：必须换 instance_id 才能重连，
                    // 否则两个进程会无限互顶。
                    c if c == plugin_protocol::close_code::REPLACED => {
                        println!("⚠️  本实例已被另一个连接顶替（{c}）：{reason}");
                        SessionEnd::Replaced
                    }
                    c if c == plugin_protocol::close_code::UNAUTHORIZED => {
                        SessionEnd::Fatal(format!("鉴权失败（{c}）：{reason}"))
                    }
                    c if c == plugin_protocol::close_code::PROTOCOL_ERROR => {
                        SessionEnd::Fatal(format!("协议错误（{c}）：{reason}"))
                    }
                    c => SessionEnd::Disconnected(format!("连接关闭（{c}）：{reason}")),
                };
            }
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {
                // tungstenite 自动回 pong，这里不用管
            }
            Message::Binary(_) => {
                eprintln!("⚠️  收到二进制帧（协议只支持文本），已忽略");
            }
        }
    }
    SessionEnd::Disconnected("连接已由服务端关闭".into())
}

fn dispatch(v: Value, shared: &Arc<Shared>) {
    // 有 `method` = 服务端发来的请求或通知
    if let Some(m) = v["method"].as_str() {
        let id = v["id"].as_str().map(|s| s.to_string());
        let params = v["params"].clone();
        let method = m.to_string();
        let shared = shared.clone();

        // 每条请求单独跑：`run_command` 可能跑几十秒，而 `state.get` 每轮都要
        // 及时回答（它挡在整轮对话前面）—— 串行处理会让状态注入跟着一起等。
        tokio::spawn(async move {
            let result = handle_request(&method, params, &shared).await;
            // 通知（无 id）不回响应 —— 回了服务端也没地方配对，只会多一条噪音。
            let Some(id) = id else { return };
            match result {
                Ok(Some(value)) => shared.send(json!({ "id": id, "result": value })),
                // 已经自己回过帧了（业务失败要以 {ok:false} 回，那是一种「成功响应」）
                Ok(None) => {}
                Err(e) => {
                    eprintln!("⚠️  `{method}` 处理失败: {e}");
                    shared.send(json!({
                        "id": id,
                        "error": { "code": "INTERNAL", "message": e.to_string() }
                    }));
                }
            }
        });
        return;
    }

    // 没有 method 但有 id = 我方请求的应答
    if let Some(id) = v["id"].as_str() {
        if let Some(tx) = shared.pending.lock().unwrap().remove(id) {
            let _ = tx.send(v);
        } else {
            // 迟到或重复的应答。丢掉即可 —— 等待方早就超时了。
        }
    }
}

/// 处理一条服务端请求。返回 `Ok(None)` 表示「已经回过帧了」。
async fn handle_request(
    method: &str,
    params: Value,
    shared: &Arc<Shared>,
) -> Result<Option<Value>, String> {
    match method {
        m if m == plugin_protocol::method::INVOKE => {
            let p: InvokeParams =
                serde_json::from_value(params).map_err(|e| format!("invoke 参数不合法: {e}"))?;
            let out = invoke(&shared.env, &shared.tools, p).await;
            Ok(Some(out))
        }
        m if m == plugin_protocol::method::PREVIEW => {
            let p: InvokeParams =
                serde_json::from_value(params).map_err(|e| format!("preview 参数不合法: {e}"))?;
            let out = preview(&shared.env, &shared.tools, p).await;
            Ok(Some(out))
        }
        m if m == plugin_protocol::method::STATE_GET => Ok(Some(state_get(&shared.env))),
        other => Err(format!("不支持的方法 `{other}`")),
    }
}

fn find_tool<'a>(
    tools: &'a [Arc<dyn LocalTool>],
    local_name: &str,
) -> Result<&'a Arc<dyn LocalTool>, String> {
    tools
        .iter()
        .find(|t| t.meta().name == local_name)
        .ok_or_else(|| format!("客户端没有名为 `{local_name}` 的工具"))
}

/// 业务失败要包成 `{ok:false, error:{…}}` 回给 hub —— **不是**协议错误。
///
/// 区别很要紧：`{ok:false}` 会被 hub 原样当成 tool_result 交给模型，模型能读到
/// 原因并换个参数重试；协议错误则被当成故障，模型只会看到一句含糊的「插件出错」。
fn business_failure(e: &ToolError) -> Value {
    json!({
        "ok": false,
        "error": { "code": e.code, "message": e.message }
    })
}

async fn invoke(env: &Env, tools: &[Arc<dyn LocalTool>], p: InvokeParams) -> Value {
    let started = std::time::Instant::now();
    let tool = match find_tool(tools, &p.tool) {
        Ok(t) => t,
        Err(msg) => {
            return json!({
                "ok": false,
                "error": { "code": "UNKNOWN_TOOL", "message": msg }
            })
        }
    };

    let ctx = ToolCtx {
        session_id: p.context.session_id.clone(),
        tool_use_id: p.context.tool_use_id.clone(),
    };

    let outcome = tool.invoke(env, &ctx, p.input.clone()).await;
    let ms = started.elapsed().as_millis();

    // cmd 的界面就是这个：一行调用、一行结果。不是装饰 —— 这是用户确认
    // 「客户端到底在你机器上做了什么」的唯一线索。
    match &outcome {
        Ok(summary) => println!(
            "▶ {}({}) [{}ms] session={} tool_use={}\n  ← {}",
            p.tool,
            one_line(&p.input.to_string(), 160),
            ms,
            short(&p.context.session_id),
            short(&p.context.tool_use_id),
            one_line(summary, 200),
        ),
        Err(e) => println!(
            "▶ {}({}) [{}ms] session={} tool_use={}\n  ✗ [{}] {}",
            p.tool,
            one_line(&p.input.to_string(), 160),
            ms,
            short(&p.context.session_id),
            short(&p.context.tool_use_id),
            e.code,
            one_line(&e.message, 200),
        ),
    }

    match outcome {
        Ok(result) => json!({ "ok": true, "result": result }),
        Err(e) => business_failure(&e),
    }
}

async fn preview(env: &Env, tools: &[Arc<dyn LocalTool>], p: InvokeParams) -> Value {
    let tool = match find_tool(tools, &p.tool) {
        Ok(t) => t,
        Err(_) => {
            // 预览拿不到就是「没有预览」。回 `ok:false` 而不是协议错误，
            // hub 那边会安静地退化 —— 审批绝不能因此卡住。
            return json!({ "ok": false, "error": { "code": "UNKNOWN_TOOL", "message": "没有这个工具" } });
        }
    };

    let ctx = ToolCtx {
        session_id: p.context.session_id.clone(),
        tool_use_id: p.context.tool_use_id.clone(),
    };

    // `Env::preview` 顺带登记暂存 —— 「算变更」和「记住算出来的变更」必须是
    // 同一个动作，分开做迟早会漏（漏了的后果是批准时按当前磁盘重算，静默丢掉
    // 失效检测）。
    match env.preview(tool.as_ref(), &ctx, p.input.clone()).await {
        Ok(Some(pv)) => {
            println!(
                "◷ 预览 {} · {}\n  ← {}",
                p.tool,
                one_line(&p.input.to_string(), 120),
                one_line(&pv.summary(), 200)
            );
            json!({
                "ok": true,
                "result": pv.summary(),
                "render": { "kind": "view", "html": pv.html() }
            })
        }
        Ok(None) => json!({ "ok": false, "error": { "code": "NO_PREVIEW", "message": "这个工具没有预览" } }),
        // 算不出来（参数不匹配、文件不存在…）同样是「没有预览」。
        // 用户在卡片上会看到原始参数，点确认后才会拿到这条错误 —— 见协议文档。
        Err(e) => {
            println!("◷ 预览 {} 算不出来 [{}] {}", p.tool, e.code, one_line(&e.message, 120));
            business_failure(&e)
        }
    }
}

fn state_get(env: &Env) -> Value {
    json!({
        "ok": true,
        "values": { "pwd": env.sandbox.root().display().to_string() }
    })
}

/// 日志里把长字符串截断 —— 一个 `write_file` 的 content 能有几千字符，
/// 原样打出来会把终端刷屏，反而看不到别的调用。
fn one_line(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c == '\n' { '⏎' } else { c }).collect();
    if flat.chars().count() <= max {
        return flat;
    }
    let head: String = flat.chars().take(max).collect();
    format!("{head}…")
}

/// id 只要够区分就行，日志里印全长的 uuid 只是噪音。
fn short(s: &str) -> String {
    s.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::{all, Staging};

    /// 每个用例一个独立目录。共用一个目录的话，并行跑的用例会互相踩 ——
    /// 症状是随机的「文件内容不是我以为的那个」，极难查。
    fn env_and_tools(tag: &str) -> (Arc<Env>, Arc<Vec<Arc<dyn LocalTool>>>) {
        let d = std::env::temp_dir().join(format!("host-tools-cli-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let env = Arc::new(Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        });
        (env, Arc::new(all()))
    }

    fn params(tool: &str, input: Value, tool_use_id: &str) -> InvokeParams {
        InvokeParams {
            tool: tool.into(),
            input,
            context: plugin_protocol::InvokeContext {
                session_id: "sess-1".into(),
                tool_use_id: tool_use_id.into(),
                plugin_id: PLUGIN_ID.into(),
                instance_id: "inst-1".into(),
            },
            timeout_ms: 30_000,
        }
    }

    /// 注册载荷里 `preview: true` 必须**只出现在真的实现了预览的工具上**。
    /// 多声明一个，hub 就会在那种工具的每张审批卡片上白等 10 秒。
    #[test]
    fn preview_flag_is_only_set_where_implemented() {
        let (_e, tools) = env_and_tools("pvflag");
        let payloads = tool_payloads(&tools);
        let with_preview: Vec<&str> = payloads
            .iter()
            .filter(|p| p.get("preview").is_some())
            .map(|p| p["name"].as_str().unwrap())
            .collect();

        assert_eq!(
            with_preview,
            vec!["write_file", "edit_file", "create_file", "delete_file", "split_file", "move_lines", "run_command"],
            "声明预览的工具集合变了 —— 改这里之前先确认对应的 plan 真的实现了"
        );
    }

    /// 注册载荷里每个工具都要带 `namespace` —— 缺了的话 hub 会回落到
    /// `plugin_id`（`host`），工具就变成 `host.read_file` 了。
    #[test]
    fn every_tool_declares_its_namespace() {
        let (_e, tools) = env_and_tools("nsdecl");
        for p in tool_payloads(&tools) {
            let ns = p["namespace"].as_str().unwrap();
            assert!(
                ns == "fs" || ns == "web",
                "命名空间应显式声明为 fs / web，实际是 `{ns}`（回落成 host 会让 \
                 roles.tools 里的白名单全部失配）"
            );
        }
    }

    /// 业务失败回的是 `ok:false`（不是协议错误）—— 模型要能读到原因。
    #[tokio::test]
    async fn business_failure_is_ok_false_with_code_and_message() {
        let (e, tools) = env_and_tools("bizfail");
        let out = invoke(
            &e,
            &tools,
            params("read_file", json!({"path":"../etc/passwd"}), "t1"),
        )
        .await;
        assert_eq!(out["ok"], false);
        assert_eq!(out["error"]["code"], "PATH_DENIED");
        assert!(!out["error"]["message"].as_str().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unknown_tool_is_a_business_failure_not_a_panic() {
        let (e, tools) = env_and_tools("unknown");
        let out = invoke(&e, &tools, params("nope", json!({}), "t1")).await;
        assert_eq!(out["error"]["code"], "UNKNOWN_TOOL");
    }

    /// 预览要带回 `render.html` —— 审批卡片靠它渲染。
    #[tokio::test]
    async fn preview_returns_a_sandboxable_render() {
        let (e, tools) = env_and_tools("pvrender");
        std::fs::write(e.sandbox.root().join("a.txt"), "old\n").unwrap();

        let out = preview(
            &e,
            &tools,
            params("write_file", json!({"path":"a.txt","content":"new\n"}), "t1"),
        )
        .await;
        assert_eq!(out["ok"], true, "{out}");
        assert_eq!(out["render"]["kind"], "view");
        let html = out["render"]["html"].as_str().unwrap();
        assert!(html.contains("<style>"), "必须是自包含的 HTML");
        assert!(out["result"].as_str().unwrap().contains("a.txt"), "result 是摘要");

        // 预览绝不能落盘
        assert_eq!(
            std::fs::read_to_string(e.sandbox.root().join("a.txt")).unwrap(),
            "old\n"
        );
    }

    /// 预览必须**登记暂存** —— 否则批准时走的是「按当前磁盘重算」那条路，
    /// 静默失去失效检测。
    #[tokio::test]
    async fn preview_registers_staging_for_the_later_invoke() {
        let (e, tools) = env_and_tools("staging");
        std::fs::write(e.sandbox.root().join("a.txt"), "original\n").unwrap();

        preview(
            &e,
            &tools,
            params("write_file", json!({"path":"a.txt","content":"mine\n"}), "t1"),
        )
        .await;
        assert_eq!(e.staging.len(), 1, "预览应当留下一条暂存");

        // 预览之后文件被别人改了 → 批准必须被拒
        std::fs::write(e.sandbox.root().join("a.txt"), "someone else\n").unwrap();
        let out = invoke(
            &e,
            &tools,
            params("write_file", json!({"path":"a.txt","content":"mine\n"}), "t1"),
        )
        .await;
        assert_eq!(out["error"]["code"], "STALE_PREVIEW", "{out}");
        assert_eq!(
            std::fs::read_to_string(e.sandbox.root().join("a.txt")).unwrap(),
            "someone else\n",
            "被拒之后磁盘必须原封不动"
        );
    }

    /// 算不出来的预览回 `ok:false`，**不是**协议错误 —— hub 那边会安静退化。
    #[tokio::test]
    async fn uncomputable_preview_degrades_to_ok_false() {
        let (e, tools) = env_and_tools("degrade");
        std::fs::write(e.sandbox.root().join("a.txt"), "hello\n").unwrap();

        // old_string 匹配不到
        let out = preview(
            &e,
            &tools,
            params("edit_file", json!({"path":"a.txt","old_string":"nope","new_string":"x"}), "t1"),
        )
        .await;
        assert_eq!(out["ok"], false);
        assert_eq!(out["error"]["code"], "NO_MATCH");
        assert!(out.get("render").is_none(), "算不出来就不该有 render");

        // 只读工具本来就没有预览
        let out = preview(&e, &tools, params("read_file", json!({"path":"a.txt"}), "t2")).await;
        assert_eq!(out["ok"], false);
        assert_eq!(out["error"]["code"], "NO_PREVIEW");
    }

    /// 分类必须按**状态码**走。按文案找 `"401"` 子串的话，tungstenite 换个版本
    /// 文案一变，本该退出的情况就会变成无限重连。
    #[test]
    fn connect_errors_are_classified_by_whether_retrying_helps() {
        fn http(code: u16) -> ConnectError {
            ConnectError::Ws(tokio_tungstenite::tungstenite::Error::Http(Box::new(
                tokio_tungstenite::tungstenite::http::Response::builder()
                    .status(code)
                    .body(None)
                    .unwrap(),
            )))
        }
        let fatal = |e: ConnectError| matches!(classify_connect_error(&e), SessionEnd::Fatal(_));

        assert!(fatal(http(401)), "令牌不对，重连没用");
        assert!(fatal(http(403)));
        assert!(fatal(http(503)), "服务端没开插件接入");
        assert!(fatal(ConnectError::BadToken("坏令牌".into())));
        // 这些是偶发，要重连
        assert!(!fatal(http(502)));
        assert!(!fatal(ConnectError::Ws(
            tokio_tungstenite::tungstenite::Error::Io(std::io::Error::new(
                std::io::ErrorKind::ConnectionRefused,
                "connection refused",
            ))
        )));
    }

    /// 令牌是 HTTP 头的值，非 ASCII 塞不进去。要在**连接之前**就明确报错，
    /// 而不是静默降级成「不带凭据」—— 那会退化成难查的 401。
    #[tokio::test]
    async fn a_non_ascii_token_fails_before_any_network_io() {
        // 用一个必定连不上的地址：如果它在网络这一步失败，说明校验漏了。
        let cfg = Config {
            url: "ws://127.0.0.1:1/api/plugin-ws".into(),
            token: Some("令牌".into()),
            instance_id: "i-1".into(),
            label: "t".into(),
        };
        match connect(&cfg).await {
            Err(ConnectError::BadToken(m)) => assert!(m.contains("ASCII"), "{m}"),
            Err(other) => panic!("应当在校验令牌时就失败，实际: {}", describe(&other)),
            Ok(_) => panic!("不该连上"),
        }
    }

    fn describe(e: &ConnectError) -> String {
        match e {
            ConnectError::Ws(e) => e.to_string(),
            ConnectError::BadToken(m) => m.clone(),
        }
    }
}
