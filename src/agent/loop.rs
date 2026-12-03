
use crate::models::agent_types::{
    AnthropicMessage, ContentBlock, LlmClient,
    ModeConfig, SopConfig, SseEvent, SystemBlock, ThinkingConfig,
};
use crate::models::trust::TrustSpec;
use crate::plugins::manager::PluginManager;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Notify;
use uuid::Uuid;

use super::context::apply_actions;
use super::state;
use super::stream::collect_stream;

// ── Agent Loop ───────────────────────────────────────────────────────────────

/// Run the agent loop in streaming mode.
/// `messages` should be loaded from DB (for resume) or empty (for new conversations).
/// `user_message` if Some, appended as a new user message. If None, we are resuming.
pub async fn run_agent_loop(
    llm: &LlmClient,
    registry: &ToolRegistry,
    plugins: &PluginManager,
    sops: &crate::sop::SopRegistry,
    db: &DatabaseConnection,
    session_id: Uuid,
    // 产生这一轮消息的流程节点 id。`None` = 用户手打的消息。
    step_id: Option<Uuid>,
    // 本轮落库的消息是否直接标成 `keep`（流程指令节点的 `keep_turn`）。
    keep_turn: bool,
    sop_config: Option<SopConfig>,
    tx: crate::agent::hub::RunTx,
    pending_notifies: Arc<std::sync::Mutex<HashMap<String, Arc<Notify>>>>,
    approvals: Arc<std::sync::Mutex<HashMap<String, crate::agent::ApprovalDecision>>>,
    _thinking: Option<ThinkingConfig>,
    trust: TrustSpec,
    max_iterations: Option<u32>,
    live: Arc<crate::agent::hub::SessionLive>,
    // 文件工具的预览暂存区（全进程一份，见 `AppState::staging`）。
    staging: Arc<crate::tools::shell::Staging>,
    resolver: &tokio::sync::RwLock<crate::config::ModelResolver>,
    _role_cache: &Arc<tokio::sync::RwLock<HashMap<Uuid, Arc<SopConfig>>>>,
) -> Result<(), String> {
    let mut injector = state::StateInjector::new(plugins.clone());
    let session_id_str = session_id.to_string();

    // ── 第一步：从 DB 加载当前分支的历史消息，按窗口 + 标记渲染后作为上下文 ──
    // caller（chat_stream / approve_tool）已经事先把用户消息/审批结果写入了 DB
    let session = SessionRepository::find_by_id(db, session_id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "session not found".to_string())?;
    // 喂 LLM 的路径不带 scene —— Anthropic API 只认 user / assistant。
    let msgs = MessageRepository::find_path(db, session_id, session.active_branch_id, false)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let mut messages = apply_actions(&msgs, session.win_from, session.win_summarize);

    // ── resume 场景：检查最后一条 assistant 消息中是否有未处理的 tool_use ──
    let pending: Vec<_> = messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant")
        .map(|last| {
            last.content
                .iter()
                .filter_map(|b| {
                    if let ContentBlock::ToolUse { id, name, input, via_invoke } = b {
                        let resolved = messages.iter().any(|m| {
                            m.role == "user"
                                && m.content.iter().any(|cb| matches!(cb,
                                    ContentBlock::ToolResult { tool_use_id, .. } if tool_use_id == id
                                ))
                        });
                        if resolved { None } else { Some((id.clone(), name.clone(), input.clone(), *via_invoke)) }
                    } else { None }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if !pending.is_empty() {
        // 找到包含 pending tool_use 的 assistant 消息的 DB ID
        let msg_id = MessageRepository::find_by_session(db, session_id)
            .await
            .map_err(|e| format!("db: {e}"))?
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .map(|m| m.id.to_string())
            .unwrap_or_default();

        let resume_mode = load_mode(db, sops, session_id, &sop_config).await;
        // resume 不在循环内，没有主循环那份 `effective` —— 这里单独合一份，否则
        // 上次的 tool_use 若是「模式工具」会被当成未授权拒掉。
        let resume_effective = merged(&sop_config, resume_mode.as_ref());
        let call_ctx = super::tool_exec::CallCtx {
            db, session_id, step_id, registry,
            pending_notifies: &pending_notifies, approvals: &approvals,
            tx: &tx, msg_id: &msg_id,
            live: &live, staging: &staging,
        };
        let (results, _) = super::tool_exec::resolve_tool_uses(
            &pending, &call_ctx, &resume_effective,
        ).await?;
        // 合并到最后一个 user 消息（如果存在），避免同一 assistant 消息的
        // tool_result 分散在多个连续的 user 消息中，违反 Anthropic API 约束。
        if !results.is_empty() {
            if let Some(last) = messages.last_mut().filter(|m| m.role == "user") {
                last.content.extend(results);
            } else {
                messages.push(AnthropicMessage { role: "user".to_string(), content: results });
            }
        }
    }

    // ── 安全检查：根据用户设置限制最大循环次数，None 或 0 表示不限制 ──
    let mut iterations: u32 = 0;

    loop {
        iterations += 1;
        eprintln!(
            "🔁 [loop] 第 {iterations} 轮开始 | 会话={session_id} 历史消息={} 条",
            messages.len()
        );
        if let Some(limit) = max_iterations {
            if limit > 0 && iterations > limit {
                let _ = tx
                    .send(SseEvent::Error {
                        message: format!("达到最大循环次数（{} 轮）", limit),
                    })
                    .await;
                break;
            }
        }

        // ── 每轮刷新配置 ──
        // SOP 绑定后不可换（会话创建时就定了），所以这里不再检查「用户是否
        // 换了角色」。`sop_config` 在进来时已按 SOP 解析好，直接沿用。
        // 每轮先把工作模式合并进角色配置（C 方案：模式覆盖角色），得到一个
        // **独立副本** `effective`，只给工具裁决用。工具下发、状态勾选兜底
        // 用原始 `sop_config`（角色层），不合并模式 —— 模式工具不能直接下发。
        // 不写回 `sop_config` —— 否则每轮累积会残留上一轮模式的工具，
        // 用户切走模式后旧工具还在。
        let mode_now = load_mode(db, sops, session_id, &sop_config).await;
        // 裁决用的表：角色（SOP 直接挂的）叠加当前模式。
        let effective = merged(&sop_config, mode_now.as_ref());
        // 下发只看角色配置（SOP 直接挂的 + 元工具开关），**不合并模式** ——
        // 模式里的工具不该出现在 tools 数组里，模型通过 `tool.list` 发现它们、
        // 直接按名字调用，放行由 `effective` 兜住。
        let tools = tool_list(registry, &sop_config);
        let selection = match SessionRepository::state_selection(db, session_id).await {
            Ok(Some(v)) => v,
            Ok(_) => role_states(&sop_config),
            Err(_) => role_states(&sop_config),
        };

        // ── 第二步：预生成 message_id，通知前端创建消息气泡 ──
        let message_id = Uuid::new_v4();

        let _ = tx
            .send(SseEvent::MessageStart {
                message_id: message_id.to_string(),
            })
            .await;

        // ── 第三步：流式读取 LLM 返回的 SSE 事件，逐个解析 content block ──
        let mut all_content: Vec<ContentBlock> = Vec::new();
        let mut current_text = String::new();

        // ── 状态注入：每轮 LLM 调用前重取，而不是每次用户发言前 ──
        // 因为工具调用本身会改变状态：模型刚写完文件，下一轮就该看到新的内容。
        //
        // 静态角色提示与动态环境状态分成两个 block，状态块在最末 —— 见 `SystemBlock`。
        let mut system_blocks: Vec<SystemBlock> = Vec::new();
        if let Some(p) = sop_config.as_ref().map(|c| c.system_prompt.as_str()) {
            system_blocks.push(SystemBlock::text(p));
        }
        if let Some(block) = injector.collect(&session_id_str, &selection).await {
            system_blocks.push(SystemBlock::text(block));
        }
        let system = if system_blocks.is_empty() { None } else { Some(&system_blocks[..]) };

        // 实时开关：think / model 在这里现读，永不在 loop 入口缓存 ——
        // 缓存住就变成「下一轮才生效」，而需求是改完立即影响下一次 LLM call。
        // 已经发出去的请求撤回不了，所以粒度就是「下一次 call」。
        let thinking_now = match live.thinking() {
            true => ThinkingConfig::Enabled { budget_tokens: trust.budget_tokens },
            false => ThinkingConfig::Disabled,
        };
        let model_now = live.model_id.read().unwrap().clone();
        let llm_now;
        // 读锁只在组装 client 时短暂持有，不能跨 await。
        let llm: &LlmClient = match model_now.as_deref() {
            Some(m) => {
                let picked = {
                    let r = resolver.read().await;
                    r.resolve(m).map(|entry| {
                        (
                            entry.api_key.clone(),
                            entry.base_url.clone(),
                            entry.api_model_name.clone(),
                        )
                    })
                };
                match picked {
                    Some((k, u, n)) => {
                        llm_now = LlmClient::new(k, u, n);
                        &llm_now
                    }
                    // 设了但已失效（模型被删）→ 用调用方给的那个
                    None => llm,
                }
            }
            None => llm,
        };

        let stream = llm
            .chat_stream(&messages, &tools, system, Some(thinking_now), trust.max_tokens)
            .await?;
        let outcome = collect_stream(stream, &mut all_content, &mut current_text, &tx).await;
        eprintln!(
            "📥 [loop] 流结束 | 停止原因={:?} 出错={} 内容块={} 用量 in={} out={}",
            outcome.stop_reason,
            outcome.had_error,
            all_content.len(),
            outcome.usage.input_tokens,
            outcome.usage.output_tokens
        );

        // ── 用量：先发给前端，再随消息落库 ──
        // 顺序是有意的 —— 这一轮可能因为「返回空响应」在下面直接 break，
        // 那条路径不会写 DB，但 token 是**真花了**。先发事件，界面上的账才是准的。
        let _ = tx
            .send(SseEvent::Usage {
                input_tokens: outcome.usage.input_tokens,
                output_tokens: outcome.usage.output_tokens,
                cache_read_input_tokens: outcome.usage.cache_read_input_tokens,
                cache_creation_input_tokens: outcome.usage.cache_creation_input_tokens,
            })
            .await;

        // 流结束：把最后一段未保存的文本（如有）写入 content 列表
        if !current_text.is_empty() {
            all_content.push(ContentBlock::Text {
                text: std::mem::take(&mut current_text),
            });
        }

        // ── 归类本轮的结束方式 ──
        // 必须在落库**之前**判定：截断标记要随这条 assistant 消息一起写进 DB，
        // 否则刷新页面后「继续」按钮就没了。
        //
        // 旧代码在这里只判断 `stop_reason == "end_turn"`，随后拿「没有 tool_use」
        // 兜底 —— 那等于把「被砍断」和「说完了」当成同一件事，正是对话莫名
        // 停住、界面毫无反应的原因。
        let has_tools = all_content
            .iter()
            .any(|b| matches!(b, ContentBlock::ToolUse { .. }));
        let kind = classify_stop(&outcome.stop_reason, outcome.had_error, has_tools);
        eprintln!("🚦 [loop] 归类={kind:?} 有工具={has_tools}");
        let truncated = truncated_reason(kind);

        // 截断轮次里的 tool_use 不可信：input 可能被从中间砍断
        // （`Delta::InputJsonDelta` 会把半截 JSON 当字符串存进来）。
        // 留着要么让 resume 拿半截参数去执行，要么在历史里留下参数残缺的
        // tool_use，都不如直接丢掉。
        if truncated.is_some() {
            all_content.retain(|b| !matches!(b, ContentBlock::ToolUse { .. }));
        }

        // ── 展开 `tool.invoke`：把它改写成它要执行的那个工具 ──
        //
        // 元工具不是"一个工具"，是**一次路由**。留到最后再处理，就得让执行
        // 层模拟一遍"执行另一个工具" —— 于是有了 runner 注入、再造一份上下文，
        // 而那份上下文没有工作目录，本机工具一律报错。
        //
        // 在**落库之前**展开就没这些事：后面全是普通工具调用，一套逻辑走到底。
        // `id` 沿用外层的（模型眼里这就是同一次调用），只有 `name` / `input`
        // 换成内层的，并打上 `via_invoke` 标记供前端画「↳」。
        //
        // 展开失败（没给名字 / 名字查不到）**不在这里拦**：保持原样交给
        // `decide`，它会给出具体原因（参数校验不通过 / 未授权），
        // 比这里静默吞掉好。
        for block in all_content.iter_mut() {
            let ContentBlock::ToolUse { name, input, via_invoke, .. } = block else {
                continue;
            };
            if name != "tool_invoke" {
                continue;
            }
            let inner = input.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if inner.is_empty() || registry.lookup_by_api_name(&inner).is_none() {
                continue;
            }
            // `params` 缺省时给空对象：无参工具的 `params` 就是 `{}`，
            // 不是「没传」—— 后者会让 `execute_with` 里的取值全部落空。
            *input = input.get("params").cloned().unwrap_or_else(|| serde_json::json!({}));
            *name = inner;
            *via_invoke = true;
        }

        // ── 第四步：将流式收集的完整 assistant 消息持久化到数据库 ──
        // 「空内容且没有截断标记」才是真的什么都没返回；只有截断标记时同样要落库,
        // 那正是要告诉用户的信息。
        if all_content.is_empty() && truncated.is_none() {
            eprintln!("🚫 [loop] 模型返回空响应，结束本轮");
            let _ = tx.send(SseEvent::Error { message: "LLM 返回空响应".to_string() }).await;
            break;
        }
        let mut content_json: Vec<Value> = all_content
            .iter()
            .map(|b| match b {
                ContentBlock::Text { text } => serde_json::json!({"type": "text", "text": text}),
                ContentBlock::Thinking { thinking, signature } => {
                    serde_json::json!({
                        "type": "thinking",
                        "thinking": thinking,
                        "signature": signature,
                    })
                }
                ContentBlock::ToolUse { id, name, input, via_invoke } => {
                    let mut v = serde_json::json!({
                        "type": "tool_use", "id": id, "name": name, "input": input
                    });
                    // 只落库、不发模型：DB 里留一份标记，前端历史据此画「↳」。
                    // `via_invoke` 为 false 时不写这个键，历史数据保持原样。
                    if *via_invoke {
                        v["via_invoke"] = serde_json::Value::Bool(true);
                    }
                    v
                }
                _ => serde_json::json!({}),
            })
            .collect();

        // 标记**只进 content_json，绝不进 all_content**。两条理由：
        // 1. all_content 会被 push 进 messages、进而序列化进下一次请求，模型不该看到它；
        // 2. `load_session_messages` 会跳过未知类型，所以它落库后对模型不可见、
        //    对 `GET /api/sessions/{id}` 可见 —— 这正是「继续」能扛过刷新的原理。
        if let Some(reason) = truncated {
            content_json.push(serde_json::json!({
                "type": "truncated",
                "level": trust.level,
                "max_tokens": trust.max_tokens,
                "reason": reason,
            }));
        }
        MessageRepository::create_with_id(
            db,
            message_id,
            session_id,
            "assistant",
            &content_json,
            step_id,
            if keep_turn { Some("keep") } else { None },
            None,
            &outcome.usage,
        )
            .await
            .map_err(|e| format!("save assistant message: {e}"))?;

        // 落库成功 ⇒ 这条消息的事件没必要再重发（刷新时前端读库就能拿到）。
        // 必须在 `?` 之后 —— 写库失败还往前走，消息就真丢了。
        tx.persisted();

        // 追加到内存中的消息列表，供下一轮 LLM 调用时作为上下文
        messages.push(AnthropicMessage {
            role: "assistant".to_string(),
            content: all_content.clone(),
        });

        // ── 第五步：按结束方式分流 ──
        // 这里以前是一个 `stop_reason == "end_turn"` 判断加一个
        // 「没有 tool_use 就退出」的兜底 —— 那正是病根。现在改为对 `kind` 穷尽匹配，
        // 「被砍断」有自己的一条路，不可能再掉进「正常结束」里。
        match kind {
            // 模型自己说完了 —— 唯一真正的正常收尾
            StopKind::Complete => {
                eprintln!("✅ [loop] 正常说完，退出循环");
                SessionRepository::touch(db, session_id)
                    .await
                    .map_err(|e| format!("db: {e}"))?;
                break;
            }
            // 被砍断 / 说不清 —— 明确停下，把要不要接着跑的决定权交回用户
            StopKind::TruncatedMaxTokens | StopKind::TruncatedUnknown => {
                eprintln!("✂️ [loop] 本轮被截断（{kind:?}），停下等用户决定");
                SessionRepository::touch(db, session_id)
                    .await
                    .map_err(|e| format!("db: {e}"))?;
                let _ = tx
                    .send(SseEvent::Truncated {
                        level: trust.level,
                        max_tokens: trust.max_tokens,
                        reason: truncated.unwrap_or("unknown").to_string(),
                    })
                    .await;
                break;
            }
            // 继续往下：执行工具，然后进入下一轮
            StopKind::Tools => {}
        }

        // 从 assistant 回复中提取所有 tool_use 块。
        // `kind == Tools` 时 `truncated` 必为 `None`，所以上面的 retain 没删过东西，
        // 这里提取到的就是完整的工具调用。
        let tool_uses: Vec<_> = all_content
            .iter()
            .filter_map(|b| {
                if let ContentBlock::ToolUse { id, name, input, via_invoke } = b {
                    Some((id.clone(), name.clone(), input.clone(), *via_invoke))
                } else {
                    None
                }
            })
            .collect();

        // ── 第六步：处理工具调用 ──
        let msg_id_str = message_id.to_string();
        let call_ctx = super::tool_exec::CallCtx {
            db, session_id, step_id, registry,
            pending_notifies: &pending_notifies, approvals: &approvals,
            tx: &tx, msg_id: &msg_id_str,
            live: &live, staging: &staging,
        };
        let (tool_results, interrupted) = super::tool_exec::resolve_tool_uses(
            &tool_uses, &call_ctx, &effective,
        ).await?;

        // ── 第七步：追加 tool_result 到 LLM 上下文，继续下一轮 ──
        // 合并到最后一个 user 消息（如果存在），避免同一 assistant 消息的
        // tool_result 分散在多个连续的 user 消息中。
        if !tool_results.is_empty() {
            if let Some(last) = messages.last_mut().filter(|m| m.role == "user") {
                last.content.extend(tool_results);
            } else {
                messages.push(AnthropicMessage {
                    role: "user".to_string(),
                    content: tool_results,
                });
            }
        }

        // 用户中断：本批剩余工具已补「已被拒绝」结果落库，历史已完整。
        // 直接收尾，不再发起下一轮 LLM 调用（连接已断，发了也没意义）。
        if interrupted {
            SessionRepository::touch(db, session_id)
                .await
                .map_err(|e| format!("db: {e}"))?;
            break;
        }
    }

    // 不再在这里发 `done` —— run 收尾时统一补（见 `hub.rs` 的 `finish`）。
    // 那样连「中途 panic」也能让前端收到结束，而不只是正常跑完的那条路径。
    Ok(())
}

// ── 一轮调用是怎么结束的 ────────────────────────────────────────────────────
//
// 这层归类是这次修复的核心：以前只有「end_turn 就正常结束」加一个「没有
// tool_use 也当正常结束」的兜底，于是**截断和完成无法区分**。把结束方式
// 显式枚举出来，`run_agent_loop` 就必须对每一种都表态。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopKind {
    /// 模型明确说完了（`end_turn` / `stop_sequence`），或错误已经上报过
    Complete,
    /// 有工具要执行，继续下一轮
    Tools,
    /// 撞上了信任度档位的输出上限
    TruncatedMaxTokens,
    /// 流在没有任何结束标记的情况下结束了
    TruncatedUnknown,
}

/// 判定顺序是有讲究的：
///
/// 1. `max_tokens` **最先判** —— 截断轮次里可能带着半截 `tool_use`，
///    绝不能掉进 `Tools` 分支拿残缺参数去执行。
/// 2. `had_error && stop_reason 为空` 归为 `Complete`：流读失败时
///    `collect_stream` 已经发过 `SseEvent::Error` 了，界面上有可见反馈，
///    再报一次「截断」只是噪音。
/// 3. 其余有空 `stop_reason`（`refusal` / `pause_turn` / provider 没给）一律
///    当异常中断 —— 宁可多给用户一个「继续」，也不要再无声停住。
fn classify_stop(stop_reason: &str, had_error: bool, has_tools: bool) -> StopKind {
    match stop_reason {
        "max_tokens" => StopKind::TruncatedMaxTokens,
        "end_turn" | "stop_sequence" => StopKind::Complete,
        "" if had_error => StopKind::Complete,
        _ if has_tools => StopKind::Tools,
        _ => StopKind::TruncatedUnknown,
    }
}

/// 需要向用户交代「本轮被中断了」时，给出机器可读的原因；否则 `None`。
fn truncated_reason(kind: StopKind) -> Option<&'static str> {
    match kind {
        StopKind::TruncatedMaxTokens => Some("max_tokens"),
        StopKind::TruncatedUnknown => Some("unknown"),
        StopKind::Complete | StopKind::Tools => None,
    }
}

/// 角色默认的状态勾选。会话没覆盖时用它。
fn role_states(sop_config: &Option<SopConfig>) -> Vec<String> {
    sop_config
        .as_ref()
        .map(|c| c.state_selection.clone())
        .unwrap_or_default()
}

/// 模型能看见哪些工具，只在这里决定。
///
/// 白名单照旧；角色开了元工具，再把对应的元工具**追加**上去（不看白名单）。
/// 具体发哪几个由 `meta::api_names` 按三个开关决定。
fn tool_list(registry: &ToolRegistry, sop_config: &Option<SopConfig>) -> Vec<Value> {
    let mut out = match sop_config {
        Some(config) => registry.to_anthropic_tools_filtered(&config.tool_auto_run),
        None => registry.to_anthropic_tools(),
    };
    let meta = crate::tools::meta::api_names(sop_config.as_ref());
    if !meta.is_empty() {
        out.extend(registry.to_anthropic_tools_filtered(&meta));
    }
    out
}


/// 角色配置叠加工作模式，得到**裁决用**的那张表（C 方案：同名以模式为准）。
///
/// 返回副本而不是就地改：`sop_config` 在整个循环里反复用，写回去会让上一轮
/// 模式的工具残留到下一轮，用户切走模式后旧工具还在放行。
///
/// 只给裁决用。**下发（tools 数组）永远用原始 `sop_config`** —— 模式里的工具
/// 不该直接暴露给模型，它们靠 `tool.list` 被发现、按名字直接调用。
fn merged(sop_config: &Option<SopConfig>, mode: Option<&ModeConfig>) -> Option<SopConfig> {
    let mut config = sop_config.clone();
    if let (Some(c), Some(m)) = (config.as_mut(), mode) {
        c.merge_mode(m);
    }
    config
}

/// 加载会话当前的工作模式（路径 B 的放行策略）。
///
/// 现读不缓存：用户可能在会话中途切模式，而「切完立即生效」是这个设计的
/// 全部意义。读不到（没配模式 / 模式被删）就返回 `None` —— 那时路径 B 一律
/// 拒绝，这是安全的一侧。
async fn load_mode(
    db: &DatabaseConnection,
    sops: &crate::sop::SopRegistry,
    session_id: Uuid,
    sop_config: &Option<SopConfig>,
) -> Option<ModeConfig> {
    let sea = db;
    // 会话级覆盖优先，没有就用角色的默认模式。
    let mode_id = crate::repositories::session::SessionRepository::mode_id(sea, session_id)
        .await
        .ok()
        .flatten()
        .or_else(|| sop_config.as_ref().and_then(|c| c.mode_id))?;

    // 模式定义来自会话绑定的那份 SOP，不查 `work_modes` 表。
    let sop_name = crate::repositories::session::SessionRepository::sop_name(sea, session_id)
        .await
        .ok()
        .flatten()?;
    let sop = sops.get(&sop_name)?;
    let mode = sop.spec.modes.get(&mode_id)?;

    // 策略链：模式里只写策略名，脚本到顶层 `policies` 库里查。
    let mut tool_policies: std::collections::HashMap<String, crate::agent::policy::Chains> =
        Default::default();
    for (tool, names) in &mode.policies {
        let mut chains = crate::agent::policy::Chains::default();
        for name in names {
            let Some(def) = sop.spec.policies.get(name) else {
                // 名字拼错在校验期已拦；运行期兜底跳过，不让整轮跑挂。
                continue;
            };
            let p = crate::agent::policy::Policy {
                name: if def.name.is_empty() { name.clone() } else { def.name.clone() },
                tool: def.tool.clone(),
                kind: def.kind.clone(),
                script: def.script.clone(),
            };
            match def.kind.as_str() {
                "blacklist" => chains.blacklist.push(p),
                "whitelist" => chains.whitelist.push(p),
                _ => {}
            }
        }
        tool_policies.insert(tool.clone(), chains);
    }

    // danger **只来自本 SOP 文件**：`spec.policies` 里 `kind: danger` 的条目。
    //
    // 以前这里还叠加 DB 的 `policies` 表当兜底，现在没了 —— 策略的定义只有
    // `sop.yaml` 一个来源，不再存在「库里有、文件里没有」这种第二真源。
    // 代价是一份不写 danger 的 SOP 没有任何危险拦截，这是有意的：
    // 拦截规则属于流程，跟着流程走，不该由一份看不见的全局表暗中生效。
    // danger 不需要在 `modes.*.policies` 里绑定 —— 按策略自身的 `tool` 匹配。
    let mut global_danger: Vec<crate::agent::policy::Policy> = Vec::new();

    for (key, def) in &sop.spec.policies {
        if def.kind != "danger" {
            continue;
        }
        global_danger.push(crate::agent::policy::Policy {
            name: if def.name.is_empty() { key.clone() } else { def.name.clone() },
            tool: def.tool.clone(),
            kind: def.kind.clone(),
            script: def.script.clone(),
        });
    }

    Some(ModeConfig {
        // spec 里是保序的 `IndexMap`，运行时只做查表，转成 `HashMap` 即可。
        tool_auto_run: mode.auto_run.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        tool_policies,
        global_danger,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_stop_truth_table() {
        use StopKind::*;

        // 正常收尾
        assert_eq!(classify_stop("end_turn", false, false), Complete);
        assert_eq!(classify_stop("stop_sequence", false, false), Complete);

        // 有工具 → 继续跑
        assert_eq!(classify_stop("tool_use", false, true), Tools);

        // 撞上信任度上限：有没有工具块都是截断
        assert_eq!(classify_stop("max_tokens", false, true), TruncatedMaxTokens);
        assert_eq!(classify_stop("max_tokens", false, false), TruncatedMaxTokens);

        // 错误已经上报过 → 不再重复报「截断」
        assert_eq!(classify_stop("", true, false), Complete);

        // 说不清的结束一律当中断，绝不当成「说完了」
        assert_eq!(classify_stop("", false, false), TruncatedUnknown);
        assert_eq!(classify_stop("refusal", false, false), TruncatedUnknown);
    }

    #[test]
    fn truncation_never_runs_tools() {
        // 截断轮次即便带回了 tool_use 也不能走 Tools —— 那些参数可能是半截的。
        assert_eq!(classify_stop("max_tokens", false, true), StopKind::TruncatedMaxTokens);
        assert_eq!(truncated_reason(StopKind::TruncatedMaxTokens), Some("max_tokens"));
        assert_eq!(truncated_reason(StopKind::Tools), None);
        assert_eq!(truncated_reason(StopKind::Complete), None);
    }
}

