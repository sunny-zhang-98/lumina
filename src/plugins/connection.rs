//! 一条活的插件 WebSocket 连接。
//!
//! 这是 v1 里 `client` 模块（`PluginEndpoint`）的替代品。区别在于：v1 的 `PluginEndpoint` 只是
//! 一串 `base_url` + `token`，每次调用现开一条 HTTP；而 `PluginConnection` 是一个
//! **已经连上、且只属于某个 `(plugin_id, instance_id)`** 的 socket。
//!
//! # 谁拥有 socket
//!
//! `PluginConnection` **不拥有** socket —— 它只持有下行队列 [`Outgoing`] 的发送端。
//! socket 由 `main.rs` 里那个 `select!` 事件循环独占：同一个循环里既 `recv()` 收到的
//! 帧，也从 `Outgoing` 队列取要发的帧。
//!
//! 这样做的好处是不必把 socket 拆成 sink/stream 两半、也不必再开一个写任务去
//! 管理它的生命周期 —— 关闭、超时、顶替都只是「让那个循环退出」一件事。

use crate::plugins::protocol::{
    self, method, InvokeContext, InvokeParams, InvokeResult, PluginError, StateGetParams,
    StateGetResult,
};
use crate::tools::{ToolContext, ToolOutcome, ToolRender};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// 交给连接事件循环去发的下行动作。
///
/// 用枚举而不是直接塞 `Message`，是因为「关连接」也需要排队：
/// 顶替时既要发关闭帧、又要让循环退出，把它做成队列里的一种动作最省事。
#[derive(Debug)]
pub enum Outgoing {
    /// 一个下行请求。`id` 已由 [`PluginConnection::request`] 分配好。
    Request {
        id: String,
        method: &'static str,
        params: Value,
    },
    /// 发关闭帧并结束这个连接的事件循环。
    Close { code: u16, reason: String },
}

/// 下行队列的容量。
///
/// 满了意味着插件读得极慢（或已经假死但 TCP 还没断）。此时 [`PluginConnection::request`]
/// 会在 `send` 上等待，最终仍由调用方的超时兜底，不会无限堆积。
const OUTBOUND_CAPACITY: usize = 32;

/// 建一条下行队列。发送端交给 [`PluginConnection`]，接收端交给 socket 的事件循环。
pub fn outbound_channel() -> (mpsc::Sender<Outgoing>, mpsc::Receiver<Outgoing>) {
    mpsc::channel(OUTBOUND_CAPACITY)
}

pub struct PluginConnection {
    /// 进程内唯一。用来在断开清理时区分「我这条还活着吗」——
    /// 顶替场景下，旧连接退出时会发现注册表里已经是新连接了，不能误删。
    conn_id: u64,
    plugin_id: String,
    instance_id: String,
    /// 展示名，可由 `instance.update` 在运行时改（如文件名从 a.ts 变成 b.ts）
    label: RwLock<String>,
    /// 插件自报的版本，仅用于运维列表
    version: String,
    outbound: mpsc::Sender<Outgoing>,
    /// 已发出、正在等响应的请求。响应帧按 `id` 在这里找到归宿。
    ///
    /// 通道里装的是 `Result`：插件可以用成功帧（`result`）或失败帧（`error`）回应，
    /// 两者形状不同，在读到帧的那一刻就已经分清了，没必要让调用方再猜一次。
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, PluginError>>>>,
    /// 系统侧请求 id 计数器。只在**系统 → 插件**这个方向内唯一即可。
    next_id: AtomicU64,
    /// `state.update` 推来的快照，按 key 存。
    ///
    /// 它是**兜底**不是真相：`state.get` 拿不到时才用它。前端面板也读它来显示实时值。
    snapshot: RwLock<HashMap<String, Value>>,
}

impl PluginConnection {
    pub fn new(
        conn_id: u64,
        plugin_id: String,
        instance_id: String,
        label: String,
        version: String,
        outbound: mpsc::Sender<Outgoing>,
    ) -> Self {
        Self {
            conn_id,
            plugin_id,
            instance_id,
            label: RwLock::new(label),
            version,
            outbound,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            snapshot: RwLock::new(HashMap::new()),
        }
    }

