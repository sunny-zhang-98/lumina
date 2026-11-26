use serde::{Deserialize, Serialize};

/// 一条消息的标记动作（`messages.action` 列的值，互斥单选）。
///
/// NULL（无标记）不在此枚举里：用户消息 NULL 是「没表态」，走窗口默认裁剪；
/// 助手消息 NULL 是「跟随同轮用户消息的标记」。语义见 `agent::context` 的渲染逻辑。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageAction {
    /// 明确保留原文（无视窗口）。
    Keep,
    /// 排除这一条 / 这一轮。
    Exclude,
    /// 压缩成摘要（摘要文本在 `messages.compress_summary`）。
    Compress,
    /// 工具简写成一行（文本在 `messages.summarize_text`）。
    Summarize,
}

impl MessageAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageAction::Keep => "keep",
            MessageAction::Exclude => "exclude",
            MessageAction::Compress => "compress",
            MessageAction::Summarize => "summarize",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "keep" => Some(MessageAction::Keep),
            "exclude" => Some(MessageAction::Exclude),
            "compress" => Some(MessageAction::Compress),
            "summarize" => Some(MessageAction::Summarize),
            _ => None,
        }
    }
}
