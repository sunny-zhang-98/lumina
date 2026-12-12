use crate::models::agent_types::AnthropicMessage;
use crate::models::session::Message;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::message::convert_messages;

/// 一轮对话的跨度：锚点（用户输入 id）+ 该轮覆盖的所有 DB 消息 id（按序，含锚点自己）。
#[derive(Debug)]
pub(super) struct TurnSpan {
    pub(super) anchor_id: Uuid,
    pub(super) db_ids: Vec<Uuid>,
}

/// 把 DB 原始消息按「用户输入」切成轮。
///
/// 规则：`role == "user"` 且 content 里含 `text` 块（而非纯 tool_result）的消息
/// 就是一条用户输入，它开启新的一轮；之后所有消息（assistant、tool_result）都归
/// 入当前轮，直到下一条用户输入。
pub(super) fn split_turns(msgs: &[Message]) -> Vec<TurnSpan> {
    let mut turns: Vec<TurnSpan> = Vec::new();
    let mut current: Option<TurnSpan> = None;

    for m in msgs {
        let is_user_input = m.role == "user" && m.content.iter().any(|b| b["type"] == "text");
        if is_user_input {
            if let Some(t) = current.take() {
                turns.push(t);
            }
            current = Some(TurnSpan {
                anchor_id: m.id,
                db_ids: vec![m.id],
            });
        } else if let Some(t) = current.as_mut() {
            t.db_ids.push(m.id);
        } else {
            // 理论上第一条消息必是用户输入（对话从提问开始）。真遇到异常数据，
            // 归入一个以该消息为锚点的轮，保证不丢消息。
            current = Some(TurnSpan {
                anchor_id: m.id,
                db_ids: vec![m.id],
            });
        }
    }
    if let Some(t) = current {
        turns.push(t);
    }
    turns
}

/// 轮概览：给「上下文视图」弹窗的轮列表做参考信息。
/// 每轮给轮次编号 + anchor_id + 文本预览 + 工具调用数 + token 合计。
#[derive(Debug, Clone, serde::Serialize)]
pub struct TurnSummary {
    /// 第几轮（1-based，绝对编号，与窗口边界同一套口径）。
    pub turn_no: i32,
    pub anchor_id: Uuid,
    pub preview: String,
    pub tool_count: usize,
    pub tokens: i64,
}

/// 把 DB 原始消息按轮切分后，汇总每轮的工具调用数与 token 合计。
///
/// token 口径与 [`context_token_estimate`] 一致：按该轮**自身内容文本**估算
/// （[`estimate_message_tokens`]）。刻意**不用** messages 的 usage 字段 ——
/// `input_tokens` 是「那一次 LLM 调用整个上下文」的量，逐条累加会把历史
/// 重复计很多遍（越靠后的轮越夸张），这正是这一列曾经算错的原因。
pub fn turn_summaries(msgs: &[Message]) -> Vec<TurnSummary> {
    let by_id: HashMap<Uuid, &Message> = msgs.iter().map(|m| (m.id, m)).collect();
    let mut out = Vec::new();

    for (idx, t) in split_turns(msgs).iter().enumerate() {
        let mut preview = String::new();
        let mut tool_count = 0usize;
        let mut tokens: i64 = 0;

        for id in &t.db_ids {
            let Some(m) = by_id.get(id) else { continue };
            tokens += estimate_message_tokens(m) + estimate_image_tokens(m);
            for b in &m.content {
                match b["type"].as_str().unwrap_or("") {
                    "tool_use" => tool_count += 1,
                    "text" if preview.is_empty() && m.role == "user" => {
                        preview = b["text"].as_str().unwrap_or("").chars().take(60).collect();
                    }
                    _ => {}
                }
            }
        }

        out.push(TurnSummary {
            turn_no: idx as i32 + 1,
            anchor_id: t.anchor_id,
            preview,
            tool_count,
            tokens,
        });
    }
    out
}

/// 应用窗口裁剪 + 消息标记，把 DB 原始消息转成喂 LLM 的消息列表。
///
/// 规则（见 `plan/多视图融合进消息轮.md`）：
/// - 锚点（用户输入）的 action 决定整轮基调；助手消息自己的 action 只覆盖自身。
/// - 助手 NULL 跟随锚点；助手 keep 能对抗锚点 exclude（自保）。
/// - 锚点 NULL 走窗口默认：轮次 ≤ `win_from` 排除 / ≤ `win_summarize` 简写 / 之后保留原文。
///   窗口按**绝对轮次**（1-based）算，不随新轮次滑动，历史前缀才稳定、缓存才命中。
pub(super) fn apply_actions(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
) -> Vec<AnthropicMessage> {
    convert_messages(&render_messages(msgs, win_from, win_summarize, registry))
}

