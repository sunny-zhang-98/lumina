use crate::models::agent_types::AnthropicMessage;
use crate::models::session::Message;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::message::convert_messages;

/// 一条消息算不算「用户输入」：`user` 且带 `text` 块（纯 `tool_result` 不算）。
/// 独立成函数，`render_messages` 与 `turn_overviews` 共用同一个口径，别再各写一遍。
fn is_user_input(m: &Message) -> bool {
    m.role == "user" && m.content.iter().any(|b| b["type"] == "text")
}

/// 一条用户轮概览（场景下的子项）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct TurnOverview {
    /// 用户输入消息的 id（标记按 message_id 写）。
    pub message_id: Uuid,
    /// 输入前 50 字。
    pub text: String,
    /// 未手动标记时按窗口边界补状态（跟所属场景）。
    pub action: Option<String>,
    pub tokens: i64,
    pub tool_count: usize,
}

/// 一个场景及其名下的所有用户轮 —— 导航栏的**二级结构**：
/// 一层是场景，一层是用户轮。窗口边界、排除、简写都按场景判，
/// 所以场景被排除时整棵子树一起过滤，前端不用自己回溯父节点。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SceneOverview {
    /// 场景消息的 id。
    pub message_id: Uuid,
    /// 场景名。
    pub text: String,
    pub action: Option<String>,
    /// 场景序号（1-based，与窗口边界同一套）。
    pub number: i32,
    /// 整个场景的合计（自身 + 名下所有用户轮；场景消息本身不进上下文）。
    pub tokens: i64,
    pub tool_count: usize,
    /// 名下用户轮。
    pub turns: Vec<TurnOverview>,
}

/// 场景 → 用户轮 二级概览。
///
/// 第一条 scene 消息之前的消息属于「第 1 场景」（`number: 1`），
/// 它的 `message_id` 用第一条消息的 id 兜底，`text` 为空。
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
    let mut scene_no: i32 = 1;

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
        // ── 场景消息：开一个新场景 ──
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
            scene_no += 1;
            continue;
        }

        // 第一条 scene 之前就有消息 → 补一个「第 1 场景」容器
        if out.is_empty() {
            out.push(new_scene(m.id, String::new(), window_action(scene_no), scene_no));
        }
        let scene = out.last_mut().expect("上面刚保证非空");

        // ── 用户输入 → 场景下的一个新用户轮 ──
        if is_user_input(m) {
            let preview = m
                .content
                .iter()
                .find(|b| b["type"] == "text")
                .and_then(|b| b["text"].as_str())
                .map(|s| s.chars().take(50).collect())
                .unwrap_or_default();
            scene.turns.push(TurnOverview {
                message_id: m.id,
                text: preview,
                action: m.action.clone().or_else(|| window_action(scene_no)),
                tokens: 0,
                tool_count: 0,
            });
        }

        // ── 累加到当前用户轮（还没开用户轮时，先累到场景上）──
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

    // 场景合计 = 自身 + 名下所有用户轮
    for s in &mut out {
        s.tokens += s.turns.iter().map(|t| t.tokens).sum::<i64>();
        s.tool_count += s.turns.iter().map(|t| t.tool_count).sum::<usize>();
    }

    out
}

/// 应用窗口裁剪 + 消息标记，把 DB 原始消息转成喂 LLM 的消息列表（规则见 `plan/多视图融合进消息轮.md`）。
///
/// `vision`：模型不吃图时，图片块降级成 `[图片]` 文字占位。
pub(super) fn apply_actions(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
    vision: bool,
) -> Vec<AnthropicMessage> {
    let msgs = prepare(msgs);
    convert_messages(
        &render_messages(&msgs, win_from, win_summarize, registry),
        vision,
    )
}

