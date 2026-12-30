//! 上下文 token 估算：文本按字符、图片按面积折 token（非精确计费）。

use crate::models::session::Message;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use super::render_messages;

/// 纯文本 token 粗估：中文按字数，ASCII 约 4 字符 / token。
fn estimate_text_tokens(s: &str) -> i64 {
    let chars = s.chars().count();
    let cjk: usize = s.chars().filter(|c| !c.is_ascii()).count();
    let ascii = chars - cjk;
    (cjk + (ascii as f64 / 4.0).ceil() as usize) as i64
}

/// 一条消息的内容 token（只算文本块；图片走 `estimate_image_tokens`）。
pub(super) fn estimate_message_tokens(m: &Message) -> i64 {
    let mut s = String::new();
    for b in &m.content {
        match b["type"].as_str().unwrap_or("") {
            "text" => s.push_str(b["text"].as_str().unwrap_or("")),
            "thinking" => s.push_str(b["thinking"].as_str().unwrap_or("")),
            "tool_use" => {
                s.push_str(b["name"].as_str().unwrap_or(""));
                s.push_str(&b["input"].to_string());
            }
            "tool_result" => s.push_str(b["content"].as_str().unwrap_or("")),
            "image" => {}
            _ => {}
        }
    }
    estimate_text_tokens(&s)
}

/// 一条消息里图片块的 token 合计（自身 `image` 块 + `tool_result` 里的图）。
pub(super) fn estimate_image_tokens(m: &Message) -> i64 {
    m.content
        .iter()
        .map(|b| match b["type"].as_str().unwrap_or("") {
            "image" => estimate_one_image(b),
            "tool_result" => b["content"]
                .as_array()
                .map(|arr| arr.iter().filter(|x| x["type"] == "image").map(estimate_one_image).sum())
                .unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// 单个图片块（`{w,h}`）按面积折 token。
fn estimate_one_image(b: &serde_json::Value) -> i64 {
    let w = b["w"].as_u64().unwrap_or(0) as u32;
    let h = b["h"].as_u64().unwrap_or(0) as u32;
    crate::assets::estimate_tokens(w, h)
}

/// 「下一次发消息时实际喂进 LLM」的 token 总量：按当前窗口 + 标记渲染后估算。
pub async fn context_token_estimate(
    db: &DatabaseConnection,
    session_id: Uuid,
    registry: &ToolRegistry,
) -> Result<i64, String> {
    let session = SessionRepository::find_by_id(db, session_id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "session not found".to_string())?;
    // 必须 include_scene=true：render_messages 靠 scene 推进 scene_no（窗口按场景序号判）。
    let msgs = MessageRepository::find_path(db, session_id, session.active_branch_id, true)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let rendered = render_messages(&msgs, session.win_from, session.win_summarize, registry);
    Ok(rendered
        .iter()
        .map(|m| estimate_message_tokens(m) + estimate_image_tokens(m))
        .sum())
}
