
use crate::models::agent_types::{AnthropicMessage, ContentBlock};
use crate::models::session::Message;

/// 把 DB 原始消息转成 Anthropic 消息列表：JSON 转换 + 合并连续同 role。
/// 这是纯函数 —— 供「应用视图」后对筛选结果的转换使用。
pub(super) fn convert_messages(msgs: &[Message]) -> Vec<AnthropicMessage> {
    let mut result: Vec<AnthropicMessage> = Vec::new();
    for m in msgs {
        // 将数据库中存储的 JSON content（前端格式）反向转换为 ContentBlock 枚举
        let mut content = Vec::new();
        for block in m.content.iter() {
            let block_type = block["type"].as_str().unwrap_or("");
            let cb = match block_type {
                "text" => ContentBlock::Text {
                    text: block["text"].as_str().unwrap_or("").to_string(),
                },
                "thinking" => {
                    let signature = block["signature"].as_str().unwrap_or("");
                    // 没签名的思考块不能带回去 —— API 会拒。「思考模式必须原样带回」
                    // 只针对签名完整的块；旧数据/签名丢失的历史直接丢掉这块，
                    // 保留同一轮里的正文与工具调用，比整轮请求失败划算。
                    if signature.is_empty() {
                        continue;
                    }
                    ContentBlock::Thinking {
                        thinking: block["thinking"].as_str().unwrap_or("").to_string(),
                        signature: signature.to_string(),
                    }
                }
                "tool_use" => ContentBlock::ToolUse {
                    id: block["id"].as_str().unwrap_or("").to_string(),
                    name: block["name"].as_str().unwrap_or("").to_string(),
                    input: block["input"].clone(),
                    // 历史里带这个标记 = 那次是经 `tool.invoke` 间接调的。
                    // 只影响前端怎么画（「↳」前缀），`via_invoke` 本身
                    // `skip_serializing`，不会被带上请求。
                    via_invoke: block["via_invoke"].as_bool().unwrap_or(false),
                },
                "tool_result" => ContentBlock::ToolResult {
                    tool_use_id: block["tool_use_id"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                    content: block["content"].as_str().unwrap_or("").to_string(),
                    // 从落库的 `is_error` 字段还原。写入端负责写对；
                    // 旧数据没这个字段时按 `false`（正常返回）处理。
                    is_error: block["is_error"].as_bool().unwrap_or(false),
                },
                _ => continue,
            };
            content.push(cb);
        }
        // 合并连续同 role 消息，避免 LLM API 拒绝连续的 user/user 或 assistant/assistant
        if let Some(last) = result.last_mut().filter(|lm| lm.role == m.role) {
            last.content.extend(content);
        } else {
            result.push(AnthropicMessage {
                role: m.role.clone(),
                content,
            });
        }
    }

    result
}

