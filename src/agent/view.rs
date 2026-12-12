//! 压缩任务：扫描会话里 `action = 'compress'` 的消息，逐条压成摘要并回填。

use crate::models::agent_types::LlmClient;
use crate::models::session::Message;
use crate::repositories::message;
use crate::repositories::session::MessageRepository;
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use super::context::split_turns;

/// 压缩用的系统提示词。
const COMPRESS_SYSTEM_PROMPT: &str = "你是对话压缩器。把下面这段对话压缩成简洁摘要，\
保留：用户的意图、助手做了什么、最终结论。用中文，不超过 300 字，只输出摘要本身。";

/// 压缩单轮的最大输出 token。
const COMPRESS_MAX_TOKENS: u32 = 1024;

/// 从落库的 `tool_result.content` 取纯文本，图片块换成 `[图片]` 占位。
///
/// 两种形态都要认（字符串 / 块数组）。图片**绝不**取其 base64 —— 压缩模型是
/// 纯文本的，喂进去既浪费 token 又毫无意义。
fn tool_result_text(v: &serde_json::Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    let Some(arr) = v.as_array() else {
        return String::new();
    };
    arr.iter()
        .map(|b| match b["type"].as_str().unwrap_or("") {
            "text" => b["text"].as_str().unwrap_or("").to_string(),
            "image" => "[图片]".to_string(),
            _ => String::new(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 把一轮的消息转成纯文本（喂压缩模型的 user content）。
fn turn_to_text(msgs: &[Message]) -> String {
    let mut lines = Vec::new();
    for m in msgs {
        let role = if m.role == "user" { "用户" } else { "助手" };
        for b in &m.content {
            match b["type"].as_str().unwrap_or("") {
                "text" => {
                    if let Some(t) = b["text"].as_str().filter(|s| !s.is_empty()) {
                        lines.push(format!("{role}: {t}"));
                    }
                }
                "tool_use" => {
                    let name = b["name"].as_str().unwrap_or("工具");
                    lines.push(format!("[助手调用工具 {name}]"));
                }
                "tool_result" => {
                    // `content` 可能是字符串，也可能是块数组（带图的工具结果）。
                    // 直接 `as_str()` 会把数组读成 `""` —— 图连同文字一起静默丢失，
                    // 摘要里读起来像「工具什么都没返回」。
                    //
                    // `tool_result_text` 把图片块换成 `[图片]` 占位：压缩模型是纯文本的
                    // （`openai_chat_once`），绝不能把 base64 喂进去。
                    let text = tool_result_text(&b["content"]);
                    let short: String = text.chars().take(200).collect();
                    lines.push(format!("[工具结果] {short}"));
                }
                // 图片绝不喂给压缩模型：它是纯文本的（`openai_chat_once`），
                // 塞 base64 进去既没意义又会瞬间撑爆上下文。占位即可 ——
                // 压缩摘要要保留的是「这里有过一张图」，不是图的内容。
                "image" => lines.push("[图片]".to_string()),
                _ => {}
            }
        }
    }
    lines.join("\n")
}

/// 后台压缩任务：扫描会话里所有「待压缩」的 compress 标记消息，逐个压并回填。
/// 每个独立：压失败只记日志，不中断其余。
pub async fn run_compress_jobs(
    db: &DatabaseConnection,
    compress_llm: &LlmClient,
    session_id: Uuid,
) {
    let Ok(marked) = message::list_compress_marked(db, session_id).await else {
        return;
    };
    let Ok(msgs) = MessageRepository::find_by_session(db, session_id).await else {
        return;
    };
    let turns = split_turns(&msgs);

    for m in &marked {
        // 已压好（摘要非空）跳过。
        let already = m
            .compress_summary
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if already {
            continue;
        }
        let Some(turn) = turns.iter().find(|t| t.anchor_id == m.id) else {
            continue;
        };
        let turn_msgs: Vec<Message> = turn
            .db_ids
            .iter()
            .filter_map(|id| msgs.iter().find(|x| x.id == *id).cloned())
            .collect();
        let text = turn_to_text(&turn_msgs);
        if text.trim().is_empty() {
            continue;
        }
        match compress_llm
            .openai_chat_once(COMPRESS_SYSTEM_PROMPT, &text, COMPRESS_MAX_TOKENS)
            .await
        {
            Ok(summary) => {
                let _ = message::set_compress_summary(db, m.id, &summary).await;
            }
            Err(e) => {
                eprintln!("⚠️ 压缩失败（message {}）: {e}", m.id);
            }
        }
    }
}
