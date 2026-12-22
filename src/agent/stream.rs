use crate::models::agent_types::{ContentBlock, Delta, ErrorCode, SseData, SseEvent, TokenUsage};
use futures::StreamExt;
use serde_json::Value;

/// 一次流式调用跑完之后，调用方需要知道的全部信息。
///
/// `stop_reason` 从出参挪到返回值，是因为还要带一个 `had_error`：
/// 流读失败时我们既会发 `SseEvent::Error`、又会留下一个空的 `stop_reason`，
/// 光看 `stop_reason` 分不出「provider 明确没给结束标记」和「我们自己报错了」——
/// 而这两种情况该给用户的反馈完全不同（前者要「继续」，后者错误已经报过了）。
pub struct StreamOutcome {
    pub stop_reason: String,
    /// 流本身出过错（网络中断、SSE 解析失败等）。错误事件已经发给前端了。
    pub had_error: bool,
    /// 本次调用的 token 用量。provider 没报就是全 0 —— 「没拿到」，不是「没消耗」。
    pub usage: TokenUsage,
}

/// 消费 LLM SSE 流，解析 content block 并通过 tx 实时推给前端。
/// 结果写入 `all_content`，结束状态由返回值带回。
pub async fn collect_stream(
    mut stream: std::pin::Pin<Box<dyn futures::Stream<Item = Result<SseData, String>> + Send>>,
    all_content: &mut Vec<ContentBlock>,
    current_text: &mut String,
    tx: &crate::agent::hub::RunTx,
) -> StreamOutcome {
    let mut outcome = StreamOutcome {
        stop_reason: String::new(),
        had_error: false,
        usage: TokenUsage::default(),
    };

    loop {
        // 每读一条之前先看用户有没有点停止。被打断就当流「正常结束」：
        // 已收到的内容留在 `all_content` / `current_text` 里，上层照常落库，
        // 所以这里不改任何状态，直接退出循环。
        let event = tokio::select! {
            _ = tx.cancelled() => break,
            ev = stream.next() => match ev {
                Some(ev) => ev,
                None => break,
            },
        };

        match event {
            // `message_start` 的 usage 带了 input 与两个 cache 字段（output 那时还是 0）。
            // 这一支以前掉进 `Ok(_) => {}` 被吞掉 —— 用量就是在那里丢的。
            Ok(SseData::MessageStart { message }) => {
                outcome.usage.merge(&message.usage);
            }
            Ok(SseData::ContentBlockStart { content_block, .. }) => {
                match content_block.block_type.as_str() {
                    "text" => {
                        *current_text = content_block.text;
                    }
                    "thinking" => {
                        if !current_text.is_empty() {
                            all_content.push(ContentBlock::Text {
                                text: std::mem::take(current_text),
                            });
                        }
                        all_content.push(ContentBlock::Thinking {
                            thinking: String::new(),
                            signature: String::new(),
                        });
                    }
                    "tool_use" => {
                        if !current_text.is_empty() {
                            all_content.push(ContentBlock::Text {
                                text: std::mem::take(current_text),
                            });
                        }
                        all_content.push(ContentBlock::ToolUse {
                            id: content_block.id.clone(),
                            name: content_block.name.clone(),
                            input: content_block.input.clone(),
                            via_invoke: false,
                        });
                    }
                    _ => {}
                }
            }
            Ok(SseData::ContentBlockDelta { delta, .. }) => match delta {
                Delta::TextDelta { text } => {
                    current_text.push_str(&text);
                    let _ = tx.send(SseEvent::TextDelta { text }).await;
                }
                Delta::ThinkingDelta { thinking } => {
                    let _ = tx
                        .send(SseEvent::Thinking {
                            thinking: thinking.clone(),
                        })
                        .await;
                    if let Some(ContentBlock::Thinking { thinking: t, .. }) = all_content
                        .iter_mut()
                        .rev()
                        .find(|b| matches!(b, ContentBlock::Thinking { .. }))
                    {
                        t.push_str(&thinking);
                    }
                }
                Delta::SignatureDelta { signature } => {
                    if let Some(ContentBlock::Thinking { signature: s, .. }) = all_content
                        .iter_mut()
                        .rev()
                        .find(|b| matches!(b, ContentBlock::Thinking { .. }))
                    {
                        *s = signature;
                    }
                }
                Delta::Unknown => {}
                Delta::InputJsonDelta { partial_json } => {
                    if let Some(ContentBlock::ToolUse { input, .. }) = all_content
                        .iter_mut()
                        .rev()
                        .find(|b| matches!(b, ContentBlock::ToolUse { .. }))
                    {
                        if let Some(current) = input.as_str() {
                            let combined = format!("{current}{partial_json}");
                            if let Ok(parsed) = serde_json::from_str::<Value>(&combined) {
                                *input = parsed;
                            } else {
                                *input = serde_json::json!(combined);
                            }
                        } else if let Ok(parsed) = serde_json::from_str::<Value>(&partial_json) {
                            *input = parsed;
                        } else {
                            *input = serde_json::json!(partial_json);
                        }
                    }
                }
            },
            // 实测里这份 usage 是**完整快照**（input / cache / output 都带），
            // 而且 output_tokens 只在这里拿到 —— `message_start` 里那个恒为 0。
            Ok(SseData::MessageDelta { delta, usage }) => {
                outcome.stop_reason = delta.stop_reason.unwrap_or_default();
                if let Some(usage) = usage {
                    outcome.usage.merge(&usage);
                }
            }
            Ok(SseData::MessageStop) | Ok(SseData::Ping) | Ok(SseData::Unknown) => {}
            Ok(_) => {}
            Err(e) => {
                eprintln!("❌ [stream] 流错误: {e}");
                outcome.had_error = true;
                let _ = tx
                    .send(SseEvent::Error {
                        message: e,
                        code: Some(ErrorCode::Stream),
                    })
                    .await;
            }
        }
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::agent_types::TokenUsage;
    use futures::stream;

    // 下面两条是**逐字节抓下来的真实载荷**（DeepSeek 的 Anthropic 兼容层，
    // 第二次调用 —— prompt 命中缓存）。不要「顺手简化」成手写的形状：
    // 这个测试的价值就在于它钉住的是线上真实发生的格式，包括 service_tier
    // 这类我们用不上的字段 —— 一旦哪天 serde 因为多出来的字段整个解析失败，
    // 这里要第一个响。
    const MESSAGE_START_HIT: &str = r#"{"type":"message_start","message":{"id":"10f8df00-80d2-46b4-a15e-ce91ab7024b8","type":"message","role":"assistant","model":"deepseek-v4-pro","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":122,"cache_creation_input_tokens":0,"cache_read_input_tokens":128,"output_tokens":0,"service_tier":"standard"}}}"#;
    const MESSAGE_DELTA_HIT: &str = r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens","stop_sequence":null},"usage":{"input_tokens":122,"cache_creation_input_tokens":0,"cache_read_input_tokens":128,"output_tokens":16,"service_tier":"standard"}}"#;

    /// 把几条原始 SSE 载荷喂进 `collect_stream`，返回结束状态。
    async fn collect(payloads: &[&str]) -> StreamOutcome {
        // 真跑的时候事件会推给各连接，这里没有连接，起个 run 只为拿到发送端。
        let mgr =
            crate::agent::hub::RunManager::with_sessions(crate::agent::hub::SessionTable::new());
        let guard = mgr
            .start(std::sync::Arc::new(crate::agent::hub::SessionLive::new(
                uuid::Uuid::new_v4(),
            )))
            .unwrap();
        let tx = guard.tx();
        let events: Vec<Result<SseData, String>> = payloads
            .iter()
            .map(|p| serde_json::from_str::<SseData>(p).map_err(|e| e.to_string()))
            .collect();
        let mut all_content = Vec::new();
        let mut current_text = String::new();
        collect_stream(
            Box::pin(stream::iter(events)),
            &mut all_content,
            &mut current_text,
            &tx,
        )
        .await
    }

    #[tokio::test]
    async fn usage_comes_from_both_start_and_delta() {
        let outcome = collect(&[MESSAGE_START_HIT, MESSAGE_DELTA_HIT]).await;

        // input / cache 来自 message_start，output 只能来自 message_delta。
        // 任一支没接住，这里就是 0 —— 而 0 在界面上和「provider 没报」长得一样，
        // 静默少算，正是这次要修的病。
        assert_eq!(
            outcome.usage,
            TokenUsage {
                input_tokens: 122,
                output_tokens: 16,
                cache_read_input_tokens: 128,
                cache_creation_input_tokens: 0,
            }
        );
        assert_eq!(outcome.stop_reason, "max_tokens");
        assert!(!outcome.had_error);
    }

    #[tokio::test]
    async fn delta_without_usage_keeps_what_start_reported() {
        let delta = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#;
        let outcome = collect(&[MESSAGE_START_HIT, delta]).await;

        assert_eq!(outcome.usage.input_tokens, 122);
        assert_eq!(outcome.usage.cache_read_input_tokens, 128);
        assert_eq!(outcome.usage.output_tokens, 0);
    }

    #[tokio::test]
    async fn zero_filled_delta_usage_does_not_clobber_start() {
        // 有的 provider 会把字段报成 0 而不是省略。0 表示「没报」，不是
        // 「用了 0 个 token」—— 整体赋值会把 message_start 的值抹掉。
        let delta = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}"#;
        let outcome = collect(&[MESSAGE_START_HIT, delta]).await;

        assert_eq!(outcome.usage.input_tokens, 122);
        assert_eq!(outcome.usage.cache_read_input_tokens, 128);
    }

    #[tokio::test]
    async fn missing_usage_is_zero_not_an_error() {
        // 完全不报 usage 的 provider：全 0，但**不能**把流判成出错 ——
        // 那样会把回答一起丢掉。
        let start = r#"{"type":"message_start","message":{"id":"m","role":"assistant"}}"#;
        let outcome = collect(&[start]).await;

        assert_eq!(outcome.usage, TokenUsage::default());
        assert!(!outcome.had_error);
    }

    #[test]
    fn merge_keeps_non_zero_and_overwrites_monotonically() {
        let mut acc = TokenUsage {
            input_tokens: 122,
            output_tokens: 0,
            cache_read_input_tokens: 128,
            cache_creation_input_tokens: 0,
        };

        // 最终快照：output 补齐，input/cache 原样重复报一遍
        acc.merge(&TokenUsage {
            input_tokens: 122,
            output_tokens: 16,
            cache_read_input_tokens: 128,
            cache_creation_input_tokens: 0,
        });
        assert_eq!(acc.output_tokens, 16);
        assert_eq!(acc.input_tokens, 122);

        // 全 0 的快照不许抹掉已有值
        acc.merge(&TokenUsage::default());
        assert_eq!(acc.input_tokens, 122);
        assert_eq!(acc.cache_read_input_tokens, 128);
        assert_eq!(acc.output_tokens, 16);
    }
}
