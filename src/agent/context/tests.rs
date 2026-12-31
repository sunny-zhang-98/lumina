//! `context` 模块的测试：逻辑文件内禁内联测试，全部集中到这里。

use super::estimate::{estimate_image_tokens, estimate_message_tokens};
use super::overview::is_user_input;
use super::prepare::prepare;
use super::summary::summarize_message;
use super::{render_messages, turn_overviews, SceneOverview};
use crate::agent::apply::apply_actions;
use crate::models::session::Message;
use crate::tools::ToolRegistry;
use uuid::Uuid;

// ── 公共脚手架 ───────────────────────────────────────────────────────────────

fn msg(id: Uuid, role: &str, blocks: Vec<serde_json::Value>) -> Message {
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

fn msg_act(id: Uuid, role: &str, block: serde_json::Value, action: Option<&str>) -> Message {
    Message {
        action: action.map(|s| s.to_string()),
        ..msg(id, role, vec![block])
    }
}

fn uid() -> Uuid {
    Uuid::new_v4()
}

// ── prepare：配对 / 重排 / 孤儿 ─────────────────────────────────────────────

/// 并发工具执行时 result 按**完成顺序**落库，会跑到别的 use / mode 记录之后。
/// `prepare` 必须把 result 重排回它 use 的紧邻位置。
#[test]
fn reorder_tool_results_moves_result_back_next_to_its_use() {
    let (a1, mode, a2, r1) = (uid(), uid(), uid(), uid());
    let msgs = vec![
        msg(a1, "assistant", vec![serde_json::json!({
            "type": "tool_use", "id": "call_A", "name": "fs.edit_file", "input": {}
        })]),
        msg(mode, "mode", vec![serde_json::json!({"mode_id": "m1"})]),
        msg(a2, "assistant", vec![serde_json::json!({
            "type": "tool_use", "id": "call_B", "name": "flow.get_scene", "input": {}
        })]),
        msg(r1, "user", vec![serde_json::json!({
            "type": "tool_result", "tool_use_id": "call_A", "content": "ok"
        })]),
    ];

    let out = prepare(&msgs);
    let ids: Vec<Uuid> = out.iter().map(|m| m.id).collect();
    assert_eq!(ids[0], a1, "use 在前");
    assert_eq!(ids[1], r1, "result 必须紧跟在它的 use 之后");
    assert_eq!(ids.len(), 4, "不增不减");
}

/// 一条 assistant 有两个 use（A、B），A 的 result 被挤到 B 的 result 后面。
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

    let out = prepare(&msgs);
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
    let out = prepare(&msgs);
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
    let out = prepare(&msgs);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, r1);
}