/// 把 **纯 `tool_result`** 的 user 消息重排到它配对的 `tool_use` 紧跟之后。
///
/// 为什么会乱序：并发工具执行时，落库顺序是**完成顺序**而不是调用顺序。
/// 一条 `tool_result` 可能落在别的 assistant / mode 记录后面 → `use` 与
/// `result` 不再紧邻 → API 400 `tool_use ids were found without
/// tool_result blocks immediately after`。
///
/// 规则（尽量少动，保证排序稳定）：
/// - 只有「整条消息全是 tool_result 块」的 user 消息才参与重排（混了 text
///   的是用户输入，动它就改了对话）。
/// - 它归到**它自己那个 tool_use 所在的 assistant 消息**之后，紧跟其后。
/// - 一条 user 消息里若有多个 `tool_use_id` 且属于**不同的** assistant，
///   拆成多条（每条一个 result）分别归位。
///
/// 找不到对应 `tool_use` 的（孤儿）不再管 —— 第一趟 `prepare` 会丢并打日志。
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

    // 1. 把所有「纯 result 的 user 消息」中的块，按 tool_use_id 归集。
    //    **只摘能配对上的**：找不到同 id `tool_use` 的孤儿块**留在原消息里**，
    //    交给第一趟 `prepare` 去丢（它会打 ⚠️ 日志）。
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

    // 2. 原序重建：遇到带 tool_use 的 assistant，把它名下「还没被用过」的
    //    result 块合成一条 user 消息紧跟其后。
    //
    //    这样「result 落库乱序 / 跑到别的 assistant 后面」自动被抹平 ——
    //    不管原顺序，输出永远是 assistant → user(result 们)。
    let mut out: Vec<Message> = Vec::with_capacity(msgs.len());

    for (i, m) in msgs.iter().enumerate() {
        if displaced.contains(&i) {
            // 原位置上若有孤儿块，留着（第一趟 prepare 会丢并告警）
            if let Some(r) = leftover.remove(&i) {
                out.push(r);
            }
            continue; // 已配对块被摘走了，稍后按 owner 补回
        }
        out.push(m.clone());

        // 这条消息带 tool_use 吗？
        let use_ids: Vec<String> = m
            .content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .filter_map(|b| b["id"].as_str().map(str::to_string))
            .collect();
        if use_ids.is_empty() {
            continue;
        }

        // 它名下所有已出现的 result 块 → 一条 user 消息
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

/// 拿到消息后的预处理：按 `tool_use_id` 配对，并让 `tool_result` 跟随 `tool_use` 的标记。
///
/// 必须在切轮 / 渲染之前做：
/// 0. **先把 `tool_result` 归位到它的 `tool_use` 紧跟之后**（重排）。
///    并发工具执行时 result 按完成顺序落库，可能跑到别的 tool_use / mode 记录
///    之后，导致 `use` 和 `result` 不再紧邻 —— API 直接 400。
/// 1. 丢弃没有对应 `tool_use` 的孤儿 `tool_result`（要求 use 在前）。
/// 2. `tool_result` 消息的 action 抄自配对 `tool_use` 所在消息 —— 用户只标 use，
///    否则整轮排除时 use 被丢、result 留下成孤儿。
fn prepare(msgs: &[Message]) -> Vec<Message> {
    // ── 第零趟：把 `tool_result` 重排回它 `tool_use` 的紧邻位置。
    let msgs = reorder_tool_results(msgs);

    // ── 第一趟：配对。use 先出现才认配对，配不上的 tool_result 丢弃。
    let fresh = drop_orphan_tool_results(&msgs, "prepare");

    // ── 第二趟：标记跟随。下标要拿上一步过滤后的 `fresh` 重算（`continue` 掉了行）。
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

/// 渲染（窗口 + 标记）后的消息列表，未转成 AnthropicMessage。
/// 供 `apply_actions`、`context_token_estimate` 与「上下文视图」共用 ——
/// 同一份代码、同一套判定，所以看到的 == 喂进 LLM 的。
///
/// 单趟扫描，三个状态：
/// - `scene_action`：最近一条 `scene` 消息的标记（换场景时更新），
///   它同时决定「当前是第几个场景」`scene_no`（窗口按场景序号判）。
/// - `turn_action`：当前轮锚点（用户输入）的标记，遇到新的用户输入时更新。
///   工具结果消息的标记由 `prepare` 从它配对的 `tool_use` 继承。
///
/// 每条消息按 (scene_action, turn_action) 决定：丢 / 原样保留 / 自己简写自己。
/// **不跨消息合并、不配对**：写 `tool_use` 的消息和写 `tool_result` 的消息各自
/// 独立简写，产出都是 assistant 文本，出站前由 `convert_messages` 合并连续同 role。
/// `scene` 消息本身**不进上下文**，只用来更新标记。
pub fn render_messages(
    msgs: &[Message],
    win_from: i32,
    win_summarize: i32,
    registry: &ToolRegistry,
) -> Vec<Message> {
    let msgs = prepare(msgs);
    let mut out: Vec<Message> = Vec::new();

    // ── 状态 ──
    let mut scene_action: Option<String> = None;
    // 场景序号 1-based：第一条 scene 之前的消息属于第 1 场景。
    // `win_from` / `win_summarize` 按「第 N 场景及更早」判，0 = 不裁剪。
    let mut scene_no: i32 = 1;
    let mut turn_action: Option<String> = None;

    for m in &msgs {
        // ── 场景消息：更新 scene 状态，自己不进上下文 ──
        if m.role == "scene" {
            scene_action = m.action.clone();
            scene_no += 1;
            turn_action = None;
            continue;
        }
        // ── 用户输入：换轮，轮的标记更新 ──
        if is_user_input(m) {
            turn_action = m.action.clone();
        }

        // ── 逐条处置 ──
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

    // 出站前**再配一次**：`prepare` 的配对跑在「排除 / 简写」之前，那时
    // assistant 的 `tool_use` 还在。`render_keep` 把它 exclude 丢掉（或
    // summarize 换成纯文本、`tool_use` 一起没了）后，名下的 `tool_result`
    // 就成了孤儿 —— API 会 400 `unexpected tool_use_id found in
    // tool_result blocks`。判据只有一份，见 `drop_orphan_tool_results`。
    drop_orphan_tool_results(&out, "render")
}

/// 一条消息的处置（消息自身标记 × 场景标记 × 轮标记 × 场景窗口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Drop,
    Keep,
    Summarize,
}

/// 把「场景标记 / 轮标记 / 消息标记」合成一条消息的处置。
fn combine(
    msg_action: Option<&str>,
    scene_action: Option<&str>,
    turn_action: Option<&str>,
    scene_no: i32,
    win_from: i32,
    win_summarize: i32,
) -> Disposition {
    // 1. 场景标记：无则按场景窗口补。
    let scene = scene_action.unwrap_or_else(|| {
        if scene_no <= win_from {
            "exclude"
        } else if scene_no <= win_summarize {
            "summarize"
        } else {
            "keep"
        }
    });

    // 2. 轮标记：无则用场景标记补。
    let turn = turn_action.unwrap_or(scene);

    // 3. 场景标记 = 删除 → 整场景丢。
    if scene == "exclude" {
        return Disposition::Drop;
    }

    // 4. 场景标记 = 简写 → 轮必须带「保持 / 简写」才留；无标记或删除 → 丢。
    //    （轮标记已被场景补过，所以这里只看它是不是 keep / summarize。）
    if scene == "summarize" && !matches!(turn, "keep" | "summarize") {
        return Disposition::Drop;
    }

    // 5. 消息标记：无则用轮标记补。
    let msg = msg_action.unwrap_or(turn);

    match msg {
        "exclude" => Disposition::Drop,
        "summarize" => Disposition::Summarize,
        _ => Disposition::Keep,
    }
}

/// 丢掉没有配对 `tool_use` 的 `tool_result` 块 —— **配对判据的唯一实现**。
///
/// `prepare`（切轮前）与 `render_messages`（出站前）都调它，两处必须同判据：
/// `tool_use` 的 id **先出现过**才认配对（use 在前）。
///
/// 块级删除：混了文本的只删孤儿 block，文本留下；整条只剩孤儿块的整条丢
/// （否则会留下空轮锚点 / 空 user 消息）。`stage` 只用于日志定位。
fn drop_orphan_tool_results(msgs: &[Message], stage: &str) -> Vec<Message> {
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

/// 助手文本的首尾截断长度：开头 / 结尾各取这么多字。
const ASSISTANT_EDGE: usize = 200;

/// 把**一条**要简写的消息压成一段摘要文本。
///
/// 工具调用与工具结果各自独立简写、不配对：两者都是助手侧的文本块，
/// 连续的同 role 消息在出站前由 `convert_messages` 合并。
///
/// 纯规则变换，不调模型：留完整的用户意图、调用了哪些工具（按工具的
/// `tpl.args_label` 渲染成一句人话），以及助手文本的开头与结尾各一段。
fn summarize_message(m: &Message, registry: &ToolRegistry) -> String {
    let mut intent = String::new();
    let mut calls: Vec<String> = Vec::new();
    let mut results: Vec<String> = Vec::new();
    let mut reply_parts: Vec<String> = Vec::new();

    for b in &m.content {
        match b["type"].as_str().unwrap_or("") {
            "text" => {
                if intent.is_empty() && m.role == "user" {
                    intent = b["text"].as_str().unwrap_or("").to_string();
                } else if m.role == "assistant" {
                    let t = b["text"].as_str().unwrap_or("");
                    if !t.trim().is_empty() {
                        reply_parts.push(t.to_string());
                    }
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
                calls.push(render_tool_call(registry, api, &b["input"]));
            }
            "tool_result" => {
                // 单条简写拿不到配对的 tool_use，工具名无从得知 ——
                // 没有 api 名就没有 `tpl.args_label`，也没有 `tpl.result_label`，
                // 退化成裸结果文本。
                results.push(render_tool_result(registry, b));
            }
            _ => {}
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if !intent.is_empty() {
        parts.push(format!("用户：{intent}"));
    }
    if !calls.is_empty() {
        parts.push(format!("调用：\n{}", calls.join("\n")));
    }
    if !results.is_empty() {
        parts.push(format!("结果：\n{}", results.join("\n")));
    }
    if !reply_parts.is_empty() {
        parts.push(format!("助手：{}", head_tail(&reply_parts.join("\n"))));
    }
    parts.join("\n")
}

/// 一条工具结果压成一行。
///
/// 简写是**单条**做的，拿不到配对的 `tool_use`，所以没有 api 名 —— 传空串，
/// `lookup_by_api_name("")` 自然回落，取结果的纯文本前 200 字。
fn render_tool_result(registry: &ToolRegistry, block: &Value) -> String {
    let content = &block["content"];
    if let Some(tool) = registry.lookup_by_api_name("") {
        if let Some(template) = tool.def().tpl.result_label.as_deref() {
            if !template.trim().is_empty() {
                let mut ctx = tera::Context::new();
                ctx.insert("result", content);
                if let Ok(s) = tera::Tera::one_off(template, &ctx, false) {
                    let s = s.trim();
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
            }
        }
    }
    // 回落：结果文本。字符串直接取，块数组拼 text 块。
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    };
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    if block["is_error"] == true {
        return format!("失败：{}", text.chars().take(30).collect::<String>());
    }
    text.chars().take(30).collect()
}

/// 一次工具调用压成一行：`fs.read_file: 读取 src/main.rs`。
///
/// 前缀是 **API 名**（下划线，和 `tool_use` 里写的、`tool_list` 报的同一套）。
/// 模板取工具自己的 `tpl.args_label`，语法与前端 `toolTemplate.ts` 同源
/// （`{{ var }}` + `{% if var %}`）；没有模板或渲染失败就只留工具名。
fn render_tool_call(registry: &ToolRegistry, api_name: &str, input: &Value) -> String {
    let Some(tool) = registry.lookup_by_api_name(api_name) else {
        return api_name.to_string();
    };
    let template = tool.def().tpl.args_label.as_deref().unwrap_or("");
    if template.trim().is_empty() {
        return api_name.to_string();
    }
    match render_params_text(template, input) {
        Some(s) if !s.trim().is_empty() => format!("{api_name}: {}", s.trim()),
        _ => api_name.to_string(),
    }
}

/// 用 tera 渲染 `tpl.args_label`。模板写错不该让整轮简写失败，出错就退回工具名。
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

/// 合成一条**助手**文本消息，继承锚点消息的会话/分支信息。
///
/// 简写出来的消息统一是 assistant：工具调用与工具结果都变成助手文本，
/// 连续的同 role 消息在出站前由 `convert_messages` 合并成一条。
fn synthetic_text_message(anchor: &Message, text: String) -> Message {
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
    // **必须带上 scene / mode**（`include_scene = true`）：
    // `render_messages` 靠 `scene` 消息推进 `scene_action` 和 `scene_no`，窗口边界
    // `win_from` / `win_summarize` 按场景序号判。先过滤掉 scene 再调它，`scene_no`
    // 会恒为 1，窗口裁剪整个失效 —— 估算出来的数就与实际发出去的不一致。
    //
    // scene 自己不会进上下文：`render_messages` 扫描到它只更新状态就 `continue`。
    let msgs = MessageRepository::find_path(db, session_id, session.active_branch_id, true)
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

    /// 造一条测试消息：只给 id / role / 内容，其余字段用默认值。
    fn msg(id: Uuid, role: &str, blocks: Vec<Value>) -> Message {
        Message {
            id,
            session_id: Uuid::nil(),
            role: role.into(),
            content: blocks,
            step_id: None,
            model_id: None,
            created_at: chrono::Utc::now(),
            input_tokens: 0,
            output_tokens: 0,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            action: None,
            summarize_text: None,
            branch: None,
        }
    }

    /// `msg` 的简化版：单个内容块，且 action 可选。
    fn msg_act(id: Uuid, role: &str, block: Value, action: Option<&str>) -> Message {
        Message {
            action: action.map(|s| s.to_string()),
            ..msg(id, role, vec![block])
        }
    }

    fn uid() -> Uuid {
        Uuid::new_v4()
    }

    /// 图片有两种落点：消息自身的 `image` 块，和 `tool_result` 里的块数组。
    /// **两处都必须算进 token**，否则带图工具会话的预算完全失真。
    ///
    /// 更关键的是：`session_has_images` 也复用这个函数判「有没有图」。
    /// 只扫一处会造成「预算以为有图、能力检查以为没有」，
    /// 无视觉模型带着图发出去直接 400。
    #[test]
    fn estimate_image_tokens_sees_both_locations() {
        // 用户直接发的图
        let user_img = msg(uid(), "user", vec![serde_json::json!({"type":"image","w":800,"h":600})]);
        assert!(estimate_image_tokens(&user_img) > 0);

        // 工具结果里的图 —— 这条曾经被漏掉
        let tool_img = msg(uid(), "user", vec![serde_json::json!({
            "type": "tool_result",
            "tool_use_id": "t1",
            "content": [
                {"type":"text","text":"图片 a.png"},
                {"type":"image","asset_id":"x","w":800,"h":600},
            ],
        })]);
        assert!(
            estimate_image_tokens(&tool_img) > 0,
            "tool_result 里的图必须被算进去"
        );

        // 纯文本工具结果不该被误判成有图
        let text_only = msg(uid(), "user", vec![serde_json::json!({
            "type": "tool_result", "tool_use_id": "t1", "content": "42",
        })]);
        assert_eq!(estimate_image_tokens(&text_only), 0);
    }

    /// 并发工具执行时 result 按**完成顺序**落库，会跑到别的 use / mode 记录
    /// 之后。`prepare` 必须把 result 重排回它 use 的紧邻位置，否则发出去就是
    /// 400 `tool_use ids were found without tool_result blocks immediately
    /// after`（真实案例：rowid 130315 的 use，result 被挤到 130319，中间夹了
    /// 一条 mode 记录和一次 flow.get_scene）。
    #[test]
    fn reorder_tool_results_moves_result_back_next_to_its_use() {
        let (a1, mode, a2, r1) = (uid(), uid(), uid(), uid());
        let msgs = vec![
            // assistant 带 use A
            msg(a1, "assistant", vec![serde_json::json!({
                "type": "tool_use", "id": "call_A", "name": "fs.edit_file", "input": {}
            })]),
            // 中途插进来的 mode 切换记录（role=mode，不是 user）
            msg(mode, "mode", vec![serde_json::json!({"mode_id": "m1"})]),
            // 另一次 flow.get_scene 的 use
            msg(a2, "assistant", vec![serde_json::json!({
                "type": "tool_use", "id": "call_B", "name": "flow.get_scene", "input": {}
            })]),
            // A 的 result（被挤到 B 之后了）
            msg(r1, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "call_A", "content": "ok"
            })]),
        ];

        let out = reorder_tool_results(&msgs);
        // 期望：A 的 use 之后紧跟 A 的 result，再是 mode / B 的 use。
        let ids: Vec<Uuid> = out.iter().map(|m| m.id).collect();
        assert_eq!(ids[0], a1, "use 在前");
        assert_eq!(ids[1], r1, "result 必须紧跟在它的 use 之后");
        assert_eq!(ids.len(), 4, "不增不减");
    }

    /// 一条 assistant 有两个 use（A、B），A 的 result 被挤到 B 的 result 后面。
    /// 重排后必须仍是「一条 assistant + 一条 user(result A + B)」，
    /// 不能变成两条连续 user（API 不收）。
    #[test]
    fn reorder_merges_into_existing_result_message() {
        let (a1, rB, rA) = (uid(), uid(), uid());
        let msgs = vec![
            msg(a1, "assistant", vec![
                serde_json::json!({"type": "tool_use", "id": "call_A", "name": "x", "input": {}}),
                serde_json::json!({"type": "tool_use", "id": "call_B", "name": "y", "input": {}}),
            ]),
            msg(rB, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "call_B", "content": "B"
            })]),
            msg(rA, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "call_A", "content": "A"
            })]),
        ];

        let out = reorder_tool_results(&msgs);
        assert_eq!(out.len(), 2, "必须是 assistant + 一条合并的 result");
        assert_eq!(out[0].id, a1);
        assert_eq!(out[1].role, "user");
        let ids: Vec<&str> = out[1]
            .content
            .iter()
            .filter_map(|b| b["tool_use_id"].as_str())
            .collect();
        assert_eq!(ids.len(), 2, "两条 result 都在");
        assert!(ids.contains(&"call_A") && ids.contains(&"call_B"));
    }

    /// 已经排好对的序列，重排应该是**幂等**的（不动它）。
    #[test]
    fn reorder_tool_results_is_idempotent_on_already_paired() {
        let (a1, r1) = (uid(), uid());
        let msgs = vec![
            msg(a1, "assistant", vec![serde_json::json!({
                "type": "tool_use", "id": "call_A", "name": "x", "input": {}
            })]),
            msg(r1, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "call_A", "content": "ok"
            })]),
        ];
        let out = reorder_tool_results(&msgs);
        let ids: Vec<Uuid> = out.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![a1, r1]);
    }

    /// 一条 result 的 use 找不到 → 不动它，交给第一趟 `prepare` 去丢孤儿。
    #[test]
    fn reorder_leaves_orphans_to_prepare() {
        let r1 = uid();
        let msgs = vec![msg(r1, "user", vec![serde_json::json!({
            "type": "tool_result", "tool_use_id": "nope", "content": "ok"
        })])];
        let out = reorder_tool_results(&msgs);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, r1);
    }

    /// `prepare` 丢掉没有配对 `tool_use` 的孤儿 `tool_result`（而且必须是**先有 use**）。
    #[test]
    fn prepare_drops_orphan_tool_results() {
        let (r0, a1, r1) = (uid(), uid(), uid());
        let msgs = vec![
            // 孤儿：前面根本没有 use
            msg(r0, "user", vec![serde_json::json!({"type": "tool_result", "tool_use_id": "t0"})]),
            msg(a1, "assistant", vec![serde_json::json!({"type": "tool_use", "id": "t1"})]),
            msg(r1, "user", vec![serde_json::json!({"type": "tool_result", "tool_use_id": "t1"})]),
        ];

        let out = prepare(&msgs);
        assert_eq!(out.len(), 2, "孤儿 result 那一行整行被丢");
        assert_eq!(out[0].id, a1);
        assert_eq!(out[1].id, r1);
    }

    /// 标在 `tool_use` 所在消息上的 action 会被 `tool_result` 消息继承。
    /// 这样「排除一轮」不会出现「use 被丢、result 留下」的孤儿。
    #[test]
    fn prepare_inherits_action_from_paired_tool_use() {
        let (a1, r1) = (uid(), uid());
        let msgs = vec![
            msg_act(a1, "assistant", serde_json::json!({"type": "tool_use", "id": "t1"}), Some("exclude")),
            msg(r1, "user", vec![serde_json::json!({"type": "tool_result", "tool_use_id": "t1"})]),
        ];

        let out = prepare(&msgs);
        assert_eq!(out[1].action.as_deref(), Some("exclude"), "result 跟着 use 一起被排除");
    }

    /// 回归：一轮被 `exclude` 时，它名下的 `tool_result` 必须一起消失。
    ///
    /// `prepare` 里的配对跑在排除之前，管不到这一步；若不在渲染后再配一次，
    /// 出站就出现「tool_result 找不到 tool_use」，API 直接 400
    /// （`unexpected tool_use_id found in tool_result blocks`）。
    #[test]
    fn render_drops_tool_result_when_its_tool_use_was_excluded() {
        let (u1, a1, r1, a2, u2) = (uid(), uid(), uid(), uid(), uid());
        let mut msgs = vec![
            msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "问题"})]),
            msg(a1, "assistant", vec![
                serde_json::json!({"type": "tool_use", "id": "t1", "name": "x", "input": {}})
            ]),
            msg(r1, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "t1", "content": "ok"
            })]),
            msg(a2, "assistant", vec![serde_json::json!({"type": "text", "text": "回答"})]),
            msg(u2, "user", vec![serde_json::json!({"type": "text", "text": "下一个问题"})]),
        ];
        // 轮锚点标 exclude → 整轮（含带 tool_use 的 assistant 与它的 result）都不进上下文。
        msgs[0].action = Some("exclude".into());

        let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default(), true);
        let joined = format!("{out:?}");
        assert!(out.iter().all(|m| m.role == "user" || m.role == "assistant"));
        assert!(joined.contains("下一个问题"), "下一轮的用户输入要留着");
        assert!(!joined.contains("t1"), "use 被排除后，它的 tool_result 不能留在出站消息里");
    }

    /// 同上，但走 `summarize` —— 整轮换成纯文本，`tool_use` 同样没了。
    #[test]
    fn render_drops_tool_result_when_its_tool_use_was_summarized() {
        let (u1, a1, r1) = (uid(), uid(), uid());
        let mut msgs = vec![
            msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "问题"})]),
            msg(a1, "assistant", vec![
                serde_json::json!({"type": "tool_use", "id": "t1", "name": "x", "input": {}})
            ]),
            msg(r1, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "t1", "content": "ok"
            })]),
        ];
        msgs[0].action = Some("summarize".into());
        msgs[0].summarize_text = Some("[摘要]".into());

        let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default(), true);
        let joined = format!("{out:?}");
        assert!(joined.contains("[摘要]"), "摘要要留着");
        assert!(!joined.contains("t1"), "use 变成摘要后，它的 tool_result 不能留下");
    }

    #[test]
    fn apply_actions_excludes_and_replaces() {
        let (u1, a1, u2, a2, u3, a3) = (uid(), uid(), uid(), uid(), uid(), uid());
        let mut msgs = vec![
            msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "问题1"})]),
            msg(a1, "assistant", vec![serde_json::json!({"type": "text", "text": "回答1"})]),
            msg(u2, "user", vec![serde_json::json!({"type": "text", "text": "问题2"})]),
            msg(a2, "assistant", vec![serde_json::json!({"type": "text", "text": "回答2"})]),
            msg(u3, "user", vec![serde_json::json!({"type": "text", "text": "问题3"})]),
            msg(a3, "assistant", vec![serde_json::json!({"type": "text", "text": "回答3"})]),
        ];
        // u2 整轮排除；u3 简写替换。
        msgs[2].action = Some("exclude".into());
        msgs[4].action = Some("summarize".into());
        msgs[4].summarize_text = Some("[摘要3]".into());

        // 窗口传 0/0：这一条只测锚点标记，不要让轮次窗口也参与裁剪。
        let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default(), true);
        // 简写产物是 assistant 文本，与前一条 assistant 连续 → 合并。
        // 剩下：user(问题1) + assistant(回答1, [摘要3])。
        assert_eq!(out.len(), 2, "简写后的 user 消息变成 assistant 文本，与前一条合并: {out:?}");
        assert_eq!(out[0].role, "user");
        assert_eq!(out[1].role, "assistant");

        let joined = format!("{out:?}");
        assert!(!joined.contains("问题2"));
        assert!(!joined.contains("回答2"));
        assert!(joined.contains("[摘要3]"));
    }

    /// 用户发的图片在「未简写、未排除」的轮里必须原样保留到出站消息里。
    ///
    /// 回归：`render_messages` / `prepare` 重写之后，有人反馈「未简写的消息
    /// 图片丢了，变成 [图片]」。这里钉住整条链路：
    /// `apply_actions(vision=true)` → 出站仍是 `image` 块，不是 `[图片]` 文本。
    ///
    /// 注意区分两个 `[图片]`：
    /// - `convert_messages` 的 `!vision` 分支（模型不吃图）→ 降级文本，合理；
    /// - `summarize_message` 里给「纯图用户输入」补 intent 占位 → 只该出现在
    ///   Summarize 分支的合成文本里。
    /// 本测试验的是**未简写的 Keep 轮**，它一个字都不该变成 `[图片]`。
    #[test]
    fn keep_turn_preserves_user_image_block() {
        // 造一张最小 PNG 落盘（真实 asset_id），否则 `inflate_image_source`
        // 读不到文件会退化成 `[图片已丢失]`，测不出真问题。
        let png = {
            let img = image::RgbImage::from_pixel(16, 16, image::Rgb([255, 0, 0]));
            let mut buf = Vec::new();
            img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            buf
        };
        let stored = crate::assets::store(&png).expect("落盘失败");

        let (u1, a1) = (uid(), uid());
        let msgs = vec![
            msg(u1, "user", vec![
                serde_json::json!({"type": "image", "asset_id": stored.asset_id, "media_type": stored.media_type, "w": 16, "h": 16}),
                serde_json::json!({"type": "text", "text": "看看这张图"}),
            ]),
            msg(a1, "assistant", vec![serde_json::json!({"type": "text", "text": "好的"})]),
        ];

        // 窗口 0/0 = 不裁剪；无标记 = Keep。
        let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default(), true);

        let has_image = out.iter().any(|m| {
            m.content.iter().any(|b| matches!(b, crate::models::agent_types::ContentBlock::Image { .. }))
        });
        assert!(has_image, "未简写的轮里用户图片必须还在，不能变成 [图片] 文本；实际输出：{out:?}");
        assert!(
            !format!("{out:?}").contains("[图片"),
            "不该出现任何 [图片] 占位"
        );
    }

    /// 每条消息独立简写：user 意图、assistant 文本、`tool_use` 的调用行、
    /// `tool_result` 的结果行，各出一条助手文本，**不配对**。
    ///
    /// 回归：`summarize_message` 的前身曾只收第一条 assistant 文本（`reply.is_empty()` 拦），
    /// 一轮里来回调 37 次工具时，后面的 assistant 文字全丢；`tool_result` 也一概跳过。
    #[test]
    fn summarize_message_renders_each_message_on_its_own() {
        let (u1, a1, r1, a2, r2, a3) = (uid(), uid(), uid(), uid(), uid(), uid());
        let registry = ToolRegistry::default();
        let user = msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "改一下"})]);
        let a1 = msg(a1, "assistant", vec![
            serde_json::json!({"type": "text", "text": "第一步：读文件"}),
            serde_json::json!({"type": "tool_use", "id": "u-A", "name": "unknown_tool_A", "input": {}}),
        ]);
        let r1 = msg(r1, "user", vec![serde_json::json!({
            "type": "tool_result", "tool_use_id": "u-A", "content": "A 的结果文本"
        })]);
        let a2 = msg(a2, "assistant", vec![
            serde_json::json!({"type": "text", "text": "第二步：再读"}),
            serde_json::json!({"type": "tool_use", "id": "u-B", "name": "unknown_tool_B", "input": {}}),
        ]);
        let r2 = msg(r2, "user", vec![serde_json::json!({
            "type": "tool_result", "tool_use_id": "u-B", "content": "B 的结果文本"
        })]);
        let a3 = msg(a3, "assistant", vec![serde_json::json!({"type": "text", "text": "完成"})]);

        // 用户意图
        let t = summarize_message(&user, &registry);
        assert!(t.contains("用户：改一下"), "用户意图在: {t}");

        // assistant：文本 + 调用行，同一条消息里都有
        let t = summarize_message(&a1, &registry);
        assert!(t.contains("第一步：读文件"), "assistant 文本在: {t}");
        assert!(t.contains("unknown_tool_A"), "调用行在: {t}");

        // tool_result：只有结果行，配不到工具，也没有调用行
        let t = summarize_message(&r1, &registry);
        assert!(t.contains("结果："), "结果行在: {t}");
        assert!(t.contains("A 的结果文本"), "结果文本在: {t}");
        assert!(!t.contains("调用："), "单条简写不该有调用行: {t}");

        // 后续消息不丢
        assert!(summarize_message(&a2, &registry).contains("第二步：再读"));
        assert!(summarize_message(&r2, &registry).contains("B 的结果文本"));
        assert!(summarize_message(&a3, &registry).contains("完成"));
    }

    /// 简写出来的消息全是 assistant 文本 → 出站时被 `convert_messages`
    /// 合并成一条，界面上看到的就是一段连续的简写文本。
    #[test]
    fn summarized_tool_messages_merge_into_one_assistant_message() {
        let (u1, a1, r1) = (uid(), uid(), uid());
        let registry = ToolRegistry::default();
        let mut msgs = vec![
            msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "写文件"})]),
            msg(a1, "assistant", vec![serde_json::json!({
                "type": "tool_use", "id": "u-1", "name": "unknown_tool", "input": {}
            })]),
            msg(r1, "user", vec![serde_json::json!({
                "type": "tool_result", "tool_use_id": "u-1", "content": "42"
            })]),
        ];
        // 整轮标记 summarize → 三条消息各自简写
        for m in msgs.iter_mut() {
            m.action = Some("summarize".into());
        }

        let out = render_messages(&msgs, 0, 0, &registry);
        // 每条都 Summarize → 每条各合成一条 assistant 文本
        assert!(out.iter().all(|m| m.role == "assistant"), "简写产物统一是助手文本: {out:?}");

        let converted = convert_messages(&out, true);
        // 连续同 role 合并成一条
        assert_eq!(converted.len(), 1, "连续 assistant 文本应合并成一条: {converted:?}");
    }
}