    pub fn conn_id(&self) -> u64 {
        self.conn_id
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn label(&self) -> String {
        self.label.read().unwrap().clone()
    }

    /// `instance.update` 的处理。`instance_id` 是身份、不会变，变的是这个名字。
    pub fn set_label(&self, label: String) {
        *self.label.write().unwrap() = label;
    }

    // ── 下行请求 ──────────────────────────────────────────────────────────

    /// 向插件发一个请求并等它的响应。
    ///
    /// 所有失败都收敛成 `Err(String)` —— 对调用方（工具执行 / 状态收集）而言，
    /// 「超时」「连接断了」「插件回了错误」都是同一件事：这次拿不到结果。
    pub async fn request(
        &self,
        method: &'static str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let id = format!("s-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);

        let queued = self
            .outbound
            .send(Outgoing::Request {
                id: id.clone(),
                method,
                params,
            })
            .await;
        if queued.is_err() {
            self.pending.lock().unwrap().remove(&id);
            return Err(format!("插件 `{}` 的连接已关闭", self.plugin_id));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(e))) => Err(format!(
                "插件 `{}` 拒绝了 `{method}`: {}",
                self.plugin_id,
                describe_error(&e)
            )),
            // oneshot 被丢弃 = 连接在响应前退出了（`fail_all_pending` 走过）
            Ok(Err(_)) => Err(format!("插件 `{}` 在响应前断开", self.plugin_id)),
            Err(_) => {
                // 主动摘掉待决项，别让一个迟到的响应去写一个没人要的 oneshot；
                // 迟到的响应帧会在 `resolve_*` 里找不到 id 而被丢弃。
                self.pending.lock().unwrap().remove(&id);
                Err(format!(
                    "插件 `{}` 的 `{method}` 超时（{} ms）",
                    self.plugin_id,
                    timeout.as_millis()
                ))
            }
        }
    }

    /// 成功响应帧的分发：按 `id` 唤醒等待者。
    ///
    /// 找不到待决项是**正常**的 —— 请求可能刚超时。不是错误，不打日志刷屏。
    pub fn resolve_response(&self, id: &str, value: Value) {
        if let Some(tx) = self.pending.lock().unwrap().remove(id) {
            let _ = tx.send(Ok(value));
        }
    }

    /// 失败响应帧的分发。
    pub fn resolve_failure(&self, id: &str, error: PluginError) {
        if let Some(tx) = self.pending.lock().unwrap().remove(id) {
            let _ = tx.send(Err(error));
        }
    }

    /// 连接退出时调用：唤醒所有还在等的请求，免得它们干等到超时。
    fn fail_all_pending(&self) {
        // 丢弃发送端 → 接收端立刻得到 RecvError，`request` 会翻译成「响应前断开」
        self.pending.lock().unwrap().clear();
    }

    /// 让事件循环发关闭帧并退出。**不等待**它真的退完。
    pub fn shutdown(&self, code: u16, reason: &str) {
        let _ = self.outbound.try_send(Outgoing::Close {
            code,
            reason: reason.to_string(),
        });
    }

    /// 事件循环退出后的收尾（由 `main.rs` 的 handler 在循环外调用）。
    pub fn on_closed(&self) {
        self.fail_all_pending();
    }

    // ── 具体方法 ──────────────────────────────────────────────────────────

    /// 调用本连接上的一个工具。
    ///
    /// `tool` 是**局部名**；`ctx` 里的 `instance_id` 由本连接自己填 —— 调用方不必
    /// 也不能指定，系统只会把调用发给会话绑定的那个实例。
    pub async fn invoke(
        &self,
        tool: &str,
        input: Value,
        ctx: &ToolContext,
        timeout_ms: u64,
    ) -> Result<ToolOutcome, String> {
        let params = InvokeParams {
            tool: tool.to_string(),
            input,
            context: InvokeContext {
                session_id: ctx.session_id.clone(),
                tool_use_id: ctx.tool_use_id.clone(),
                plugin_id: self.plugin_id.clone(),
                instance_id: self.instance_id.clone(),
            },
            timeout_ms,
        };
        let value = self
            .request(
                method::INVOKE,
                serde_json::to_value(&params).map_err(|e| format!("参数序列化失败: {e}"))?,
                Duration::from_millis(timeout_ms),
            )
            .await?;

        let parsed: InvokeResult = serde_json::from_value(value)
            .map_err(|e| format!("插件 `{}` 的 invoke 响应不合法: {e}", self.plugin_id))?;

        if !parsed.ok {
            let message = parsed
                .error
                .map(|e| describe_error(&e))
                .unwrap_or_else(|| "插件未提供错误信息".to_string());
            return Err(format!("插件 `{}` 执行失败: {message}", self.plugin_id));
        }

        Ok(ToolOutcome {
            content: parsed.result.unwrap_or_default(),
            // 插件协议目前只有文本结果，没有图片通道 —— 留空而不是报错。
            images: Vec::new(),
            render: parsed.render.and_then(parse_render),
            display_name: None,
        })
    }

    /// 问插件「假如执行会怎样」，但不执行。
    ///
    /// 返回 `Option` 而不是 `Result`，这是与 [`invoke`](Self::invoke) 最关键的差别：
    /// `invoke` 把业务失败（`ok: false`）翻成 `Err`，因为失败就是真失败；而预览的
    /// 每一条失败路径 —— 插件离线、超时、没实现、算不出来 —— 对调用方都是同一件事
    /// **「这次没有预览」**。卡片退回显示原始参数，审批照常走。所以这里把 `Err`
    /// 连同 `ok: false` 一起压成 `None`，不留任何让调用方「顺手 `?` 一下」的机会。
    pub async fn preview(
        &self,
        tool: &str,
        input: Value,
        ctx: &ToolContext,
        timeout_ms: u64,
    ) -> Option<ToolOutcome> {
        let params = InvokeParams {
            tool: tool.to_string(),
            input,
            context: InvokeContext {
                session_id: ctx.session_id.clone(),
                tool_use_id: ctx.tool_use_id.clone(),
                plugin_id: self.plugin_id.clone(),
                instance_id: self.instance_id.clone(),
            },
            timeout_ms,
        };
        let value = self
            .request(
                method::PREVIEW,
                serde_json::to_value(&params).ok()?,
                Duration::from_millis(timeout_ms),
            )
            .await
            .ok()?;

        let parsed: InvokeResult = serde_json::from_value(value).ok()?;
        if !parsed.ok {
            return None;
        }

        Some(ToolOutcome {
            content: parsed.result.unwrap_or_default(),
            // 预览是「假如执行会怎样」，插件协议只给文本 —— 预览不返回图片。
            images: Vec::new(),
            render: parsed.render.and_then(parse_render),
            display_name: None,
        })
    }

    /// 取一批状态值。超时短（见 `protocol::DEFAULT_STATE_GET_TIMEOUT_MS`），
    /// 拿不到就交给调用方用快照兜底。
    pub async fn state_get(&self, keys: Vec<String>) -> Result<StateGetResult, String> {
        let params = StateGetParams { keys };
        let value = self
            .request(
                method::STATE_GET,
                serde_json::to_value(&params).map_err(|e| format!("参数序列化失败: {e}"))?,
                Duration::from_millis(protocol::DEFAULT_STATE_GET_TIMEOUT_MS),
            )
            .await?;
        serde_json::from_value(value)
            .map_err(|e| format!("插件 `{}` 的 state.get 响应不合法: {e}", self.plugin_id))
    }

    // ── 状态快照 ──────────────────────────────────────────────────────────

    /// 合并一次 `state.update`。`null` 表示删除该 key。
    pub fn merge_snapshot(&self, values: HashMap<String, Value>) {
        let mut snap = self.snapshot.write().unwrap();
        for (key, value) in values {
            if value.is_null() {
                snap.remove(&key);
            } else {
                snap.insert(key, value);
            }
        }
    }

    /// 读快照里某几个 key 的当前值（只返回存在的）。
    pub fn snapshot_of(&self, keys: &[String]) -> HashMap<String, Value> {
        let snap = self.snapshot.read().unwrap();
        keys.iter()
            .filter_map(|k| snap.get(k).map(|v| (k.clone(), v.clone())))
            .collect()
    }
}

