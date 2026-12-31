//! 场景 → 用户轮 二级概览：导航栏的数据源。

use crate::models::session::Message;
use uuid::Uuid;

use super::estimate::{estimate_image_tokens, estimate_message_tokens};

/// 用户输入判据：`user` 且带 `text` 块（纯 `tool_result` 不算）；与 `render_messages` 共用。
pub(super) fn is_user_input(m: &Message) -> bool {
    m.role == "user" && m.content.iter().any(|b| b["type"] == "text")
}

/// 一条用户轮概览（场景下的子项）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct TurnOverview {
    /// 用户输入消息的 id。
    pub message_id: Uuid,
    /// 输入前 50 字。
    pub text: String,
    /// 用户手打的标记（null = 没标）。也是字面标记的文字来源。
    pub action: Option<String>,
    /// 实际生效的处置：keep / summarize / drop。由 `combine` 算出来，
    /// 含场景标记、轮标记、窗口边界。导航横条按它上色。
    pub effective: String,
    pub tokens: i64,
    pub tool_count: usize,
}

/// 一个场景及其名下的所有用户轮（窗口/排除/简写按场景判）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SceneOverview {
    /// 场景消息的 id。
    pub message_id: Uuid,
    /// 场景名。
    pub text: String,
    pub action: Option<String>,
    /// 场景序号（1-based）。
    pub number: i32,
    /// 场景合计（自身 + 名下所有用户轮；场景消息不进上下文）。
    pub tokens: i64,
    pub tool_count: usize,
    /// 名下用户轮。
    pub turns: Vec<TurnOverview>,
}

/// 场景 → 用户轮 二级概览；第一条 scene 之前的消息归「第 1 场景」。
pub fn turn_overviews(msgs: &[Message], win_from: i32, win_summarize: i32) -> Vec<SceneOverview> {
    // 没手动标记的项按窗口边界补状态。
    let window_action = |n: i32| -> Option<String> {
        Some(
            if n <= win_from {
                "exclude"
            } else if n <= win_summarize {
                "summarize"
            } else {
                "original"
            }
            .to_string(),
        )
    };

    let mut out: Vec<SceneOverview> = Vec::new();

    let new_scene = |id: Uuid, text: String, action: Option<String>, no: i32| SceneOverview {
        message_id: id,
        text,
        action,
        number: no,
        tokens: 0,
        tool_count: 0,
        turns: Vec::new(),
    };

    for m in msgs {
        // 场景消息：开一个新场景。
        let scene_no = (out.len() as i32) + 1;
        if m.role == "scene" {
            let title = m
                .content
                .iter()
                .find(|b| b["type"] == "scene")
                .and_then(|b| b["step_name"].as_str())
                .map(str::to_string)
                .unwrap_or_default();
            out.push(new_scene(
                m.id,
                title,
                m.action.clone().or_else(|| window_action(scene_no)),
                scene_no,
            ));
            continue;
        }

        // 第一条 scene 之前就有消息 → 补一个「第 1 场景」容器。
        if out.is_empty() {
            out.push(new_scene(m.id, String::new(), window_action(scene_no), scene_no));
        }
        let scene = out.last_mut().expect("上面刚保证非空");

        // 用户输入 → 新用户轮。
        if is_user_input(m) {
            let preview = m
                .content
                .iter()
                .find(|b| b["type"] == "text")
                .and_then(|b| b["text"].as_str())
                .map(|s| s.chars().take(50).collect())
                .unwrap_or_default();
            let effective = super::combine(
                m.action.as_deref(),
                scene.action.as_deref(),
                m.action.clone().as_deref(),
                scene_no, win_from, win_summarize
            );
            scene.turns.push(TurnOverview {
                message_id: m.id,
                text: preview,
                action: m.action.clone(),
                effective: effective.as_str().to_string(),
                tokens: 0,
                tool_count: 0,
            });
        }

        // 累加到当前用户轮（还没开用户轮时先累到场景上）。
        let tokens = estimate_message_tokens(m) + estimate_image_tokens(m);
        let tool_uses = m.content.iter().filter(|b| b["type"] == "tool_use").count();
        match scene.turns.last_mut() {
            Some(t) => {
                t.tokens += tokens;
                t.tool_count += tool_uses;
            }
            None => {
                scene.tokens += tokens;
                scene.tool_count += tool_uses;
            }
        }
    }

    // 场景合计 = 自身 + 名下所有用户轮。
    for s in &mut out {
        s.tokens += s.turns.iter().map(|t| t.tokens).sum::<i64>();
        s.tool_count += s.turns.iter().map(|t| t.tool_count).sum::<usize>();
    }

    out
}