/// 一轮的最终处置。**判定只在这里做**，渲染与「上下文视图」都调它，不各写一份。
enum TurnDisposition {
    /// 整轮保留原文。
    Keep,
    /// 整轮排除。
    Exclude,
    /// 整轮压成一条文本（窗口简写层）。
    Summarize(String),
    /// 整轮压成一条文本（锚点标了 compress / summarize 且文本已就绪）。
    Digest(String),
}

/// 判定一轮怎么处置（窗口距离 + 锚点标记）。见 [`apply_actions`] 的规则说明。
fn disposition(
    anchor: &Message,
    turn_no: i32,
    win_from: i32,
    win_summarize: i32,
    turn_msgs: &[Message],
    registry: &ToolRegistry,
) -> TurnDisposition {
    match anchor.action.as_deref() {
        Some("keep") => TurnDisposition::Keep,
        Some("exclude") => TurnDisposition::Exclude,
        Some("compress") => match anchor.compress_summary.as_deref().filter(|s| !s.is_empty()) {
            Some(text) => TurnDisposition::Digest(text.to_string()),
            None => TurnDisposition::Keep,
        },
        Some("summarize") => match anchor.summarize_text.as_deref().filter(|s| !s.is_empty()) {
            Some(text) => TurnDisposition::Digest(text.to_string()),
            // 与窗口简写同一条路：标记只写 action，文本在渲染时现算（不写库、不排队）
            None => TurnDisposition::Summarize(summarize_turn(turn_msgs, registry)),
        },
        None => {
            if turn_no <= win_from {
                TurnDisposition::Exclude
            } else if turn_no <= win_summarize {
                TurnDisposition::Summarize(summarize_turn(turn_msgs, registry))
            } else {
                TurnDisposition::Keep
            }
        }
        _ => TurnDisposition::Keep,
    }
}

/// 渲染（窗口 + 标记 + 清洗）后的消息列表，未转成 AnthropicMessage。
/// 供 `apply_actions` 与 token 估算共用。
fn render_messages(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
) -> Vec<Message> {
    let by_id: HashMap<Uuid, &Message> = msgs.iter().map(|m| (m.id, m)).collect();
    let turns = split_turns(msgs);
    let mut out: Vec<Message> = Vec::new();

    for (idx, t) in turns.iter().enumerate() {
        let turn_no = idx as i32 + 1;
        let Some(anchor) = by_id.get(&t.anchor_id) else {
            continue;
        };
        let turn_msgs = collect_turn(t, &by_id);
        match disposition(
            anchor,
            turn_no,
            win_from,
            win_summarize,
            &turn_msgs,
            registry,
        ) {
            TurnDisposition::Keep => render_keep(&mut out, t, &by_id),
            TurnDisposition::Exclude => render_exclude(&mut out, t, &by_id),
            TurnDisposition::Summarize(text) | TurnDisposition::Digest(text) => {
                out.push(synthetic_text_message(anchor, text))
            }
        }
    }
    clean_tool_pairs(out)
}

/// 整轮保留原文；助手消息自己的 action 可覆盖（NULL 跟随锚点 = 保留）。
fn render_keep(out: &mut Vec<Message>, t: &TurnSpan, by_id: &HashMap<Uuid, &Message>) {
    for id in &t.db_ids {
        let Some(m) = by_id.get(id) else { continue };
        if m.role == "assistant" {
            match m.action.as_deref() {
                Some("exclude") => {}
                Some("compress") => match m.compress_summary.as_deref().filter(|s| !s.is_empty()) {
                    Some(text) => out.push(synthetic_text_message(m, text.to_string())),
                    None => out.push((*m).clone()),
                },
                Some("summarize") => match m.summarize_text.as_deref().filter(|s| !s.is_empty()) {
                    Some(text) => out.push(synthetic_text_message(m, text.to_string())),
                    None => out.push((*m).clone()),
                },
                _ => out.push((*m).clone()),
            }
        } else {
            out.push((*m).clone());
        }
    }
}

/// 整轮排除；助手消息 keep 可自保。
/// 助手自身标了 `keep` —— 能在锚点被排除时「自保」。
fn is_self_keep(m: &Message) -> bool {
    m.role == "assistant" && m.action.as_deref() == Some("keep")
}