/// 协议错误的可读形式。`code` 可以为空（插件不强制提供）。
fn describe_error(e: &PluginError) -> String {
    if e.code.is_empty() {
        e.message.clone()
    } else {
        format!("[{}] {}", e.code, e.message)
    }
}

/// 无法识别的 render 只损失富渲染，不影响工具结果本身 —— 降级而非报错。
fn parse_render(value: Value) -> Option<ToolRender> {
    match serde_json::from_value::<ToolRender>(value.clone()) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("⚠️ 插件返回了无法识别的 render，已忽略: {e}");
            None
        }
    }
}

// ── 测试 ──────────────────────────────────────────────────────────────────
//
// 这里刻意不经过 socket：`PluginConnection` 的契约就是「往队列里放一个请求、
// 等一个按 id 配对的响应」，用 `outbound_channel` 的接收端假装成那个事件循环
// 就足以验证配对、超时与快照语义 —— 而这些正是最容易出错的部分。

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn conn() -> (Arc<PluginConnection>, mpsc::Receiver<Outgoing>) {
        let (tx, rx) = outbound_channel();
        let conn = Arc::new(PluginConnection::new(
            1,
            "editor".to_string(),
            "tab-1".to_string(),
            "a.ts".to_string(),
            "1.0".to_string(),
            tx,
        ));
        (conn, rx)
    }

    /// 从下行队列里取出请求，返回它的 id
    async fn take_id(rx: &mut mpsc::Receiver<Outgoing>) -> String {
        match rx.recv().await {
            Some(Outgoing::Request { id, .. }) => id,
            other => panic!("期望一个下行请求，实际是 {other:?}"),
        }
    }

    #[tokio::test]
    async fn request_is_resolved_by_matching_id() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.request(
                method::STATE_GET,
                json!({ "keys": ["cursor"] }),
                Duration::from_secs(5),
            )
            .await
        });

        let id = take_id(&mut rx).await;
        conn.resolve_response(&id, json!({ "ok": true, "values": { "cursor": 3 } }));

        let got = pending.await.unwrap().unwrap();
        assert_eq!(got["values"]["cursor"], 3);
    }

    /// 迟到的响应（请求已经超时）必须被安静丢弃，不能 panic，也不能投给别的请求。
    #[tokio::test]
    async fn late_response_is_dropped_silently() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.request(method::INVOKE, json!({}), Duration::from_millis(20))
                .await
        });

        let id = take_id(&mut rx).await;
        assert!(pending.await.unwrap().is_err(), "无人应答应当超时");

        // 现在才回 —— 已经没人等了
        conn.resolve_response(&id, json!({ "ok": true }));
        conn.resolve_response("s-999", json!({}));
    }

    #[tokio::test]
    async fn failure_frame_surfaces_plugin_error() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.request(method::INVOKE, json!({}), Duration::from_secs(5))
                .await
        });

        let id = take_id(&mut rx).await;
        conn.resolve_failure(
            &id,
            PluginError {
                code: "READONLY".to_string(),
                message: "文件只读".to_string(),
            },
        );

        let err = pending.await.unwrap().unwrap_err();
        assert!(
            err.contains("READONLY") && err.contains("文件只读"),
            "实际是: {err}"
        );
    }

    /// 连接断开时，还在等响应的请求要立刻失败，而不是干等到超时。
    #[tokio::test]
    async fn on_closed_wakes_pending_requests() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.request(method::INVOKE, json!({}), Duration::from_secs(600))
                .await
        });

        take_id(&mut rx).await;
        conn.on_closed();

        // 600 秒的超时，能立刻返回就说明是被唤醒的
        assert!(pending.await.unwrap().is_err());
    }

    #[tokio::test]
    async fn shutdown_queues_a_close_frame() {
        let (conn, mut rx) = conn();
        conn.shutdown(protocol::close_code::REPLACED, "被顶替");
        match rx.recv().await {
            Some(Outgoing::Close { code, .. }) => assert_eq!(code, 4409),
            other => panic!("期望关闭动作，实际是 {other:?}"),
        }
    }

    #[test]
    fn snapshot_merge_treats_null_as_delete() {
        let (conn, _rx) = conn();
        conn.merge_snapshot(
            [
                ("cursor".to_string(), json!(3)),
                ("sel".to_string(), json!("a")),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(conn.snapshot_of(&["cursor".to_string()])["cursor"], 3);

        // 推 null = 该值此刻不存在
        conn.merge_snapshot([("cursor".to_string(), Value::Null)].into_iter().collect());
        assert!(conn.snapshot_of(&["cursor".to_string()]).is_empty());
        // 其它 key 不受影响
        assert_eq!(conn.snapshot_of(&["sel".to_string()])["sel"], "a");
    }

    // ── preview：每一条失败路径都必须是「没有预览」，不能是错误 ──
    //
    // 这几个用例守的是同一条不变量：预览是锦上添花，它**不能**变成新的故障点。
    // 所以这里断言的都不是「报了什么错」，而是「安静地返回 None」。

    /// 成功：`ok: true` + render 原样穿过来。
    #[tokio::test]
    async fn preview_returns_render_on_success() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.preview(
                "write_file",
                json!({ "path": "a.ts" }),
                &ToolContext::default(),
                5_000,
            )
            .await
        });

        let id = take_id(&mut rx).await;
        conn.resolve_response(
            &id,
            json!({
                "ok": true,
                "result": "将写入 3 行",
                "render": { "kind": "view", "html": "<pre>diff</pre>" },
            }),
        );

        let got = pending.await.unwrap().expect("成功预览应当有结果");
        assert_eq!(got.content, "将写入 3 行");
        assert!(matches!(got.render, Some(ToolRender::View { .. })));
    }

    /// `ok: false` = 插件说「算不出来」。**不能**像 `invoke` 那样翻成 `Err` ——
    /// 那会让审批跟着失败，而预览失败根本不该影响审批。
    #[tokio::test]
    async fn preview_business_failure_is_just_no_preview() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.preview("write_file", json!({}), &ToolContext::default(), 5_000)
                .await
        });

        let id = take_id(&mut rx).await;
        conn.resolve_response(
            &id,
            json!({ "ok": false, "error": { "code": "NO_BASE", "message": "文件已不存在" } }),
        );

        assert!(pending.await.unwrap().is_none());
    }

    /// 协议层的失败帧（插件拒答）同样只是「没有预览」。
    #[tokio::test]
    async fn preview_protocol_failure_is_just_no_preview() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.preview("write_file", json!({}), &ToolContext::default(), 5_000)
                .await
        });

        let id = take_id(&mut rx).await;
        conn.resolve_failure(
            &id,
            PluginError {
                code: "UNKNOWN_METHOD".to_string(),
                message: "不认识".to_string(),
            },
        );

        assert!(pending.await.unwrap().is_none());
    }

    /// 插件卡住 / 离线：超时只损失预览，不往上抛。
    #[tokio::test]
    async fn preview_timeout_is_just_no_preview() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.preview("write_file", json!({}), &ToolContext::default(), 20)
                .await
        });

        take_id(&mut rx).await; // 收下但不应答
        assert!(pending.await.unwrap().is_none());
    }

    /// 断线唤醒待决项，对预览同样是 `None` 而不是 `Err`。
    #[tokio::test]
    async fn preview_survives_disconnect_as_none() {
        let (conn, mut rx) = conn();
        let c = conn.clone();
        let pending = tokio::spawn(async move {
            c.preview("write_file", json!({}), &ToolContext::default(), 600_000)
                .await
        });

        take_id(&mut rx).await;
        conn.on_closed();
        assert!(pending.await.unwrap().is_none());
    }

    #[test]
    fn snapshot_only_returns_requested_keys() {
        let (conn, _rx) = conn();
        conn.merge_snapshot(
            [
                ("cursor".to_string(), json!(1)),
                ("other".to_string(), json!(2)),
            ]
            .into_iter()
            .collect(),
        );
        let got = conn.snapshot_of(&["cursor".to_string()]);
        assert_eq!(got.len(), 1);
        assert!(got.contains_key("cursor"));
    }
}
