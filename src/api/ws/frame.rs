//! `/api/ws` 的帧协议。**纯数据** —— 这里只负责「线上一行长什么样」，
//! 任何行为（订阅、心跳、清理）都在 `mod.rs` / `sub.rs` 里。

use crate::models::agent_types::SseEvent;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 客户端 → 服务端。
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientFrame {
    /// 应用层心跳。浏览器的 `WebSocket` API 发不了也看不到协议层的 ping/pong，
    /// 前端想证明自己活着只能走这里。
    Ping,
}

/// 服务端 → 客户端。
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerFrame {
    /// 一个 run 事件。`event` **刻意嵌一层**：前端拿到的是原封不动的 `SseEvent`，
    /// 那套类型和 SSE 时代完全一致，不用重写（同 `plugin_status` 的处理）。
    Event {
        session_id: Uuid,
        seq: u64,
        event: SseEvent,
    },
    /// 连接级事件，不属于任何 run（目前只有插件上下线）。前端按 `event.type` 分派。
    PluginStatus {
        event: crate::plugins::manager::PluginStatusEvent,
    },
    /// 新落库的一条**用户消息**（正文就是流程发出的指令）。
    ///
    /// 自己打字发消息时前端已乐观插入气泡，这条主要是给「流程发指令」补的：
    /// 后端以 user 身份落库，前端没有点击动作，只能靠它长出气泡。
    /// 前端按 `message.id` 去重即可，重复收到不会长出两条。
    UserMessage {
        session_id: Uuid,
        message: serde_json::Value,
    },
    /// 流程运行态变了（走到新节点 / 流程结束）。整份状态一起推，
    /// 前端直接替换本地 `flowState`，不用再轮询。
    FlowState {
        session_id: Uuid,
        state: serde_json::Value,
    },
    /// 一份 SOP 被外部改了 / 删了。
    ///
    /// `<data_dir>/sops/` 是共享目录，用户或编辑器随时可能改它。前端收到后
    /// 按自己的状态决定行为：没打开 = 忽略；打开但没改动 = 直接换新的；
    /// 打开且有未保存改动 = 弹三选一，**绝不替用户选**。
    SopChanged {
        notice: crate::sop::SopChangedNotice,
    },
    Pong,
    /// 订阅失败之类的连接内错误。不影响其他订阅 —— 单帧坏了不踢人。
    Error {
        message: String,
    },
}
