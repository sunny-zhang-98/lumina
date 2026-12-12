use crate::models::agent_types::{
    AnthropicMessage, ContentBlock, LlmClient, ModeConfig, SopConfig, SseEvent, SystemBlock,
    ThinkingConfig, TokenUsage,
};
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::tools::ToolRegistry;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use uuid::Uuid;

use super::context::apply_actions;
use super::env::RunEnv;
use super::round_policy::{tool_list, RoundPolicy};
use super::state;
use super::stream::collect_stream;

// ── Agent Loop ───────────────────────────────────────────────────────────────

/// 跑一轮对话的主循环。
pub async fn run_agent_loop(env: &RunEnv) -> Result<(), String> {
    AgentLoop::new(env).run().await
}

/// 一次对话的执行器。
///
/// 一轮 = 一次 `stream_round` + 一次 `execute_tools`，产物经 [`RoundOutcome`]
/// 传递，不靠共享局部变量。`self` 上只留跨轮存活的几样：消息历史、注入器、
/// 轮次计数。
pub struct AgentLoop<'a> {
    env: &'a RunEnv,
    /// 滚动上下文。resume 时从 DB 载入，之后每轮追加 assistant / tool_result。
    messages: Vec<AnthropicMessage>,
    /// 状态注入器。**有内部节流窗口**（见 `agent::state`），所以必须跨轮存活，
    /// 不能每轮新建 —— 新建等于把节流窗口丢掉，快循环时会反复打插件。
    injector: state::StateInjector,
    /// 会话 id 的字符串形态，注入器按它分组取状态。
    session_id_str: String,
    /// 已执行的轮次。用于 `max_iterations` 上限检查。
    iterations: u32,
    /// 载入历史时记下的「最后一条 assistant 消息的 DB id」。
    ///
    /// resume 要找承载悬空 `tool_use` 的那条消息，而它必然是最后一条 assistant
    /// —— `load_history` 已经把消息全捞上来了，顺手记下就好，不必再全表扫一遍。
    last_assistant_id: Option<String>,
}

/// 一轮 LLM 调用的产物。已落库、已进上下文，调用方只需要决定「接下来干什么」。
struct RoundOutcome {
    /// 这条 assistant 消息的 id。工具结果 / 预览要锚定它。
    message_id: Uuid,
    /// 本轮的完整内容块（已展开 `tool.invoke`、截断轮次已滤掉 tool_use）。
    content: Vec<ContentBlock>,
    /// 这一轮是怎么结束的。截断原因可由它推出（`truncated_reason`），不另存。
    kind: StopKind,
}

impl<'a> AgentLoop<'a> {
    fn new(env: &'a RunEnv) -> Self {
        Self {
            env,
            messages: Vec::new(),
            injector: state::StateInjector::new((*env.state.plugins).clone()),
            session_id_str: env.spec.session_id.to_string(),
            iterations: 0,
            last_assistant_id: None,
        }
    }

