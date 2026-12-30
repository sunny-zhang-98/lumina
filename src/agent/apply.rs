//! `apply_actions`：把 DB 原始消息变成真正喂进 LLM 的消息列表。
//!
//! 两步：`render_messages`（窗口 + 标记）→ `convert_messages`（转 Anthropic）。
//! 这是「应用视图」的唯一入口，`loop` 载入历史时走这里。

use crate::models::agent_types::AnthropicMessage;
use crate::models::session::Message;
use crate::tools::ToolRegistry;

use super::context::render_messages;
use super::message::convert_messages;

/// 应用窗口裁剪 + 消息标记，把 DB 原始消息转成喂 LLM 的消息列表（规则见 `plan/多视图融合进消息轮.md`）。
///
/// `vision`：模型不吃图时，图片块降级成 `[图片]` 文字占位。
pub(super) fn apply_actions(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
    vision: bool,
) -> Vec<AnthropicMessage> {
    convert_messages(
        &render_messages(msgs, win_from, win_summarize, registry),
        vision,
    )
}
