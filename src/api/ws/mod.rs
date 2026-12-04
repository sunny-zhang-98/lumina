//! `GET /api/ws` —— 一条连接，多路复用订阅多个会话的 run。
//!
//! # 为什么不继续用 SSE
//!
//! `EventSource` 是一连接一订阅，订阅 N 个会话就要 N 条连接，而浏览器同源默认只给
//! 6 条（HTTP/1.1）。要「一个页面同时盯着多个会话」就必须多路复用。
//!
//! # 写的单点性
//!
//! 所有生产者（连接建立时的历史补发、run 推来的事件）**都往同一个 `up_tx` 写**；
//! 真正的 socket 只在下面这个循环里 `send`。所以并发写撕帧的问题在结构上就不存在
//! —— 和 `plugins/connection.rs` 里「socket 由一个 `select!` 独占」是同一个思路。
//!
//! # 鉴权
//!
//! 和原来的 `/api/chat/stream` 一致：不鉴权（同源前端）。要加就加在握手处，别加到帧里。
//!
//! # 心跳
//!
//! 双向都做了：客户端 `ping` 回 `pong`；服务端每 [`PING_INTERVAL`] 主动发协议层
//! Ping，超过 [`IDLE_TIMEOUT`] 没收到任何帧就判定死连接。没有后者，半开的连接会
//! 一直挂着 —— 用户以为还连着，其实事件全丢。

pub(crate) mod frame;

use crate::models::agent_types::SseEvent;
use crate::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use frame::{ClientFrame, ServerFrame};
use futures::stream::SplitSink;
use futures::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{interval, Instant};
use uuid::Uuid;

/// 服务端主动发协议层 Ping 的间隔。
///
/// 这是唯一能探到**半开连接**的手段：客户端拔网线时 TCP 不会立刻断，只有 ping 打
/// 不通（或 pong 回不来）才知道对面没了。浏览器的 `WebSocket` 会自动回 Pong，不需要
/// 前端配合。数值沿用 SSE 时代 `KeepAlive::interval(15s)`，运维直觉别改。
const PING_INTERVAL: Duration = Duration::from_secs(15);

/// 多久没收到**任何**客户端帧就判定这条连接死了。
///
/// 3 × `PING_INTERVAL`：容忍两次丢包/卡顿。超过就主动关 —— 否则小工和出口队列
/// 会一起泄漏，而且用户看着「连着」其实什么都收不到。
const IDLE_TIMEOUT: Duration = Duration::from_secs(45);

/// 出站队列容量。小工和插件转发共用 —— 满了会阻塞最慢的那个生产者，而 loop 本身
/// 用的是无界 `Vec`，不受影响（背压不会传染给 LLM 调用）。
const OUTBOUND_CAPACITY: usize = 256;

pub(crate) async fn agent_ws(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| run_connection(socket, state))
}

