//! 上下文预处理的配对层：`tool_use` ↔ `tool_result` 配对判据的唯一实现。

use crate::models::session::Message;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// 丢孤儿 `tool_result` 的唯一判据：`tool_use` 的 id 先出现过才认配对。
pub(super) fn drop_orphan_tool_results(msgs: &[Message], stage: &str) -> Vec<Message> {
    let mut known: HashSet<String> = HashSet::new();
    let mut out: Vec<Message> = Vec::with_capacity(msgs.len());

    for m in msgs {
        let mut content: Vec<Value> = Vec::with_capacity(m.content.len());
        for b in &m.content {
            match b["type"].as_str().unwrap_or("") {
                "tool_use" => {
                    if let Some(id) = b["id"].as_str() {
                        known.insert(id.to_string());
                    }
                    content.push(b.clone());
                }
                "tool_result" => {
                    let paired = b["tool_use_id"]
                        .as_str()
                        .map(|id| known.contains(id))
                        .unwrap_or(false);
                    if paired {
                        content.push(b.clone());
                    } else {
                        eprintln!(
                            "⚠️ [context] 丢弃孤儿 tool_result（{stage}）: tool_use_id={:?}",
                            b["tool_use_id"]
                        );
                    }
                }
                _ => content.push(b.clone()),
            }
        }
        if content.is_empty() && !m.content.is_empty() {
            continue;
        }
        out.push(Message {
            content,
            ..m.clone()
        });
    }
    out
}

/// 把纯 `tool_result` 的 user 消息重排回它配对的 `tool_use` 紧跟之后（并发执行时落库乱序）。
fn reorder_tool_results(msgs: &[Message]) -> Vec<Message> {
    // 一条 user 消息全是 tool_result 块吗？是的话返回它的 tool_use_id 列表。
    fn result_ids(m: &Message) -> Option<Vec<String>> {
        if m.role != "user" || m.content.is_empty() {
            return None;
        }
        m.content
            .iter()
            .map(|b| match b["type"].as_str() {
                Some("tool_result") => b["tool_use_id"].as_str().map(str::to_string),
                _ => None,
            })
            .collect()
    }

    // 1. 所有纯 result 的 user 消息，按 tool_use_id 归集（只摘能配对的，孤儿留给 prepare 丢）。
    let mut known_uses: HashSet<String> = HashSet::new();
    for m in msgs {
        if m.role != "assistant" {
            continue;
        }
        for b in &m.content {
            if b["type"] == "tool_use" {
                if let Some(id) = b["id"].as_str() {
                    known_uses.insert(id.to_string());
                }
            }
        }
    }

    let mut results: HashMap<String, (Value, Message)> = HashMap::new();
    // 被摘掉的「原消息下标」→ 留在原位（仅孤儿块）的消息
    let mut leftover: HashMap<usize, Message> = HashMap::new();
    let mut displaced: HashSet<usize> = HashSet::new();

    for (i, m) in msgs.iter().enumerate() {
        let Some(ids) = result_ids(m) else { continue };
        let mut rest: Vec<Value> = Vec::new();
        for (b, id) in m.content.iter().zip(ids) {
            if known_uses.contains(&id) {
                results.entry(id).or_insert((b.clone(), m.clone()));
            } else {
                rest.push(b.clone());
            }
        }
        if rest.len() == m.content.len() {
            continue; // 全是孤儿 → 整条不动
        }
        displaced.insert(i);
        if !rest.is_empty() {
            leftover.insert(
                i,
                Message {
                    content: rest,
                    ..m.clone()
                },
            );
        }
    }
    if displaced.is_empty() {
        return msgs.to_vec();
    }

    // 2. 原序重建：带 tool_use 的 assistant 后面紧跟一条 user（它名下的 results）。
    let mut out: Vec<Message> = Vec::with_capacity(msgs.len());

    for (i, m) in msgs.iter().enumerate() {
        if displaced.contains(&i) {
            // 原位置上若有孤儿块，留着（第一趟 prepare 会丢并告警）
            if let Some(r) = leftover.remove(&i) {
                out.push(r);
            }
            continue;
        }
        out.push(m.clone());

        let use_ids: Vec<String> = m
            .content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .filter_map(|b| b["id"].as_str().map(str::to_string))
            .collect();
        if use_ids.is_empty() {
            continue;
        }

        let mut blocks: Vec<Value> = Vec::new();
        let mut template: Option<&Message> = None;
        for id in &use_ids {
            if let Some((b, src)) = results.get(id) {
                blocks.push(b.clone());
                template.get_or_insert(src);
            }
        }
        if let Some(src) = template {
            out.push(Message {
                content: blocks,
                ..src.clone()
            });
        }
    }

    out
}

/// 渲染前预处理：重排 result 归位 → 丢孤儿 → result 继承 tool_use 的 action 标记。
pub(super) fn prepare(msgs: &[Message]) -> Vec<Message> {
    let msgs = reorder_tool_results(msgs);
    let fresh = drop_orphan_tool_results(&msgs, "prepare");

    let mut use_at: HashMap<String, usize> = HashMap::new();
    for (i, m) in fresh.iter().enumerate() {
        for b in &m.content {
            if b["type"] == "tool_use" {
                if let Some(id) = b["id"].as_str() {
                    use_at.insert(id.to_string(), i);
                }
            }
        }
    }

    fresh
        .iter()
        .enumerate()
        .map(|(_, m)| {
            // 只看整条都是 tool_result 的（混了 text 的是用户输入，不盖）。
            let results: Vec<&str> = m
                .content
                .iter()
                .filter(|b| b["type"] == "tool_result")
                .filter_map(|b| b["tool_use_id"].as_str())
                .collect();
            if results.is_empty() || results.len() != m.content.len() {
                return m.clone();
            }
            let inherited = results
                .iter()
                .filter_map(|id| use_at.get(*id))
                .filter_map(|&u| fresh[u].action.as_deref())
                .next()
                .map(|s| s.to_string());
            if inherited.is_none() || m.action == inherited {
                return m.clone();
            }
            Message {
                action: inherited,
                ..m.clone()
            }
        })
        .collect()
}

/// 合成一条助手文本消息（简写产物），继承锚点消息的会话/分支信息。
pub(super) fn synthetic_text_message(anchor: &Message, text: String) -> Message {
    Message {
        id: anchor.id,
        session_id: anchor.session_id,
        role: "assistant".to_string(),
        content: vec![serde_json::json!({ "type": "text", "text": text })],
        step_id: anchor.step_id,
        model_id: None,
        created_at: anchor.created_at,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        action: None,
        summarize_text: None,
        branch: anchor.branch,
    }
}