    /// 跑到这一轮对话彻底结束。三种收尾都在这：说完、被截断、用户中断。
    ///
    /// `done` 事件不在这里发 —— 由 `hub` 的 `RunGuard::drop` 统一补，连 panic
    /// 也能让前端收到结束。
    async fn run(&mut self) -> Result<(), String> {
        self.load_history().await?;
        self.finish_pending_tools().await?;

        loop {
            self.iterations += 1;
            eprintln!(
                "🔁 [loop] 第 {} 轮开始 | 会话={} 历史消息={} 条",
                self.iterations,
                self.env.spec.session_id,
                self.messages.len()
            );
            if self.iteration_limit_reached().await {
                break;
            }

            // 每轮刷新配置：SOP 绑定后不可换，但工作模式可能中途被切 ——
            // 「切完立即生效」是这个设计的全部意义。模式从 `env.live` 现读，
            // 不再每轮查库（`SessionSnapshot` 已删）。
            let policy = RoundPolicy::load(self.env);

            // `None` = 模型返回空响应，错误已经发过了，直接收场。
            let Some(round) = self.stream_round(&policy).await? else {
                break;
            };

            match round.kind {
                // 模型自己说完了 —— 唯一真正的正常收尾
                StopKind::Complete => {
                    eprintln!("✅ [loop] 正常说完，退出循环");
                    self.touch().await?;
                    break;
                }
                // 被砍断 / 说不清 —— 明确停下，把要不要接着跑的决定权交回用户
                StopKind::TruncatedMaxTokens | StopKind::TruncatedUnknown => {
                    eprintln!("✂️ [loop] 本轮被截断（{:?}），停下等用户决定", round.kind);
                    self.touch().await?;
                    let _ = self
                        .env
                        .tx
                        .send(SseEvent::Truncated {
                            level: self.env.spec.trust.level,
                            max_tokens: self.env.spec.trust.max_tokens,
                            reason: truncated_reason(round.kind)
                                .unwrap_or("unknown")
                                .to_string(),
                        })
                        .await;
                    break;
                }
                // 继续往下：执行工具，然后进入下一轮
                StopKind::Tools => {
                    let interrupted = self
                        .execute_tools(&round.content, &policy, round.message_id)
                        .await?;
                    if interrupted {
                        self.touch().await?;
                        break;
                    }
                }
            }
        }

        Ok(())
    }

    /// 从 DB 载入当前分支的历史消息，按窗口 + 标记渲染后作为上下文。
    ///
    /// caller（`chat_stream` / `approve_tool`）已经事先把用户消息 / 审批结果写入了 DB。
    async fn load_history(&mut self) -> Result<(), String> {
        let env = self.env;
        let session = SessionRepository::find_by_id(&env.state.sea_db, env.spec.session_id)
            .await
            .map_err(|e| format!("db: {e}"))?
            .ok_or_else(|| "session not found".to_string())?;
        // 喂 LLM 的路径不带 scene —— Anthropic API 只认 user / assistant。
        let msgs = MessageRepository::find_path(
            &env.state.sea_db,
            env.spec.session_id,
            session.active_branch_id,
            false,
        )
        .await
        .map_err(|e| format!("db: {e}"))?;
        self.last_assistant_id = msgs
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .map(|m| m.id.to_string());
        self.messages = apply_actions(
            &msgs,
            session.win_from,
            session.win_summarize,
            &env.state.registry,
            // 吃不下图就把图片块降级成文字 —— 见 `apply_actions` 的 `vision` 说明。
            env.vision(),
        );
        Ok(())
    }