async fn run_connection(socket: WebSocket, state: Arc<AppState>) {
    let (mut sink, mut stream) = socket.split();
    let (up_tx, mut up_rx) = mpsc::channel::<ServerFrame>(OUTBOUND_CAPACITY);

    // ── run 事件：登记 + 补历史 ──
    //
    // 反过来做了：以前是搬运工醒来**去表里扫**有没有新的，现在是 run 产出事件时
    // **直接推进本连接的队列**。差别就在结束那一刻 —— 结束那条推完才摘表，
    // 所以不会再出现「醒来时 run 已经不见了、最后一条永远发不出去」。
    //
    // 顺序有讲究：先记下各 run 的进度，再登记。登记之后推来的事件 seq 更大，
    // 由推送负责；下面只补「登记那一刻之前」还没发过的，两边不重叠。
    let conn_id = {
        let (run_tx, mut run_rx) = mpsc::channel::<(Uuid, u64, SseEvent)>(OUTBOUND_CAPACITY);
        let snapshot: Vec<_> = state
            .runs
            .all()
            .into_iter()
            .map(|r| {
                let upto = r.last_seq();
                (r, upto)
            })
            .collect();
        let conn_id = state.runs.register_conn(run_tx);
        eprintln!(
            "🔌 [ws] 连接 {conn_id} 已登记，待补历史 run 数={}",
            snapshot.len()
        );

        let worker_tx = up_tx.clone();
        tokio::spawn(async move {
            for (run, upto) in snapshot {
                let session_id = run.session_id();
                for (seq, event) in run.replay_after(None) {
                    if seq > upto {
                        break; // 这一条登记后已经推过来了，别发两遍
                    }
                    let frame = ServerFrame::Event {
                        session_id,
                        seq,
                        event,
                    };
                    if worker_tx.send(frame).await.is_err() {
                        return; // 连接没了
                    }
                }
            }
            while let Some((session_id, seq, event)) = run_rx.recv().await {
                let frame = ServerFrame::Event {
                    session_id,
                    seq,
                    event,
                };
                if worker_tx.send(frame).await.is_err() {
                    return;
                }
            }
        });
        conn_id
    };

    // 插件上下线是连接级事件，不挂在任何 run 上。以前它搭某次对话的 SSE 顺风车，
    // 导致「没有对话在跑时就收不到」，面板只能靠 3 秒轮询。这里它是真推送。
    let mut plugin_rx = state.plugins.subscribe_status();
    let plugin_tx = up_tx.clone();
    tokio::spawn(async move {
        loop {
            match plugin_rx.recv().await {
                Ok(event) => {
                    if plugin_tx
                        .send(ServerFrame::PluginStatus { event })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                // 跟不上广播节奏就丢事件，面板下次刷新自愈
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // 流程运行态：节点切换 / 结束时推整份状态，前端直接替换 flowState。
    let mut flow_state_rx = state.flow_state_tx.subscribe();
    let flow_state_tx2 = up_tx.clone();
    tokio::spawn(async move {
        loop {
            match flow_state_rx.recv().await {
                Ok((session_id, state)) => {
                    if flow_state_tx2
                        .send(ServerFrame::FlowState { session_id, state })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // 新落库的用户消息：流程发的指令没有前端点击，靠这条让前端长出气泡。
    let mut user_message_rx = state.user_message_tx.subscribe();
    let user_message_tx2 = up_tx.clone();
    tokio::spawn(async move {
        loop {
            match user_message_rx.recv().await {
                Ok(n) => {
                    if user_message_tx2
                        .send(ServerFrame::UserMessage {
                            session_id: n.session_id,
                            message: n.message,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // SOP 文件被外部改动：目录是共享的，改了要让人知道，否则前端会拿着旧内容
    // 覆盖掉别人刚写的东西。
    let mut sop_changed_rx = state.sop_changed_tx.subscribe();
    let sop_changed_tx2 = up_tx.clone();
    tokio::spawn(async move {
        loop {
            match sop_changed_rx.recv().await {
                Ok(notice) => {
                    if sop_changed_tx2
                        .send(ServerFrame::SopChanged { notice })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                // 跟不上广播节奏就丢。SOP 变更极少，真丢了前端下次保存会撞 409。
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let mut ping_timer = interval(PING_INTERVAL);
    ping_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_seen = Instant::now();

    loop {
        tokio::select! {
            // ── 0. 服务端主动 Ping ──
            // 客户端啥也不发的时候（开着页面在等审批），只有这个能让连接上有点动静；
            // 同时也是判断对面是不是半开连接的唯一依据。
            _ = ping_timer.tick() => {
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }

            // ── 1. 客户端帧 ──
            incoming = stream.next() => {
                let Some(msg) = incoming else { break };
                // 任何帧（含协议层 Pong）都证明对面活着
                last_seen = Instant::now();
                let text = match msg {
                    Ok(Message::Text(t)) => t,
                    Ok(Message::Close(_)) => break,
                    // Pong 由 tungstenite 自动回，这里已经用 `last_seen` 记过了
                    Ok(_) => continue,
                    Err(_) => break,
                };

                let frame = match serde_json::from_str::<ClientFrame>(&text) {
                    Ok(f) => f,
                    Err(e) => {
                        let _ = send(&mut sink, ServerFrame::Error {
                            message: format!("无法解析的帧: {e}"),
                        }).await;
                        continue;          // 单帧坏了不踢人
                    }
                };

                match frame {
                    ClientFrame::Ping => {
                        if send(&mut sink, ServerFrame::Pong).await.is_err() { break }
                    }
                }
            }

            // ── 2. 事件出站 ──
            // `up_tx` 被小工和插件转发任务持有着，所以这里几乎总是 Some。
            Some(frame) = up_rx.recv() => {
                if send(&mut sink, frame).await.is_err() { break }
            }

            // ── 3. 读超时 ──
            // 收到任何帧都会重置 `last_seen`（见分支 1，连 Pong 都算）。所以这里
            // 超时基本只有一种可能：对面半开了 —— TCP 还在，但进程/网络已经没了。
            // 不主动断的话，`subs` 和桥接 task 会一直挂着。
            _ = tokio::time::sleep_until(last_seen + IDLE_TIMEOUT) => {
                eprintln!("⚠️ /api/ws 连接超过 {}s 无任何帧，判定为死连接", IDLE_TIMEOUT.as_secs());
                let _ = sink.send(Message::Close(None)).await;
                break;
            }
        }
    }

    // 退出：把这条连接从登记表里摘掉。不摘也不会错（推送失败时会被自动踢掉），
    // 但摘了能立刻释放队列，也免得 run 白往一个死队列里塞。
    state.runs.unregister_conn(conn_id);
    eprintln!("🔌 [ws] 连接 {conn_id} 已注销");
}

async fn send(sink: &mut SplitSink<WebSocket, Message>, frame: ServerFrame) -> Result<(), ()> {
    let text = serde_json::to_string(&frame).map_err(|_| ())?;
    sink.send(Message::Text(text.into())).await.map_err(|_| ())
}
