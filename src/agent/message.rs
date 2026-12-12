use crate::models::agent_types::{AnthropicMessage, ContentBlock, ImageSource};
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
                    tool_use_id: block["tool_use_id"].as_str().unwrap_or("").to_string(),
                    content: block["content"].as_str().unwrap_or("").to_string(),
                    // 从落库的 `is_error` 字段还原。写入端负责写对；
                    // 旧数据没这个字段时按 `false`（正常返回）处理。
                    is_error: block["is_error"].as_bool().unwrap_or(false),
                },
                "image" => {
                    // 落库只有 asset_id，base64 现读现编码 —— 不把大块数据
                    // 塞进 DB 或常驻内存。文件丢了**不让整轮请求失败**：
                    // 一张图没了不该让整个会话死掉，插占位文本说明这里曾有图。
                    //
                    // 占位文本是必须的，不是可选的美化：Anthropic 要求 user
                    // 消息 content 非空，纯图片消息的图一旦丢了，合并后这条
                    // user 消息就变空，API 会直接 400。
                    let asset_id = block["asset_id"].as_str().unwrap_or("");
                    let media_type = block["media_type"].as_str().unwrap_or("image/png");
                    match crate::assets::read_base64(asset_id) {
                        Some(data) => ContentBlock::Image {
                            source: ImageSource::Base64 {
                                media_type: media_type.to_string(),
                                data,
                            },
                        },
                        None => {
                            eprintln!("⚠️ 图片素材缺失，已替换为占位文本：{asset_id}");
                            ContentBlock::Text {
                                text: "[图片已丢失]".to_string(),
                            }
                        }
                    }
                }
                _ => continue,
            };
            content.push(cb);
        }
        // 合并连续同 role 消息，避免 LLM API 拒绝连续的 user/user 或 assistant/assistant
        if let Some(last) = result.last_mut().filter(|lm| lm.role == m.role) {
            // user 消息合并时，`tool_result` 必须排在文本 / 图片块之前 ——
            // Anthropic 与 DeepSeek 兼容层都这么要求（见 `push_tool_results`）。
            // 落库里工具结果本来就是单独一行、时间上在后，直接 extend 会让它
            // 落到同一条消息的末尾，顺序就反了。
            if m.role == "user" && content.iter().any(is_tool_result_block) {
                let mut merged = content;
                merged.append(&mut last.content);
                last.content = merged;
            } else {
                last.content.extend(content);
            }
        } else {
            result.push(AnthropicMessage {
                role: m.role.clone(),
                content,
            });
        }
    }

    result
}

/// 是否是 `tool_result` 块。合并 user 消息时用它决定要不要前插。
fn is_tool_result_block(b: &ContentBlock) -> bool {
    matches!(b, ContentBlock::ToolResult { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn msg(role: &str, content: Vec<serde_json::Value>) -> Message {
        Message {
            id: Uuid::new_v4(),
            session_id: Uuid::nil(),
            role: role.into(),
            content,
            step_id: None,
            model_id: None,
            created_at: Utc::now(),
            input_tokens: 0,
            output_tokens: 0,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            action: None,
            compress_summary: None,
            summarize_text: None,
            branch: None,
        }
    }

    /// 图片出站要变成 base64 的 `Image` 块，且文本块保持相邻顺序。
    #[test]
    fn image_block_becomes_base64() {
        // 造一个最小可解码的 PNG 落盘，再按 asset_id 引用它。
        let png = {
            let img = image::RgbImage::from_pixel(16, 16, image::Rgb([255, 0, 0]));
            let mut buf = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            buf
        };
        let stored = crate::assets::store(&png).expect("落盘失败");

        let msgs = vec![msg(
            "user",
            vec![
                serde_json::json!({
                    "type": "image",
                    "asset_id": stored.asset_id,
                    "media_type": stored.media_type,
                    "w": stored.width,
                    "h": stored.height,
                }),
                serde_json::json!({"type": "text", "text": "这是什么"}),
            ],
        )];

        let out = convert_messages(&msgs);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].content.len(), 2);
        match &out[0].content[0] {
            ContentBlock::Image { source } => {
                let ImageSource::Base64 { media_type, data } = source;
                assert_eq!(media_type, "image/png");
                assert!(!data.is_empty(), "base64 内容不能为空");
            }
            other => panic!("首块应是图片，实际 {other:?}"),
        }
        assert!(matches!(&out[0].content[1], ContentBlock::Text { text } if text == "这是什么"));
    }

    /// 图文件丢了不能报错，要降级成占位文本 —— 否则那条 user 消息会变空，
    /// Anthropic 直接 400。
    #[test]
    fn missing_image_falls_back_to_placeholder() {
        let msgs = vec![msg(
            "user",
            vec![serde_json::json!({
                "type": "image",
                "asset_id": "00000000-0000-0000-0000-000000000000",
                "media_type": "image/png",
                "w": 10,
                "h": 10,
            })],
        )];
        let out = convert_messages(&msgs);
        assert_eq!(out.len(), 1);
        assert!(!out[0].content.is_empty(), "content 不能为空");
        assert!(
            matches!(&out[0].content[0], ContentBlock::Text { text } if text == "[图片已丢失]")
        );
    }

    /// 合并连续的 user 消息时，`tool_result` 必须在文本 / 图片块之前。
    ///
    /// 落库里工具结果单独成行、时间在后，直接 extend 会排到最后 —— 顺序违规，
    /// 请求被拒。这条测试钉住它。
    #[test]
    fn tool_result_precedes_text_when_merging_user_messages() {
        let msgs = vec![
            msg(
                "user",
                vec![serde_json::json!({"type": "text", "text": "看图"})],
            ),
            // 工具结果：单独一行 user 消息，会被合并进上一条
            msg(
                "user",
                vec![serde_json::json!({
                    "type": "tool_result",
                    "tool_use_id": "t1",
                    "content": "ok",
                })],
            ),
        ];

        let out = convert_messages(&msgs);
        assert_eq!(out.len(), 1, "两条 user 消息应合并成一条");
        assert!(
            matches!(&out[0].content[0], ContentBlock::ToolResult { .. }),
            "tool_result 必须排第一，实际是 {:?}",
            out[0].content[0]
        );
        assert!(matches!(&out[0].content[1], ContentBlock::Text { .. }));
    }
}