    /// resume：补跑最后一条 assistant 消息里**没有配对 tool_result** 的 tool_use。
    ///
    /// 刷新 / 重启之后审批结果已经落库，但工具本身还没执行 —— 这里把它们补上，
    /// 否则历史里会留下悬空的 `tool_use`，下一轮请求会被 API 拒掉。
    async fn finish_pending_tools(&mut self) -> Result<(), String> {
        let env = self.env;
        let pending: Vec<_> = self
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "assistant")
            .map(|last| {
                last.content
                    .iter()
                    .filter_map(|b| {
                        if let ContentBlock::ToolUse { id, name, input, via_invoke } = b {
                            let resolved = self.messages.iter().any(|m| {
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

        if pending.is_empty() {
            return Ok(());
        }

        // 找到包含 pending tool_use 的 assistant 消息的 DB ID
        // id 在 `load_history` 里记下来了 —— 不必再全表扫一遍消息。
        let msg_id = self.last_assistant_id.clone().unwrap_or_default();

        // resume 不在循环内，没有主循环那份 `RoundPolicy` —— 这里单独读一次，
        // 否则上次的 tool_use 若是「模式工具」会被当成未授权拒掉。
        let policy = RoundPolicy::load(env);
        let (results, _) = super::tool_exec::resolve_tool_uses(
            &pending,
            env,
            &msg_id,
            &policy.effective,
            policy.mode.as_ref(),
        )
        .await?;
        self.push_tool_results(results);
        Ok(())
    }

    /// 一轮完整的 LLM 调用：组装 system → 流式读取 → 归类 → 落库 → 进上下文。
    ///
    /// 返回 `None` 表示模型返回了空响应（错误事件已发），调用方应当直接收场。
    async fn stream_round(
        &mut self,
        policy: &RoundPolicy<'_>,
    ) -> Result<Option<RoundOutcome>, String> {
        let env = self.env;

        // 下发只看角色层（不合并工作模式）—— 模式里的工具靠 `tool.list` 被发现、
        // 按名字直接调用，放行由 `policy.effective` 兜住。
        let tools = tool_list(&env.state.registry, policy.role);
        let selection = super::round_policy::state_selection(&env.live, policy.role);

        // 预生成 message_id，先通知前端创建消息气泡。
        let message_id = Uuid::new_v4();
        let _ = env
            .tx
            .send(SseEvent::MessageStart {
                message_id: message_id.to_string(),
            })
            .await;

        let mut all_content: Vec<ContentBlock> = Vec::new();
        let mut current_text = String::new();

        // 状态注入：每轮 LLM 调用前重取，而不是每次用户发言前 —— 工具调用本身
        // 会改变状态（模型刚写完文件，下一轮就该看到新内容）。
        // 静态角色提示与动态环境状态分成两个 block，状态块在最末（见 `SystemBlock`）。
        let mut system_blocks: Vec<SystemBlock> = Vec::new();
        if let Some(p) = policy.role.as_ref().map(|c| c.system_prompt.as_str()) {
            system_blocks.push(SystemBlock::text(p));
        }
        if let Some(block) = self
            .injector
            .collect(&self.session_id_str, &selection)
            .await
        {
            system_blocks.push(SystemBlock::text(block));
        }
        let system = if system_blocks.is_empty() {
            None
        } else {
            Some(&system_blocks[..])
        };

        // 实时开关：think / model 在这里现读，永不在 loop 入口缓存 ——
        // 缓存住就变成「下一轮才生效」，而需求是改完立即影响下一次 LLM call。
        // 已经发出去的请求撤回不了，所以粒度就是「下一次 call」。
        //
        // 思考开关：流程节点 / 聊天页显式写了就以它为准（`thinking_override`），
        // 否则跟随会话的实时开关。
        let thinking_on = env
            .spec
            .thinking_override
            .unwrap_or_else(|| env.live.thinking());
        let thinking_now = match thinking_on {
            true => ThinkingConfig::Enabled {
                budget_tokens: env.spec.trust.budget_tokens,
            },
            false => ThinkingConfig::Disabled,
        };
        let model_now = env.live.model_id.read().unwrap().clone();
        let llm_now;
        // 读锁只在组装 client 时短暂持有，不能跨 await。
        let llm: &LlmClient = match model_now.as_deref() {
            Some(m) => {
                let picked = {
                    let r = env.state.model_resolver.read().await;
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
                    // 设了但已失效（模型被删）→ 用本轮兜底的那个
                    None => &env.spec.llm,
                }
            }
            None => &env.spec.llm,
        };

        let stream = llm
            .chat_stream(
                &self.messages,
                &tools,
                system,
                Some(thinking_now),
                env.spec.trust.max_tokens,
            )
            .await?;
        let outcome = collect_stream(stream, &mut all_content, &mut current_text, &env.tx).await;
        eprintln!(
            "📥 [loop] 流结束 | 停止原因={:?} 出错={} 内容块={} 用量 in={} out={}",
            outcome.stop_reason,
            outcome.had_error,
            all_content.len(),
            outcome.usage.input_tokens,
            outcome.usage.output_tokens
        );

        // 用量：先发给前端，再随消息落库 —— 顺序是有意的。这一轮可能因为
        // 「返回空响应」直接收场，那条路径不会写 DB，但 token 是**真花了**。
        let _ = env
            .tx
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

        // 归类本轮的结束方式。必须在落库**之前**判定：截断标记要随这条 assistant
        // 消息一起写进 DB，否则刷新页面后「继续」按钮就没了。
        let has_tools = all_content
            .iter()
            .any(|b| matches!(b, ContentBlock::ToolUse { .. }));
        let kind = classify_stop(&outcome.stop_reason, outcome.had_error, has_tools);
        eprintln!("🚦 [loop] 归类={kind:?} 有工具={has_tools}");
        let truncated = truncated_reason(kind);

        // 截断轮次的 tool_use 参数可能是半截 JSON，一律丢弃。
        if truncated.is_some() {
            all_content.retain(|b| !matches!(b, ContentBlock::ToolUse { .. }));
        }

        // 落库前把 `tool.invoke` 改写成内层工具，后面就是普通调用。
        // 展开失败不在这里拦，交给 `decide` 报具体原因。
        expand_invocations(&mut all_content, &env.state.registry);

        // 「空内容且没有截断标记」才是真的什么都没返回；只有截断标记时同样要落库，
        // 那正是要告诉用户的信息。
        if all_content.is_empty() && truncated.is_none() {
            eprintln!("🚫 [loop] 模型返回空响应，结束本轮");
            let _ = env
                .tx
                .send(SseEvent::Error {
                    message: "LLM 返回空响应".to_string(),
                })
                .await;
            return Ok(None);
        }

        self.persist_assistant(message_id, &all_content, truncated, &outcome.usage)
            .await?;
        env.tx.persisted();

        // 追加到内存中的消息列表，供下一轮 LLM 调用时作为上下文
        self.messages.push(AnthropicMessage {
            role: "assistant".to_string(),
            content: all_content.clone(),
        });

        Ok(Some(RoundOutcome {
            message_id,
            content: all_content,
            kind,
        }))
    }

    /// 把这一轮的 assistant 消息写库（含截断标记与用量）。
    async fn persist_assistant(
        &self,
        message_id: Uuid,
        content: &[ContentBlock],
        truncated: Option<&'static str>,
        usage: &TokenUsage,
    ) -> Result<(), String> {
        let env = self.env;
        let mut content_json: Vec<Value> = content
            .iter()
            .map(|b| match b {
                ContentBlock::Text { text } => serde_json::json!({"type": "text", "text": text}),
                ContentBlock::Thinking {
                    thinking,
                    signature,
                } => {
                    serde_json::json!({
                        "type": "thinking",
                        "thinking": thinking,
                        "signature": signature,
                    })
                }
                ContentBlock::ToolUse {
                    id,
                    name,
                    input,
                    via_invoke,
                } => {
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
        // 1. all_content 会被 push 进 messages、序列化进下一次请求，模型不该看到它；
        // 2. `load_session_messages` 会跳过未知类型，所以它落库后对模型不可见、
        //    对 `GET /api/sessions/{id}` 可见 —— 这正是「继续」能扛过刷新的原理。
        if let Some(reason) = truncated {
            content_json.push(serde_json::json!({
                "type": "truncated",
                "level": env.spec.trust.level,
                "max_tokens": env.spec.trust.max_tokens,
                "reason": reason,
            }));
        }

        MessageRepository::create_with_id(
            &env.state.sea_db,
            message_id,
            env.spec.session_id,
            "assistant",
            &content_json,
            env.spec.step_id,
            if env.spec.keep_turn {
                Some("keep")
            } else {
                None
            },
            None,
            usage,
        )
        .await
        .map_err(|e| format!("save assistant message: {e}"))?;
        Ok(())
    }

    /// 执行本轮的全部工具调用，并把结果接回上下文。
    ///
    /// 返回 `true` = 用户中断了连接，本批剩余工具已被补成「已拒绝」，调用方应当收场。
    async fn execute_tools(
        &mut self,
        content: &[ContentBlock],
        policy: &RoundPolicy<'_>,
        message_id: Uuid,
    ) -> Result<bool, String> {
        // `kind == Tools` 时截断必为 `None`，所以 `stream_round` 的 retain 没删过
        // 东西，这里提取到的就是完整的工具调用。
        let tool_uses: Vec<_> = content
            .iter()
            .filter_map(|b| {
                if let ContentBlock::ToolUse {
                    id,
                    name,
                    input,
                    via_invoke,
                } = b
                {
                    Some((id.clone(), name.clone(), input.clone(), *via_invoke))
                } else {
                    None
                }
            })
            .collect();

        let msg_id_str = message_id.to_string();
        let (tool_results, interrupted) = super::tool_exec::resolve_tool_uses(
            &tool_uses,
            self.env,
            &msg_id_str,
            &policy.effective,
            policy.mode.as_ref(),
        )
        .await?;
        self.push_tool_results(tool_results);
        Ok(interrupted)
    }

    /// 把工具结果接回上下文。
    ///
    /// 合并到最后一个 user 消息（如果存在），避免同一 assistant 消息的
    /// tool_result 分散在多个连续的 user 消息中 —— 那违反 Anthropic API 约束。
    ///
    /// **结果必须排在前面**，不能直接 `extend` 追加到末尾。
    /// DeepSeek 文档（Anthropic 兼容）与 Anthropic 官方都要求：回复工具调用时，
    /// 所有 `tool_result` 块必须放在文本块、图片块**之前**。追加到末尾的话，
    /// 一条「先发图再调工具」的消息合并后就成了 `[image, text, tool_result]`，
    /// 顺序违规，请求会被拒。
    fn push_tool_results(&mut self, results: Vec<ContentBlock>) {
        if results.is_empty() {
            return;
        }
        if let Some(last) = self.messages.last_mut().filter(|m| m.role == "user") {
            // 保持结果之间的原有顺序，只是整体前插到已有内容之前。
            let mut merged = results;
            merged.append(&mut last.content);
            last.content = merged;
        } else {
            self.messages.push(AnthropicMessage {
                role: "user".to_string(),
                content: results,
            });
        }
    }

    /// 轮次上限检查。超了就发一条错误事件并返回 `true`。
    ///
    /// `None` 或 `0` 表示不限制。
    async fn iteration_limit_reached(&self) -> bool {
        let Some(limit) = self.env.spec.max_iterations else {
            return false;
        };
        if limit == 0 || self.iterations <= limit {
            return false;
        }
        let _ = self
            .env
            .tx
            .send(SseEvent::Error {
                message: format!("达到最大循环次数（{} 轮）", limit),
            })
            .await;
        true
    }

    /// 刷新会话的 `updated_at`。
    async fn touch(&self) -> Result<(), String> {
        SessionRepository::touch(&self.env.state.sea_db, self.env.spec.session_id)
            .await
            .map_err(|e| format!("db: {e}"))
    }
}

/// 把 `tool.invoke` 改写成它要执行的那个工具。
///
/// `id` 沿用外层（模型眼里是同一次调用），只换 `name` / `input` 并打
/// `via_invoke` 标记。找不到内层工具时**原样保留**，让 `decide` 报具体错误。
fn expand_invocations(content: &mut [ContentBlock], registry: &ToolRegistry) {
    for block in content.iter_mut() {
        let ContentBlock::ToolUse {
            name,
            input,
            via_invoke,
            ..
        } = block
        else {
            continue;
        };
        if name != "tool_invoke" {
            continue;
        }
        let inner = input
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if inner.is_empty() || registry.lookup_by_api_name(&inner).is_none() {
            continue;
        }
        // `params` 缺省时给空对象：无参工具的 `params` 就是 `{}`，不是「没传」
        // —— 后者会让 `execute_with` 里的取值全部落空。
        *input = input
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        *name = inner;
        *via_invoke = true;
    }
}

// ── 一轮调用是怎么结束的 ────────────────────────────────────────────────────
//
// 这层归类是这次修复的核心：以前只有「end_turn 就正常结束」加一个「没有
// tool_use 也当正常结束」的兜底，于是**截断和完成无法区分**。把结束方式
// 显式枚举出来，`AgentLoop::run` 就必须对每一种都表态。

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
        assert_eq!(
            classify_stop("max_tokens", false, false),
            TruncatedMaxTokens
        );

        // 错误已经上报过 → 不再重复报「截断」
        assert_eq!(classify_stop("", true, false), Complete);

        // 说不清的结束一律当中断，绝不当成「说完了」
        assert_eq!(classify_stop("", false, false), TruncatedUnknown);
        assert_eq!(classify_stop("refusal", false, false), TruncatedUnknown);
    }

    #[test]
    fn truncation_never_runs_tools() {
        // 截断轮次即便带回了 tool_use 也不能走 Tools —— 那些参数可能是半截的。
        assert_eq!(
            classify_stop("max_tokens", false, true),
            StopKind::TruncatedMaxTokens
        );
        assert_eq!(
            truncated_reason(StopKind::TruncatedMaxTokens),
            Some("max_tokens")
        );
        assert_eq!(truncated_reason(StopKind::Tools), None);
        assert_eq!(truncated_reason(StopKind::Complete), None);
    }

    /// `tool.invoke` 展开成内层工具；找不到内层工具的**原样保留**，交给执行层报错。
    #[test]
    fn expand_invocations_rewrites_only_known_targets() {
        let registry = ToolRegistry::new();
        registry
            .register(std::sync::Arc::new(super::tests::StubTool))
            .unwrap();

        let mut content = vec![
            // 能展开：内层工具存在
            ContentBlock::ToolUse {
                id: "a".into(),
                name: "tool_invoke".into(),
                input: serde_json::json!({"name": "fs_read_file", "params": {"path": "x"}}),
                via_invoke: false,
            },
            // 不展开：内层工具不存在
            ContentBlock::ToolUse {
                id: "b".into(),
                name: "tool_invoke".into(),
                input: serde_json::json!({"name": "nobody.knows"}),
                via_invoke: false,
            },
            // 不展开：不是 tool.invoke
            ContentBlock::ToolUse {
                id: "c".into(),
                name: "fs_read_file".into(),
                input: serde_json::json!({}),
                via_invoke: false,
            },
        ];
        expand_invocations(&mut content, &registry);

        let ContentBlock::ToolUse {
            name,
            input,
            via_invoke,
            ..
        } = &content[0]
        else {
            panic!("第一个块应是 tool_use");
        };
        assert_eq!(name, "fs_read_file");
        assert_eq!(input, &serde_json::json!({"path": "x"}));
        assert!(*via_invoke, "展开后要打上 via_invoke 标记");

        let ContentBlock::ToolUse { name, input, .. } = &content[1] else {
            panic!("第二个块应是 tool_use");
        };
        assert_eq!(name, "tool_invoke", "查不到内层工具必须原样保留");
        assert!(input.get("name").is_some(), "原始参数不能被吃掉");

        let ContentBlock::ToolUse {
            name, via_invoke, ..
        } = &content[2]
        else {
            panic!("第三个块应是 tool_use");
        };
        assert_eq!(name, "fs_read_file");
        assert!(!*via_invoke);
    }

    /// 展开时 `params` 缺省要补成 `{}`，而不是留下「没传」。
    #[test]
    fn expand_invocations_defaults_params_to_empty_object() {
        let registry = ToolRegistry::new();
        registry
            .register(std::sync::Arc::new(super::tests::StubTool))
            .unwrap();

        let mut content = vec![ContentBlock::ToolUse {
            id: "a".into(),
            name: "tool_invoke".into(),
            input: serde_json::json!({"name": "fs_read_file"}),
            via_invoke: false,
        }];
        expand_invocations(&mut content, &registry);

        let ContentBlock::ToolUse { input, .. } = &content[0] else {
            panic!("应是 tool_use");
        };
        assert_eq!(input, &serde_json::json!({}));
    }

    /// 供上面的测试用：一个名字叫 `fs.read_file` 的空工具。
    struct StubTool;

    #[async_trait::async_trait]
    impl crate::tools::Tool for StubTool {
        fn def(&self) -> &crate::tools::ToolDef {
            static DEF: std::sync::OnceLock<crate::tools::ToolDef> = std::sync::OnceLock::new();
            DEF.get_or_init(|| crate::tools::ToolDef {
                name: "fs.read_file".into(),
                chinese_name: "读取文件".into(),
                group: String::new(),
                description: String::new(),
                parameters: serde_json::json!({"type": "object"}),
                params_html: String::new(),
                params_text: String::new(),
                result_html: String::new(),
            })
        }
        async fn execute(&self, _input: Value) -> Result<String, String> {
            Ok(String::new())
        }
    }
}