/// 上下文视图的一条：这次真正喂给模型的内容。
#[derive(Debug, Clone, serde::Serialize)]
pub struct ContextEntry {
    /// 对应的原消息 id。合成消息（简写 / 摘要）= 它所在轮的锚点 id。
    pub id: Uuid,
    /// `original` / `summarize` / `compress`。
    pub kind: String,
    /// `original` 时为空，其余是合成出来的文本。
    pub text: String,
}

/// 「这次到底喂了什么」—— 前端「只看未排除」照它渲染。
///
/// 与 [`render_messages`] 共用 [`disposition`] 判定，所以看到的 == 喂进去的：
/// 简写 / 压缩的轮显示成**一条合成的只读消息**，而不是原消息，也不会出现
/// 「用户消息留着、助手消息全没了」。
pub fn context_entries(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
) -> Vec<ContextEntry> {
    let by_id: HashMap<Uuid, &Message> = msgs.iter().map(|m| (m.id, m)).collect();
    let turns = split_turns(msgs);
    let mut out: Vec<ContextEntry> = Vec::new();

    let original = |id: Uuid| ContextEntry {
        id,
        kind: "original".to_string(),
        text: String::new(),
    };

    for (idx, t) in turns.iter().enumerate() {
        let turn_no = idx as i32 + 1;
        let Some(anchor) = by_id.get(&t.anchor_id) else {
            continue;
        };
        let turn_msgs = collect_turn(t, &by_id);
        match disposition(
            anchor,
            turn_no,
            win_from,
            win_summarize,
            &turn_msgs,
            registry,
        ) {
            TurnDisposition::Keep => {
                for id in &t.db_ids {
                    let Some(m) = by_id.get(id) else { continue };
                    // 助手自身的标记可覆盖：exclude 丢掉，compress/summarize
                    // 换成一条摘要（与 `render_keep` 逐条对齐）。
                    if m.role == "assistant" {
                        match m.action.as_deref() {
                            Some("exclude") => continue,
                            Some("compress") => {
                                if let Some(t) =
                                    m.compress_summary.as_deref().filter(|s| !s.is_empty())
                                {
                                    out.push(ContextEntry {
                                        id: *id,
                                        kind: "compress".to_string(),
                                        text: t.to_string(),
                                    });
                                    continue;
                                }
                            }
                            Some("summarize") => {
                                if let Some(t) =
                                    m.summarize_text.as_deref().filter(|s| !s.is_empty())
                                {
                                    out.push(ContextEntry {
                                        id: *id,
                                        kind: "summarize".to_string(),
                                        text: t.to_string(),
                                    });
                                    continue;
                                }
                            }
                            _ => {}
                        }
                    }
                    out.push(original(*id));
                }
            }
            TurnDisposition::Exclude => {
                for id in &t.db_ids {
                    if by_id.get(id).map(|m| is_self_keep(m)).unwrap_or(false) {
                        out.push(original(*id));
                    }
                }
            }
            TurnDisposition::Summarize(text) => out.push(ContextEntry {
                id: anchor.id,
                kind: "summarize".to_string(),
                text,
            }),
            TurnDisposition::Digest(text) => {
                let kind = if anchor.action.as_deref() == Some("compress") {
                    "compress"
                } else {
                    "summarize"
                };
                out.push(ContextEntry {
                    id: anchor.id,
                    kind: kind.to_string(),
                    text,
                });
            }
        }
    }
    out
}

fn render_exclude(out: &mut Vec<Message>, t: &TurnSpan, by_id: &HashMap<Uuid, &Message>) {
    for id in &t.db_ids {
        let Some(m) = by_id.get(id) else { continue };
        if is_self_keep(m) {
            out.push((*m).clone());
        }
    }
}

/// 取一轮的所有消息（按序克隆）。
fn collect_turn(t: &TurnSpan, by_id: &HashMap<Uuid, &Message>) -> Vec<Message> {
    t.db_ids
        .iter()
        .filter_map(|id| by_id.get(id).map(|m| (*m).clone()))
        .collect()
}

/// 助手文本的首尾截断长度：开头 / 结尾各取这么多字。
const ASSISTANT_EDGE: usize = 200;

