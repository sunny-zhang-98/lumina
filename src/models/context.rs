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
    /// 工具简写成一行（文本在 `messages.summarize_text`）。
    Summarize,
    /// 场景裁剪：只保留 keep/summarize 的轮，其余丢（只对 scene 消息有效）。
    Prune,
}

impl MessageAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            MessageAction::Keep => "keep",
            MessageAction::Exclude => "exclude",
            MessageAction::Summarize => "summarize",
            MessageAction::Prune => "prune",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "keep" => Some(MessageAction::Keep),
            "exclude" => Some(MessageAction::Exclude),
            "summarize" => Some(MessageAction::Summarize),
            "prune" => Some(MessageAction::Prune),
            _ => None,
        }
    }
}
