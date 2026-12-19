use crate::models::agent_types::{
    AnthropicMessage, ContentBlock, ImageSource, TOutputBlock, ToolResultContent,
};
use crate::models::session::Message;

/// 把 DB 原始消息转成 Anthropic 消息列表：JSON 转换 + 合并连续同 role。
/// 这是纯函数 —— 供「应用视图」后对筛选结果的转换使用。
///
/// `vision`：本轮模型是否吃图。**不支持时把图片块换成 `[图片]` 文字占位**，
/// 而不是拒绝整轮请求 —— 一个只能看图的老会话，换个纯文本模型就整个不能用
/// 太粗暴了；降级之后模型至少知道「这轮里有张图」。
pub(super) fn convert_messages(msgs: &[Message], vision: bool) -> Vec<AnthropicMessage> {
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
                    content: restore_tool_result_content(block, vision),
                    // 从落库的 `is_error` 字段还原。写入端负责写对；
                    // 旧数据没这个字段时按 `false`（正常返回）处理。
                    is_error: block["is_error"].as_bool().unwrap_or(false),
                },
                "image" => {
                    // 落库只有 asset_id，base64 现读现编码 —— 不把大块数据
                    // 塞进 DB 或常驻内存。
                    //
                    // 占位文本是必须的，不是可选的美化：Anthropic 要求 user
                    // 消息 content 非空，纯图片消息的图一旦丢了，合并后这条
                    // user 消息就变空，API 会直接 400。
                    if !vision {
                        // 模型吃不下图：换成文字占位。留着块会整轮 400。
                        ContentBlock::Text {
                            text: "[图片]".to_string(),
                        }
                    } else {
                        match inflate_image_source(block) {
                            Some(source) => ContentBlock::Image { source },
                            None => ContentBlock::Text {
                                text: "[图片已丢失]".to_string(),
                            },
                        }
                    }
                }
                _ => continue,
            };
            content.push(cb);
        }
        // 合并连续同 role 消息，避免 LLM API 拒绝连续的 user/user 或 assistant/assistant
        if let Some(last) = result.last_mut().filter(|lm| lm.role == m.role) {
            // 合并处插分隔，让模型看出这是两段内容（不合并时不插）
            let sep = ContentBlock::Text {
                text: "\n-- 消息合并分隔符\n".to_string(),
            };
            // user 消息合并时，`tool_result` 必须排在文本 / 图片块之前 ——
            // Anthropic 与 DeepSeek 兼容层都这么要求（见 `push_tool_results`）。
            // 落库里工具结果本来就是单独一行、时间上在后，直接 extend 会让它
            // 落到同一条消息的末尾，顺序就反了。
            if m.role == "user" && content.iter().any(is_tool_result_block) {
                let mut merged = content;
                merged.append(&mut last.content);
                last.content = merged;
            } else {
                last.content.push(sep);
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

/// 还原落库的 `tool_result.content`。
///
/// 两种形态并存，必须都认：
/// - **字符串**：绝大多数工具，以及所有历史数据（那时 `content` 就是 `String`）。
/// - **块数组**：带图片的工具结果（`fs.read_image`）。数组里是
///   `{type:text,text}` / `{type:image,asset_id,media_type,w,h}`。
///
/// 图片与用户发的图**同一形状**：库里只有 asset_id，这里读文件编码成 base64 ——
/// 与 `convert_messages` 的 `"image"` 分支同一套逻辑，出站格式才符合 API 要求。
///
/// 图片文件缺失时退回 `[图片已丢失]` 文本块，理由同 `"image"` 分支：`tool_result`
/// 不能是空数组，否则请求被拒。
///
/// 其它任何形状（null、对象、缺字段）一律当空文本 —— 宁可给模型一个空结果，
/// 也不要因为一条历史脏数据让整轮请求失败。
fn restore_tool_result_content(block: &serde_json::Value, vision: bool) -> ToolResultContent {
    let Some(v) = block.get("content") else {
        return ToolResultContent::Text(String::new());
    };
    if let Some(s) = v.as_str() {
        return ToolResultContent::Text(s.to_string());
    }
    if let Some(arr) = v.as_array() {
        let mut out = Vec::with_capacity(arr.len());
        for b in arr {
            match b["type"].as_str().unwrap_or("") {
                "text" => out.push(TOutputBlock::Text {
                    text: b["text"].as_str().unwrap_or("").to_string(),
                }),
                "image" => {
                    if !vision {
                        // 同 `"image"` 分支：留图会整轮 400，换文字占位。
                        out.push(TOutputBlock::Text {
                            text: "[图片]".to_string(),
                        });
                        continue;
                    }
                    let asset_id = b["asset_id"].as_str().unwrap_or("");
                    match inflate_image_source(b) {
                        Some(source) => out.push(TOutputBlock::Image { source }),
                        None => {
                            eprintln!("⚠️ 工具结果里的图片缺失：{asset_id}");
                            out.push(TOutputBlock::Text {
                                text: "[图片已丢失]".to_string(),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        if out.is_empty() {
            return ToolResultContent::Text(String::new());
        }
        return ToolResultContent::Blocks(out);
    }
    ToolResultContent::Text(String::new())
}

/// 落库的图片块（`{type:image, asset_id, media_type, ...}`）→ 出站的 `ImageSource`。
///
/// 图片有两种落点 —— 用户消息自身的 `image` 块、`tool_result` 里的块数组 ——
/// 两者的读法完全一样，所以只此一份。文件缺失时返回 `None`，由调用方插占位文本。
///
/// 返回 `ImageSource` 而不是某个具体的块类型，是因为上层要把它塞进
/// 不同的块（`ContentBlock::Image` / `TOutputBlock::Image`）—— 它们内部的
/// `source` 是同一个形状。
fn inflate_image_source(block: &serde_json::Value) -> Option<ImageSource> {
    let asset_id = block["asset_id"].as_str().unwrap_or("");
    let media_type = block["media_type"].as_str().unwrap_or("image/png");
    Some(ImageSource::Base64 {
        media_type: media_type.to_string(),
        data: crate::assets::read_base64(asset_id)?,
    })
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

        let out = convert_messages(&msgs, true);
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
        let out = convert_messages(&msgs, true);
        assert_eq!(out.len(), 1);
        assert!(!out[0].content.is_empty(), "content 不能为空");
        assert!(
            matches!(&out[0].content[0], ContentBlock::Text { text } if text == "[图片已丢失]")
        );
    }

    /// 模型吃不下图时，图片块要降级成 `[图片]` 文字，**不是**留着导致 400。
    ///
    /// 这条守住「兼容」这个取向：一个发过图的会话换个纯文本模型还得能用，
    /// 而不是被一句「请切换到支持视觉的模型」顶回来。
    #[test]
    fn images_degrade_to_text_when_model_lacks_vision() {
        let png = {
            let img = image::RgbImage::from_pixel(8, 8, image::Rgb([0, 255, 0]));
            let mut buf = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            buf
        };
        let stored = crate::assets::store(&png).expect("落盘失败");

        let msgs = vec![
            // 用户直接发的图
            msg(
                "user",
                vec![serde_json::json!({
                    "type": "image", "asset_id": stored.asset_id,
                    "media_type": stored.media_type, "w": 8, "h": 8,
                })],
            ),
            // 工具结果里的图
            msg(
                "user",
                vec![serde_json::json!({
                    "type": "tool_result", "tool_use_id": "t1",
                    "content": [
                        {"type": "text", "text": "图片 a.png"},
                        {"type": "image", "asset_id": stored.asset_id,
                         "media_type": stored.media_type, "w": 8, "h": 8},
                    ],
                })],
            ),
        ];

        let out = convert_messages(&msgs, false);

        // 两条 user 会被合并成一条（同 role 合并），所以往整条里找。
        let blocks = &out[0].content;
        assert!(
            blocks
                .iter()
                .all(|b| !matches!(b, ContentBlock::Image { .. })),
            "无视觉模型不该收到 Image 块"
        );

        // tool_result 里的图同样换成文字块
        let ContentBlock::ToolResult { content, .. } = blocks
            .iter()
            .find(|b| matches!(b, ContentBlock::ToolResult { .. }))
            .expect("应有一条 tool_result")
        else {
            unreachable!()
        };
        let ToolResultContent::Blocks(inner) = content else {
            panic!("有文字块，应保持 Blocks 形态");
        };
        assert!(
            inner
                .iter()
                .all(|b| !matches!(b, TOutputBlock::Image { .. })),
            "tool_result 里也不该有图"
        );
        assert!(
            inner
                .iter()
                .any(|b| matches!(b, TOutputBlock::Text { text } if text == "[图片]")),
            "应替换成 [图片] 占位"
        );
    }

    /// **带图的 tool_result 往返**：落库是 asset_id，出站必须是 base64。
    /// 同时确认有视觉的模型**不会**被误降级。
    ///
    /// 这条钉住整个设计的关键分界 —— 同一个东西两个形态，混淆了就是
    /// 「库里存 base64」（膨胀）或「请求里发 asset_id」（API 拒绝）。
    #[test]
    fn tool_result_blocks_inflate_asset_id_to_base64() {
        let png = {
            let img = image::RgbImage::from_pixel(8, 8, image::Rgb([0, 255, 0]));
            let mut buf = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            buf
        };
        let stored = crate::assets::store(&png).expect("落盘失败");

        // 库里就是这个形状：asset_id，没有 base64
        let msgs = vec![msg(
            "user",
            vec![serde_json::json!({
                "type": "tool_result",
                "tool_use_id": "t1",
                "content": [
                    {"type": "text", "text": "图片 a.png，8×8"},
                    {"type": "image", "asset_id": stored.asset_id,
                     "media_type": stored.media_type, "w": 8, "h": 8},
                ],
            })],
        )];

        let out = convert_messages(&msgs, true);
        let ContentBlock::ToolResult { content, .. } = &out[0].content[0] else {
            panic!("应是 tool_result，实际 {:?}", out[0].content[0]);
        };
        let ToolResultContent::Blocks(blocks) = content else {
            panic!("有图的结果必须是块数组");
        };
        assert_eq!(blocks.len(), 2);
        assert!(
            matches!(&blocks[0], TOutputBlock::Text { text } if text.contains("8×8")),
            "文本块要保留"
        );
        match &blocks[1] {
            TOutputBlock::Image { source } => {
                let ImageSource::Base64 { media_type, data } = source;
                assert_eq!(media_type, "image/png");
                assert!(!data.is_empty(), "出站必须是 base64，不能是空");
            }
            _ => panic!("第二块应是图片"),
        }
    }

    /// 纯文本结果（老数据、以及所有不带图的工具）仍走 `Text`，不能变成块数组。
    #[test]
    fn plain_tool_result_stays_text() {
        let msgs = vec![msg(
            "user",
            vec![serde_json::json!({
                "type": "tool_result",
                "tool_use_id": "t1",
                "content": "ok",
            })],
        )];
        let out = convert_messages(&msgs, true);
        let ContentBlock::ToolResult { content, .. } = &out[0].content[0] else {
            panic!("应是 tool_result");
        };
        assert!(matches!(content, ToolResultContent::Text(s) if s == "ok"));
    }

    /// 工具结果里的图**文件丢了**也不能让 content 变空 —— 那会让请求被拒。
    #[test]
    fn lost_tool_image_becomes_placeholder() {
        let msgs = vec![msg(
            "user",
            vec![serde_json::json!({
                "type": "tool_result",
                "tool_use_id": "t1",
                "content": [
                    {"type": "image", "asset_id": "00000000-0000-0000-0000-000000000000",
                     "media_type": "image/png", "w": 8, "h": 8},
                ],
            })],
        )];
        let out = convert_messages(&msgs, true);
        let ContentBlock::ToolResult { content, .. } = &out[0].content[0] else {
            panic!("应是 tool_result");
        };
        let ToolResultContent::Blocks(blocks) = content else {
            panic!("占位文本也要在块数组里");
        };
        assert!(
            matches!(&blocks[0], TOutputBlock::Text { text } if text.contains("图片已丢失")),
            "缺图要有占位说明"
        );
    }

    /// 脏数据（content 是 null / 对象）当空文本，不能让整轮请求失败。
    #[test]
    fn malformed_tool_content_degrades_to_empty() {
        for bad in [
            serde_json::json!({ "type": "tool_result", "tool_use_id": "t1" }),
            serde_json::json!({ "type": "tool_result", "tool_use_id": "t1", "content": null }),
            serde_json::json!({ "type": "tool_result", "tool_use_id": "t1", "content": {"x": 1} }),
        ] {
            let out = convert_messages(&[msg("user", vec![bad])], true);
            let ContentBlock::ToolResult { content, .. } = &out[0].content[0] else {
                panic!("应是 tool_result");
            };
            assert!(
                matches!(content, ToolResultContent::Text(s) if s.is_empty()),
                "脏数据应降级成空文本，实际 {content:?}"
            );
        }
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

        let out = convert_messages(&msgs, true);
        assert_eq!(out.len(), 1, "两条 user 消息应合并成一条");
        assert!(
            matches!(&out[0].content[0], ContentBlock::ToolResult { .. }),
            "tool_result 必须排第一，实际是 {:?}",
            out[0].content[0]
        );
        assert!(matches!(&out[0].content[1], ContentBlock::Text { .. }));
    }
}