/// `prepare` 丢掉没有配对 `tool_use` 的孤儿 `tool_result`（而且必须是**先有 use**）。
#[test]
fn prepare_drops_orphan_tool_results() {
    let (r0, a1, r1) = (uid(), uid(), uid());
    let msgs = vec![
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

// ── summary ─────────────────────────────────────────────────────────────────

/// 每条消息独立简写：user 意图、assistant 文本、`tool_use` 的调用行、
/// `tool_result` 的结果行，各出一条助手文本，**不配对**。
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

// ── estimate ────────────────────────────────────────────────────────────────

/// 图片有两种落点：消息自身的 `image` 块，和 `tool_result` 里的块数组。
/// **两处都必须算进 token**，否则带图工具会话的预算完全失真。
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

/// 文本 token 按字符估，图片不按字符算（分隔两种口径）。
#[test]
fn estimate_message_tokens_counts_text_not_image() {
    let text_only = msg(uid(), "assistant", vec![serde_json::json!({
        "type": "text", "text": "hello world"
    })]);
    assert!(estimate_message_tokens(&text_only) > 0);

    let image_only = msg(uid(), "user", vec![serde_json::json!({
        "type": "image", "w": 800, "h": 600
    })]);
    assert_eq!(
        estimate_message_tokens(&image_only),
        0,
        "图片不计入文本口径，走 estimate_image_tokens"
    );
}

// ── render_messages / apply_actions ─────────────────────────────────────────

/// 回归：一轮被 `exclude` 时，它名下的 `tool_result` 必须一起消失。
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
    msgs[2].action = Some("exclude".into());
    msgs[4].action = Some("summarize".into());
    msgs[4].summarize_text = Some("[摘要3]".into());

    let out = apply_actions(&msgs, 0, 0, &ToolRegistry::default(), true);
    assert_eq!(out.len(), 2, "简写后的 user 消息变成 assistant 文本，与前一条合并: {out:?}");
    assert_eq!(out[0].role, "user");
    assert_eq!(out[1].role, "assistant");

    let joined = format!("{out:?}");
    assert!(!joined.contains("问题2"));
    assert!(!joined.contains("回答2"));
    assert!(joined.contains("[摘要3]"));
}

/// 用户发的图片在「未简写、未排除」的轮里必须原样保留到出站消息里。
#[test]
fn keep_turn_preserves_user_image_block() {
    // 造一张最小 PNG 落盘（真实 asset_id），否则会退化成 `[图片已丢失]`。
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
    for m in msgs.iter_mut() {
        m.action = Some("summarize".into());
    }

    let out = render_messages(&msgs, 0, 0, &registry);
    assert!(out.iter().all(|m| m.role == "assistant"), "简写产物统一是助手文本: {out:?}");

    let converted = crate::agent::message::convert_messages(&out, true);
    assert_eq!(converted.len(), 1, "连续 assistant 文本应合并成一条: {converted:?}");
}

// ── overview ────────────────────────────────────────────────────────────────

/// `is_user_input`：user 且带 text 块才算用户输入，纯 tool_result 不算。
#[test]
fn is_user_input_requires_text_block() {
    let u = msg(uid(), "user", vec![serde_json::json!({"type": "text", "text": "hi"})]);
    assert!(is_user_input(&u));

    let r = msg(uid(), "user", vec![serde_json::json!({"type": "tool_result", "tool_use_id": "t"})]);
    assert!(!is_user_input(&r), "纯 tool_result 不算用户输入");

    let a = msg(uid(), "assistant", vec![serde_json::json!({"type": "text", "text": "hi"})]);
    assert!(!is_user_input(&a), "必须是 user 角色");
}

/// 场景 → 用户轮 二级结构：场景消息不进 turns，用户输入才开新轮，
/// 场景合计 = 自身 + 名下所有轮。
#[test]
fn turn_overviews_builds_scene_and_turns() {
    let (s1, u1, a1, u2, a2) = (uid(), uid(), uid(), uid(), uid());
    let msgs = vec![
        msg(s1, "scene", vec![serde_json::json!({"type": "scene", "step_name": "写代码"})]),
        msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "问题一"})]),
        msg(a1, "assistant", vec![serde_json::json!({"type": "text", "text": "回答一"})]),
        msg(u2, "user", vec![serde_json::json!({"type": "text", "text": "问题二"})]),
        msg(a2, "assistant", vec![serde_json::json!({"type": "text", "text": "回答二"})]),
    ];

    let out: Vec<SceneOverview> = turn_overviews(&msgs, 0, 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].text, "写代码");
    assert_eq!(out[0].number, 1);
    assert_eq!(out[0].turns.len(), 2, "两个用户轮");
    assert_eq!(out[0].turns[0].text, "问题一");
    assert_eq!(out[0].turns[1].text, "问题二");

    let sum_turns: i64 = out[0].turns.iter().map(|t| t.tokens).sum();
    assert_eq!(out[0].tokens, sum_turns, "场景合计 = 自身 + 名下所有轮");
    assert!(
        out[0].turns.iter().all(|t| t.tokens > 0),
        "每轮都应算出 token"
    );
}

/// 第一条 scene 之前的消息属于「第 1 场景」，`text` 为空、`number` 为 1。
#[test]
fn turn_overviews_puts_leading_messages_in_first_scene() {
    let (u1, s1, u2) = (uid(), uid(), uid());
    let msgs = vec![
        msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "开场"})]),
        msg(s1, "scene", vec![serde_json::json!({"type": "scene", "step_name": "第二段"})]),
        msg(u2, "user", vec![serde_json::json!({"type": "text", "text": "然后"})]),
    ];

    let out = turn_overviews(&msgs, 0, 0);
    assert_eq!(out.len(), 2, "补一个第 1 场景 + 真实 scene");
    assert_eq!(out[0].number, 1);
    assert_eq!(out[0].text, "");
    assert_eq!(out[0].turns[0].message_id, u1);
    assert_eq!(out[1].number, 2);
    assert_eq!(out[1].text, "第二段");
}

/// 窗口边界：没手动标记的项按 `win_from` / `win_summarize` 补 action；
/// 轮的真实处置挂在 `effective`（drop / keep / summarize）。
#[test]
fn turn_overviews_marks_window_boundaries() {
    let (s1, u1) = (uid(), uid());
    let msgs = vec![
        msg(s1, "scene", vec![serde_json::json!({"type": "scene", "step_name": "一"})]),
        msg(u1, "user", vec![serde_json::json!({"type": "text", "text": "早"})]),
    ];

    // 场景 1 <= win_from=1 → prune（整段清理）
    let out = turn_overviews(&msgs, 1, 0);
    assert_eq!(out[0].action.as_deref(), Some("prune"));
    assert_eq!(out[0].turns[0].action, None, "被窗口过滤不算手动标记");
    assert_eq!(out[0].turns[0].effective, "drop");

    // 场景 1 <= win_summarize=1 → summarize
    let out = turn_overviews(&msgs, 0, 1);
    assert_eq!(out[0].action.as_deref(), Some("summarize"));
    assert_eq!(out[0].turns[0].effective, "summarize", "场景简写下发到轮");

    // 都不命中 → original，实际保留
    let out = turn_overviews(&msgs, 0, 0);
    assert_eq!(out[0].action.as_deref(), Some("original"));
    assert_eq!(out[0].turns[0].effective, "keep");
}
