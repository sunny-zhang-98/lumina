//! 上下文构建的核心：只留 `render_messages`；配对、简写、估算、概览分在同级子模块。

mod estimate;
mod overview;
mod prepare;
mod summary;

#[cfg(test)]
mod tests;

pub use estimate::context_token_estimate;
pub use overview::{turn_overviews, SceneOverview};

use crate::models::session::Message;
use crate::tools::ToolRegistry;

use overview::is_user_input;
use prepare::{drop_orphan_tool_results, prepare, synthetic_text_message};
use summary::summarize_message;

/// 一条消息的处置（消息标记 × 场景标记 × 轮标记 × 场景窗口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Disposition {
    Drop,
    Keep,
    Summarize,
}

impl Disposition {
    /// 概览里用的字符串口径（drop / keep / summarize）。
    pub fn as_str(self) -> &'static str {
        match self {
            Disposition::Drop => "drop",
            Disposition::Keep => "keep",
            Disposition::Summarize => "summarize",
        }
    }
}

/// 把场景 / 轮 / 消息三层标记合成一条消息的处置。
pub(super) fn combine(
    msg_action: Option<&str>,
    scene_action: Option<&str>,
    turn_action: Option<&str>,
    scene_no: i32,
    win_from: i32,
    win_summarize: i32,
) -> Disposition {
    // 无标记时按窗口边界补。窗口边界是「整段排除」→ 彻底清理（prune）。
    let scene = scene_action.unwrap_or_else(|| {
        if scene_no <= win_from {
            "prune"
        } else if scene_no <= win_summarize {
            "summarize"
        } else {
            "keep"
        }
    });
    if scene == "prune" {
        return Disposition::Drop;
    }
    // 轮标记缺省继承场景标记。
    let turn = turn_action.unwrap_or(scene);

    match msg_action.unwrap_or(turn) {
        "exclude" => Disposition::Drop,
        "summarize" => Disposition::Summarize,
        _ => Disposition::Keep,
    }
}

/// 渲染（窗口 + 标记）后的消息列表，未转成 AnthropicMessage。
/// 供 `apply_actions`、`context_token_estimate`、上下文视图共用 —— 看到的 == 喂进 LLM 的。
pub fn render_messages(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
) -> Vec<Message> {
    let msgs = prepare(msgs);
    let mut out: Vec<Message> = Vec::new();

    let mut scene_action: Option<String> = None;
    // 场景序号 1-based：第一条 scene 之前的消息属于第 1 场景。
    let mut scene_no: i32 = 1;
    let mut turn_action: Option<String> = None;

    for m in &msgs {
        // 场景消息只更新状态，自己不进上下文。
        if m.role == "scene" {
            scene_action = m.action.clone();
            scene_no += 1;
            turn_action = None;
            continue;
        }
        // 用户输入换轮，轮的标记更新。
        if is_user_input(m) {
            turn_action = m.action.clone();
        }

        match combine(m.action.as_deref(), scene_action.as_deref(), turn_action.as_deref(), scene_no, win_from, win_summarize) {
            Disposition::Drop => {}
            Disposition::Keep => out.push(m.clone()),
            Disposition::Summarize => {
                let text = m
                    .summarize_text
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| summarize_message(m, registry));
                out.push(synthetic_text_message(m, text));
            }
        }
    }

    // 出站前再配一次：exclude/summarize 丢了 tool_use 后，其 tool_result 会成孤儿（API 400）。
    drop_orphan_tool_results(&out, "render")
}