/// 把一轮消息压成一段「工具简写」文本（summarize 动作 / 窗口简写层）。
///
/// 纯规则变换，不调模型：留完整的用户意图、调用了哪些工具（按工具的
/// `params_text` 渲染成一句人话），以及助手首个文本的开头与结尾各一段。
fn summarize_turn(msgs: &[Message], registry: &ToolRegistry) -> String {
    let mut intent = String::new();
    let mut tools: Vec<String> = Vec::new();
    let mut reply = String::new();

    for m in msgs {
        for b in &m.content {
            match b["type"].as_str().unwrap_or("") {
                "text" => {
                    if intent.is_empty() && m.role == "user" {
                        intent = b["text"].as_str().unwrap_or("").to_string();
                    } else if reply.is_empty() && m.role == "assistant" {
                        reply = b["text"].as_str().unwrap_or("").to_string();
                    }
                }
                // 用户只发了图没配文字时，`intent` 会一直是空的 ——
                // 整个简写就只剩工具和回复，用户意图丢了。用占位补上。
                "image" => {
                    if intent.is_empty() && m.role == "user" {
                        intent = "[图片]".to_string();
                    }
                }
                "tool_use" => {
                    let api = b["name"].as_str().unwrap_or("");
                    let input = &b["input"];
                    tools.push(render_tool_call(registry, api, input));
                }
                "tool_result" => {}
                _ => {}
            }
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if !intent.is_empty() {
        parts.push(format!("用户：{intent}"));
    }
    if !tools.is_empty() {
        parts.push(format!("调用：\n{}", tools.join("\n")));
    }
    if !reply.is_empty() {
        parts.push(format!("助手：{}", head_tail(&reply)));
    }
    parts.join("\n")
}

/// 一次工具调用压成一行：`fs.read_file: 读取 src/main.rs`。
///
/// 前缀是 **API 名**（下划线，和 `tool_use` 里写的、`tool_list` 报的同一套）。
/// 模板取工具自己的 `params_text`，语法与前端 `toolTemplate.ts` 同源
/// （`{{ var }}` + `{% if var %}`）；没有模板或渲染失败就只留工具名。
fn render_tool_call(registry: &ToolRegistry, api_name: &str, input: &Value) -> String {
    let Some(tool) = registry.lookup_by_api_name(api_name) else {
        return api_name.to_string();
    };
    let template = &tool.def().params_text;
    if template.trim().is_empty() {
        return api_name.to_string();
    }
    match render_params_text(template, input) {
        Some(s) if !s.trim().is_empty() => format!("{api_name}: {}", s.trim()),
        _ => api_name.to_string(),
    }
}

/// 用 tera 渲染 `params_text`。模板写错不该让整轮简写失败，出错就退回工具名。
fn render_params_text(template: &str, input: &Value) -> Option<String> {
    let mut ctx = tera::Context::new();
    if let Some(obj) = input.as_object() {
        for (k, v) in obj {
            ctx.insert(k, v);
        }
    }
    tera::Tera::one_off(template, &ctx, false).ok()
}

/// 取文本首尾各 `ASSISTANT_EDGE` 字，中间省略；不够长则原样返回。
fn head_tail(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= ASSISTANT_EDGE * 2 {
        return text.to_string();
    }
    let head: String = chars[..ASSISTANT_EDGE].iter().collect();
    let tail: String = chars[chars.len() - ASSISTANT_EDGE..].iter().collect();
    format!("{head}…{tail}")
}

/// 清洗孤立的 tool_use / tool_result：删掉没有对应配对的块。
/// 裁剪后可能出现「tool_use 留了、tool_result 被排除」（或反过来），
/// 这些孤立块会让 LLM 困惑，这里按 id 配对过滤。
fn clean_tool_pairs(msgs: Vec<Message>) -> Vec<Message> {
    let mut use_ids: HashSet<String> = HashSet::new();
    let mut result_ids: HashSet<String> = HashSet::new();
    for m in &msgs {
        for b in &m.content {
            match b["type"].as_str().unwrap_or("") {
                "tool_use" => {
                    if let Some(id) = b["id"].as_str() {
                        use_ids.insert(id.to_string());
                    }
                }
                "tool_result" => {
                    if let Some(id) = b["tool_use_id"].as_str() {
                        result_ids.insert(id.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    msgs.into_iter()
        .filter_map(|m| {
            let blocks: Vec<serde_json::Value> = m
                .content
                .into_iter()
                .filter(|b| match b["type"].as_str().unwrap_or("") {
                    "tool_use" => b["id"]
                        .as_str()
                        .map(|id| result_ids.contains(id))
                        .unwrap_or(false),
                    "tool_result" => b["tool_use_id"]
                        .as_str()
                        .map(|id| use_ids.contains(id))
                        .unwrap_or(false),
                    _ => true,
                })
                .collect();
            if blocks.is_empty() {
                None
            } else {
                Some(Message {
                    content: blocks,
                    ..m
                })
            }
        })
        .collect()
}

/// 合成一条 `user` 文本消息，继承锚点消息的会话/角色/分支信息。
/// 用于压缩摘要、工具简写这类「把一轮替换成一段文本」的场合。
fn synthetic_text_message(anchor: &Message, text: String) -> Message {
    Message {
        id: anchor.id,
        session_id: anchor.session_id,
        role: "user".to_string(),
        content: vec![serde_json::json!({ "type": "text", "text": text })],
        step_id: anchor.step_id,
        model_id: None,
        created_at: anchor.created_at,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        action: None,
        compress_summary: None,
        summarize_text: None,
        branch: anchor.branch,
    }
}

/// 粗略估算一段纯文本的 token 数：中文按字数，ASCII 按约 4 字符 / token。
/// 只用于「上下文总量」这类展示口径，不是精确计费。
fn estimate_text_tokens(s: &str) -> i64 {
    let chars = s.chars().count();
    let cjk: usize = s.chars().filter(|c| !c.is_ascii()).count();
    let ascii = chars - cjk;
    (cjk + (ascii as f64 / 4.0).ceil() as usize) as i64
}

/// 估算一条消息的内容 token：把各内容块的文本拼起来按 [`estimate_text_tokens`] 估。
/// 与 usage 字段无关 —— 那些是「每次调用整个上下文」的量，不能按条累加。
fn estimate_message_tokens(m: &Message) -> i64 {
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
            // 图片不按文本算，按面积折 token —— 它的「字符数」是 base64 长度，
            // 拿它当 token 会把预算估高几十倍。
            "image" => {}
            _ => {}
        }
    }
    estimate_text_tokens(&s)
}

/// 一条消息里图片块预估的 token 合计。
///
/// 与 [`estimate_message_tokens`] 分开算：那边按字符估文本，这边按 `宽×高/750`
/// 估图，两套口径不能混在一个字符串长度里。
///
/// 两处都要扫：
/// - 消息自身的 `image` 块（用户发的图）
/// - `tool_result` 里的块数组（`fs.read_image` 等工具返回的图）
///
/// 漏掉后者会让「带图的工具会话」预算显著低估 —— 一张 1568px 的图约 3300 token，
/// 读十张就是 3 万多，足够让截断判断完全失效。
fn estimate_image_tokens(m: &Message) -> i64 {
    m.content
        .iter()
        .map(|b| match b["type"].as_str().unwrap_or("") {
            "image" => estimate_one_image(&b),
            "tool_result" => b["content"]
                .as_array()
                .map(|arr| arr.iter().filter(|x| x["type"] == "image").map(estimate_one_image).sum())
                .unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// 单个图片块（`{w,h}` 形态）折成 token。
fn estimate_one_image(b: &serde_json::Value) -> i64 {
    let w = b["w"].as_u64().unwrap_or(0) as u32;
    let h = b["h"].as_u64().unwrap_or(0) as u32;
    crate::assets::estimate_tokens(w, h)
}

/// 会话当前分支里是否含图片块。
///
/// `start_turn` 用它做「模型不支持图就提前拒」的判据。检查范围是**整个分支**
/// 而不是最新一条：历史里的图同样要发给模型，模型不支持就是每一轮都发不出去。
///
/// 判据复用 [`estimate_image_tokens`]（> 0 即「有图」），**不要**另写一份扫描：
/// 图片有两种落点 —— 消息自身的 `image` 块、以及 `tool_result` 里的块数组
/// （`fs.read_image`）。只查前者会漏掉工具图，于是「预算知道有图、这里却认为
/// 没有」，无视觉模型带着图发出去直接 400。两条口径必须同一套代码。
pub async fn session_has_images(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<bool, String> {
    let session = SessionRepository::find_by_id(db, session_id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "session not found".to_string())?;
    let msgs = MessageRepository::find_path(db, session_id, session.active_branch_id, false)
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(msgs.iter().any(|m| estimate_image_tokens(m) > 0))
}

/// 估算「下一次发消息时实际会喂进 LLM 的上下文」token 总量。
///
/// 口径与 [`apply_actions`] 一致：按当前窗口 + 标记渲染后，对保留内容的文本做估算。
/// 刻意**不用** messages 的 usage 字段：那是「每次 LLM 调用整个上下文」的量，
/// 逐条累加会把历史重复计很多遍。
pub async fn context_token_estimate(
    db: &DatabaseConnection,
    session_id: Uuid,
    registry: &ToolRegistry,
) -> Result<i64, String> {
    let session = SessionRepository::find_by_id(db, session_id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "session not found".to_string())?;
    // 这里算的是喂 LLM 的上下文量，不带 scene（它不进上下文）。
    let msgs = MessageRepository::find_path(db, session_id, session.active_branch_id, false)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let rendered = render_messages(&msgs, session.win_from, session.win_summarize, registry);
    Ok(rendered
        .iter()
        .map(|m| estimate_message_tokens(m) + estimate_image_tokens(m))
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 图片有两种落点：消息自身的 `image` 块，和 `tool_result` 里的块数组。
    /// **两处都必须算进 token**，否则带图工具会话的预算完全失真。
    ///
    /// 更关键的是：`session_has_images` 也复用这个函数判「有没有图」。
    /// 只扫一处会造成「预算以为有图、能力检查以为没有」，
    /// 无视觉模型带着图发出去直接 400。
    #[test]
    fn estimate_image_tokens_sees_both_locations() {
        use chrono::Utc;
        fn m(content: serde_json::Value) -> Message {
            Message {
                id: Uuid::new_v4(),
                session_id: Uuid::nil(),
                role: "user".into(),
                content: vec![content],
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

        // 用户直接发的图
        let user_img = m(serde_json::json!({"type":"image","w":800,"h":600}));
        assert!(estimate_image_tokens(&user_img) > 0);

        // 工具结果里的图 —— 这条曾经被漏掉
        let tool_img = m(serde_json::json!({
            "type": "tool_result",
            "tool_use_id": "t1",
            "content": [
                {"type":"text","text":"图片 a.png"},
                {"type":"image","asset_id":"x","w":800,"h":600},
            ],
        }));
        assert!(
            estimate_image_tokens(&tool_img) > 0,
            "tool_result 里的图必须被算进去"
        );

        // 纯文本工具结果不该被误判成有图
        let text_only = m(serde_json::json!({
            "type": "tool_result", "tool_use_id": "t1", "content": "42",
        }));
        assert_eq!(estimate_image_tokens(&text_only), 0);
    }

    #[test]
    fn split_turns_groups_by_user_input() {
        use chrono::Utc;

        fn m(id: Uuid, role: &str, kind: &str) -> Message {
            Message {
                id,
                session_id: Uuid::nil(),
                role: role.into(),
                content: vec![serde_json::json!({ "type": kind, "text": "x" })],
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

        let (u1, a1, t1, u2, a2) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let msgs = vec![
            m(u1, "user", "text"),
            m(a1, "assistant", "tool_use"),
            m(t1, "user", "tool_result"),
            m(u2, "user", "text"),
            m(a2, "assistant", "text"),
        ];

        let turns = split_turns(&msgs);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].anchor_id, u1);
        assert_eq!(turns[0].db_ids, vec![u1, a1, t1]);
        assert_eq!(turns[1].anchor_id, u2);
        assert_eq!(turns[1].db_ids, vec![u2, a2]);
    }

    #[test]
    fn apply_actions_excludes_and_replaces() {
        use chrono::Utc;

        fn m(id: Uuid, role: &str, text: &str) -> Message {
            Message {
                id,
                session_id: Uuid::nil(),
                role: role.into(),
                content: vec![serde_json::json!({ "type": "text", "text": text })],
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

        let (u1, a1, u2, a2, u3, a3) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut msgs = vec![
            m(u1, "user", "问题1"),
            m(a1, "assistant", "回答1"),
            m(u2, "user", "问题2"),
            m(a2, "assistant", "回答2"),
            m(u3, "user", "问题3"),
            m(a3, "assistant", "回答3"),
        ];
        // u2 整轮排除；u3 简写替换。
        msgs[2].action = Some("exclude".into());
        msgs[4].action = Some("summarize".into());
        msgs[4].summarize_text = Some("[摘要3]".into());

        // 窗口传 0/0：这一条只测锚点标记，不要让轮次窗口也参与裁剪。
        let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default());
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].role, "user");
        assert_eq!(out[1].role, "assistant");
        assert_eq!(out[2].role, "user");

        let joined = format!("{out:?}");
        assert!(!joined.contains("问题2"));
        assert!(!joined.contains("回答2"));
        assert!(joined.contains("[摘要3]"));
    }
}
