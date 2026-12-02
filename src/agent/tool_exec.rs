//! 工具调用的统一处理：校验 → 裁决 → 审批 → 执行。
//!
//! 从 `loop.rs` 拆出。整个 agent loop 里**只有这里**执行外部工具，所以策略、
//! 审批、落库这三件事都收在这一个文件，避免散落回 loop 里各处。
//!
//! 结构上分两层：
//!
//! - [`CallCtx`]：一批调用共用的环境（db、会话、审批通道……），只构造一次。
//! - [`InCall`]：**一次**调用。裁决、审批、执行都是它自己的方法，循环里不必
//!   再把十几个参数搬来搬去。
//!
//! 设计与伪代码见 `doc/role-tool-mode.md`。

use crate::models::agent_types::{ContentBlock, SopConfig, SseEvent};
use crate::plugins::protocol::ApprovalMode;
use crate::repositories::session::MessageRepository;
use crate::tools::{Tool, ToolContext, ToolOutcome, ToolRegistry, ToolRender};
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Notify;
use uuid::Uuid;

/// 一批调用共用的环境。只构造一次，逐次调用时传引用。
///
/// 收成结构体而不是逐个传参：这些值要原样往下走三层（裁决 → 审批 → 执行），
/// 逐个传就是十几个参数，改一次签名得动一串调用点。全是借用，不持有所有权。
pub(crate) struct CallCtx<'a> {
    pub db: &'a DatabaseConnection,
    pub session_id: Uuid,
    /// 产生这条消息的流程节点 id。`None` = 用户手打的消息。
    pub step_id: Option<Uuid>,
    pub registry: &'a ToolRegistry,
    pub pending_notifies: &'a Arc<std::sync::Mutex<HashMap<String, Arc<Notify>>>>,
    pub approvals: &'a Arc<std::sync::Mutex<HashMap<String, crate::agent::ApprovalDecision>>>,
    pub tx: &'a crate::agent::hub::RunTx,
    pub msg_id: &'a str,
    /// 会话运行时表。工具需要从这里取「本会话的工作目录」——
    /// 用户在界面上改完目录后，下一次工具调用就该在新目录里干活。
    pub live: &'a Arc<crate::agent::hub::SessionLive>,
    /// 文件工具的预览暂存区（全进程一份）。
    pub staging: &'a Arc<crate::tools::shell::Staging>,
}

/// 裁决结论。审批和执行只看这个，不关心它是谁判出来的。
enum Verdict {
    /// 直接执行
    Allow,
    /// 转人工，附上为什么要问
    Ask { reason: Option<String>, danger: bool },
    /// 拒绝，文案直接回给模型
    Deny(String),
}

/// 一次调用的结局。
enum Flow {
    /// 正常处理完了（结果已经进 `results`），继续下一次
    Next,
    /// 连接断了，整批收尾
    Cut,
}

/// **一次**工具调用。
///
/// 构造时把「认工具、定判谁」做完，之后所有方法都从字段取值，不再收参数 ——
/// 循环体因此只剩一句 `call.execute(...)`。
struct InCall<'a> {
    ctx: &'a CallCtx<'a>,
    /// 模型给的 tool_use id，落库、审批、卡片都靠它锚定
    id: &'a str,
    /// 模型侧的工具名（下划线形态），用于报「未知工具」
    api_name: &'a str,
    /// 原样入参，执行时给工具
    input: &'a Value,
    /// 外层工具（元工具时是 `tool.invoke` 本身）
    tool: Option<Arc<dyn Tool>>,
    /// 内部名，带点
    internal_name: String,
    /// 这次是不是 `tool.invoke`
    is_invoke: bool,
    /// 被裁决的名字：普通工具 = 自己；元工具 = 它想调的内层工具。**只在这一轮借**
    judged_name: String,
    /// 被裁决的参数，同上
    judged_input: Value,
    /// 真正干活的工具：审批权、预览、执行都看它
    inner_tool: Option<Arc<dyn Tool>>,
    /// 本次生效的白名单表（工具名 → 是否免审）。`tool.list` 靠它打标。
    whitelist: HashMap<String, bool>,
}

impl<'a> InCall<'a> {
    /// 段一：认工具、定「判谁」。不查任何配置，纯解析。
    fn new(
        ctx: &'a CallCtx<'a>,
        id: &'a str,
        api_name: &'a str,
        input: &'a Value,
        sop_config: &Option<SopConfig>,
    ) -> Self {
        let tool = ctx.registry.lookup_by_api_name(api_name);
        let internal_name = tool
            .as_ref()
            .map(|t| t.def().name.clone())
            .unwrap_or_else(|| api_name.to_string());
        let is_invoke = internal_name == "tool.invoke";
        let judged_name = if is_invoke {
            input.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string()
        } else {
            internal_name.clone()
        };
        let judged_input: Value = if is_invoke {
            input.get("params").cloned().unwrap_or_default()
        } else {
            input.clone()
        };
        // 元工具真正要操作的是内层工具 —— 外层 `tool` 是 `tool.invoke` 本身，
        // 它的 `approval_mode`、`preview` 和这次要干的事毫无关系。
        let inner_tool = if is_invoke {
            ctx.registry.get(&judged_name)
        } else {
            tool.clone()
        };
        // 白名单给 `tool.list` 打标用。数据源是合并后的 `effective`
        // （调用方传入的 `sop_config`），角色工具 + 模式工具都在里面。
        // 不分 is_invoke：任何工具执行时都能列全量授权表。
        let whitelist = sop_config
            .as_ref()
            .map(|c| c.tool_auto_run.clone())
            .unwrap_or_default();
        Self { ctx, id, api_name, input, tool, internal_name, is_invoke, judged_name, judged_input, inner_tool, whitelist }
    }

    /// 段二：定结论。
    ///
    /// 顺序有讲究：**元工具排在白名单之前**。它们由角色开关直接下发、不在白名单里，
    /// 先查白名单会把它们全部拒掉。三条捷径各自独立，看完就返回。
    fn decide(&self, sop_config: &Option<SopConfig>) -> Verdict {
        // 参数先过关：错了就别浪费后面的判断，模型照着 schema 改一次就能过。
        if let Err(reason) = self.validate() {
            let at = self.short();
            return Verdict::Deny(format!("{at} {reason}"));
        }

        // 捷径一：list / detail 只读，固定放行
        // 捷径二：request 会改角色数据，固定审批。理由由这里给 —— 它的 whitelist
        //         本来是空的，交给 evaluate 只会得到一句没有信息量的「需确认」。
        match self.internal_name.as_str() {
            "tool.list" | "tool.detail" => return Verdict::Allow,
            "tool.request" => {
                return Verdict::Ask {
                    reason: Some("模型申请把这个工具加进当前角色".into()),
                    danger: false,
                }
            }
            _ => {}
        }

        // 正经路径：白名单 + 策略链。
        //
        // 工作模式已由调用方合并进 `sop_config`（传进来的就是 `effective`），
        // 所以这里**不按 is_invoke 分叉**，两条路径共用同一份数据源。
        let (auto_run, chains, danger) = (
            sop_config.as_ref().and_then(|c| c.auto_run_for(&self.judged_name)),
            sop_config
                .as_ref()
                .and_then(|c| c.tool_policies.get(&self.judged_name).cloned())
                .unwrap_or_default(),
            sop_config.as_ref().map(|c| c.global_danger.clone()).unwrap_or_default(),
        );

        let Some(auto_run) = auto_run else {
            return Verdict::Deny(format!(
                "🚫 当前角色未授权使用工具 `{}`，已拒绝执行。",
                self.judged_name
            ));
        };

        match crate::agent::policy::evaluate(&chains, &danger, &self.judged_name, auto_run, &self.judged_input) {
            crate::agent::policy::Decision::Execute => Verdict::Allow,
            crate::agent::policy::Decision::Deny(reason) => Verdict::Deny(if reason.is_empty() {
                format!("🚫 工具策略拒绝了 `{}` 的这次调用，已拒绝执行。", self.judged_name)
            } else {
                format!("🚫 工具策略拒绝了 `{}` 的这次调用：{reason}", self.judged_name)
            }),
            crate::agent::policy::Decision::AskUser { reason, danger } => Verdict::Ask {
                reason: Some(reason).filter(|s| !s.is_empty()),
                danger,
            },
        }
    }

    /// 段三：审批 + 执行。结果直接进 `results`，只回来一个「还继续吗」。
    ///
    /// 中断时不补结果：补齐要知道「本批还剩哪些」，那是调用方的视角。
    async fn execute(
        &self,
        verdict: Verdict,
        results: &mut Vec<ContentBlock>,
    ) -> Flow {
        if let Verdict::Deny(msg) = verdict {
            self.fail(msg, results).await;
            return Flow::Next;
        }

        // 工作目录是**落库**的，而 `SessionLive` 是进程内状态 —— 进程重启后
        // 内存是空的，得先跟库对齐一次，否则工具会误报「没有工作目录」。
        // 已经加载过的话这一步是空操作，不查库。
        self.ctx
            .live
            .ensure_workspace_root(self.ctx.db, self.ctx.session_id)
            .await;

        let tctx = ToolContext::new(
            self.ctx.session_id.to_string(),
            self.id.to_string(),
            self.ctx.live,
            self.ctx.staging.clone(),
        );

        let (auto_run, ask_reason, ask_danger) = match &verdict {
            Verdict::Allow => (true, None, false),
            Verdict::Ask { reason, danger } => (false, reason.clone(), *danger),
            Verdict::Deny(_) => unreachable!(),
        };

        let mut reject_reason: Option<String> = None;
        let mut approved = auto_run;

        // 审批权归插件：不预览、不弹卡片、不等待，直接放行到执行段。
        // 确认发生在插件 invoke 内部；用户拒绝 → invoke 返回 Err(USER_REJECTED)。
        if !auto_run && matches!(&self.inner_tool, Some(t) if t.approval_mode() == ApprovalMode::Plugin) {
            approved = true;
        }

        if !auto_run && !approved {
            // 预览要给内层工具的真实入参：元工具时外层 `input` 是 {name, params} 整包，
            // 拿它去算预览只会算错。`judged_input` 才是被裁决/被执行的那份参数，
            // 与下面卡片用的 `self.judged_input` 同源。
            let preview = match &self.inner_tool {
                Some(t) => t.preview(self.judged_input.clone(), &tctx).await,
                None => None,
            };
            // 预览落库：承载它的 assistant 消息早就写库了，此刻把预览补写回去。
            // 失败静默 —— 事件里仍带着预览。
            if let Some(pv) = &preview {
                if let Err(e) = persist_tool_preview(self.ctx.db, self.ctx.msg_id, self.id, pv).await {
                    eprintln!("⚠️ 预览落库失败（不影响审批）: {e}");
                }
            }
            let _ = self.ctx.tx.send(SseEvent::ToolApprovalRequired {
                message_id: self.ctx.msg_id.to_string(),
                id: self.id.to_string(),
                name: self.judged_name.clone(),
                input: self.judged_input.clone(),
                summary: preview.as_ref().map(|p| p.content.clone()),
                render: preview.and_then(|p| p.render),
                policy_note: ask_reason.filter(|s| !s.is_empty()),
                danger: ask_danger,
            }).await;

            let notify = {
                let mut map = self.ctx.pending_notifies.lock().unwrap();
                map.entry(self.id.to_string()).or_insert_with(|| Arc::new(Notify::new())).clone()
            };
            let alive = tokio::select! {
                _ = notify.notified() => true,
                _ = self.ctx.tx.cancelled() => false,
            };
            let settled = !alive && self.ctx.approvals.lock().unwrap().contains_key(self.id);
            if !alive && !settled {
                return Flow::Cut;
            }
            self.ctx.pending_notifies.lock().unwrap().remove(self.id);
            let decision = self.ctx.approvals
                .lock()
                .unwrap()
                .remove(self.id)
                .unwrap_or(crate::agent::ApprovalDecision { approved: false, reason: None });
            approved = decision.approved;
            reject_reason = Some(format!(
                "🚫 已拒绝：{}",
                decision.reason.as_deref().unwrap_or("无理由")
            ));
        }

        if !approved {
            // 拒绝的语义是「失败」，让模型知道别再试
            let msg = reject_reason.unwrap_or_else(|| "🚫 已拒绝".to_string());
            self.fail(msg, results).await;
            return Flow::Next;
        }

        self.run_tool(&tctx, results).await;
        Flow::Next
    }

    /// 执行外层工具并落库。元工具的失败要挂上内层名字，前端才画得对。
    async fn run_tool(&self, tctx: &ToolContext, results: &mut Vec<ContentBlock>) {
        let runner = ModeRunner { registry: self.ctx.registry, whitelist: self.whitelist.clone() };
        let outcome = match &self.tool {
            Some(t) => t.execute_with(self.input.clone(), tctx, &runner).await,
            None => Err(format!("未知工具: {}", self.api_name)),
        };
        let (outcome, is_error) = match outcome {
            Ok(o) => (o, false),
            Err(e) => (
                ToolOutcome {
                    display_name: self.inner_display(),
                    ..ToolOutcome::text(format!("工具执行错误: {e}"))
                },
                true,
            ),
        };
        let _ = self.ctx.tx.send(SseEvent::ToolResult {
            tool_use_id: self.id.to_string(),
            content: outcome.content.clone(),
            render: outcome.render.clone(),
            is_error,
            display_name: outcome.display_name.clone(),
        }).await;
        if let Err(e) = save_tool_result(
            self.ctx.db, self.ctx.session_id, self.ctx.step_id, self.id,
            &outcome.content, outcome.render.as_ref(), is_error, outcome.display_name.as_deref(),
        ).await {
            eprintln!("⚠️ tool_result 落库失败（不影响本轮）: {e}");
        }
        self.ctx.tx.persisted();
        results.push(ContentBlock::ToolResult {
            tool_use_id: self.id.to_string(),
            content: outcome.content,
            is_error,
        });
    }

    /// 一条失败结果：发事件、落库、进本批结果。五个拦截点共用。
    async fn fail(&self, msg: String, results: &mut Vec<ContentBlock>) {
        let name = self.inner_display();
        let _ = self.ctx.tx.send(SseEvent::ToolResult {
            tool_use_id: self.id.to_string(),
            content: msg.clone(),
            render: None,
            is_error: true,
            display_name: name.clone(),
        }).await;
        if let Err(e) = save_tool_result(
            self.ctx.db, self.ctx.session_id, self.ctx.step_id, self.id,
            &msg, None, true, name.as_deref(),
        ).await {
            eprintln!("⚠️ tool_result 落库失败（不影响本轮）: {e}");
        }
        self.ctx.tx.persisted();
        results.push(ContentBlock::ToolResult {
            tool_use_id: self.id.to_string(),
            content: msg,
            is_error: true,
        });
    }

    /// 卡片上该显示的名字。间接调用加 `↳ `，否则用户分不清走了哪条路。
    fn inner_display(&self) -> Option<String> {
        self.is_invoke.then(|| format!("↳ {}", self.judged_name))
    }

    /// 错误文案里的主语：元工具报内层工具名，其余报自己。
    fn short(&self) -> String {
        if self.is_invoke {
            format!("`{}`", self.judged_name)
        } else {
            format!("`{}`", self.internal_name)
        }
    }

    /// 参数校验。校的是**真正干活的那个**：元工具校它想调的内层工具。
    fn validate(&self) -> Result<(), String> {
        // 元工具缺 name / 目标不存在，交给各自的实现报，这里不抢
        if self.is_invoke && self.judged_name.is_empty() {
            return Ok(());
        }
        match &self.inner_tool {
            Some(t) => check_params(t.def(), &self.judged_input),
            None => Ok(()),
        }
    }
}

/// 按工具自己的 `parameters` 校验入参。失败返回「错在哪 + 该怎么传」。
///
/// 为什么在执行前拦：模型最常见的错是漏必填字段、把类型写错（数字写成字符串）。
/// 让它跑进工具里才报错，往往已经产生副作用，或者报出一句和 schema 无关的实现细节。
///
/// `parameters` 为空 / 不是合法 schema 时**直接放行** —— 校验是帮忙，不是新的
/// 故障点：插件声明的 schema 千奇百怪，不能因为解析不了就把工具废掉。
fn check_params(def: &crate::tools::ToolDef, input: &Value) -> Result<(), String> {
    if !def.parameters.is_object() || def.parameters.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(());
    }
    let Ok(validator) = jsonschema::validator_for(&def.parameters) else {
        return Ok(());
    };
    let errors: Vec<String> = validator
        .iter_errors(input)
        .map(|e| {
            let at = e.instance_path.to_string();
            if at.is_empty() { e.to_string() } else { format!("{at}: {e}") }
        })
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    Err(format!(
        "参数校验不通过：{}\n\n该工具的参数 schema：\n{}",
        errors.join("；"),
        serde_json::to_string_pretty(&def.parameters).unwrap_or_default()
    ))
}

/// 处理一批工具调用。循环体只干三件事：构造、裁决、执行。
pub(crate) async fn resolve_tool_uses(
    tool_uses: &[(String, String, Value)],
    ctx: &CallCtx<'_>,
    sop_config: &Option<SopConfig>,
) -> Result<(Vec<ContentBlock>, bool), String> {
    let mut results = Vec::new();
    let mut flow = Flow::Next;

    for (id, api_name, input) in tool_uses {
        let call = InCall::new(ctx, id, api_name, input, sop_config);
        let _ = ctx.tx.send(SseEvent::ToolCall {
            id: id.clone(),
            name: call.internal_name.clone(),
            input: input.clone(),
        }).await;

        let verdict = call.decide(sop_config);
        flow = call.execute(verdict, &mut results).await;
        if matches!(flow, Flow::Cut) {
            break;
        }
    }

    // 连接断了：本批还没处理的（含刚中断的那条）统统补「用户拒绝」，一条不落，
    // 否则历史里会留下没有配对的 tool_use。`results.len()` 就是已处理的条数 ——
    // 每条路径都恰好 push 一条。
    if matches!(flow, Flow::Cut) {
        for (rest_id, rest_api_name, _) in &tool_uses[results.len()..] {
            let msg = format!(
                "用户拒绝了工具 {rest_api_name} 的执行。不要重试，也不要改用其他工具绕过；\
                请停下，用一句话说明你原本打算做什么，然后等待用户指示。"
            );
            let _ = ctx.tx.send(SseEvent::ToolResult {
                tool_use_id: rest_id.clone(),
                content: msg.clone(),
                render: None,
                is_error: true,
                display_name: None,
            }).await;
            if let Err(e) = save_tool_result(
                ctx.db, ctx.session_id, ctx.step_id, rest_id, &msg, None, true, None,
            ).await {
                eprintln!("⚠️ 中断补 tool_result 落库失败（不影响本轮）: {e}");
            }
            ctx.tx.persisted();
            results.push(ContentBlock::ToolResult {
                tool_use_id: rest_id.clone(),
                content: msg,
                is_error: true,
            });
        }
        return Ok((results, true));
    }

    Ok((results, false))
}

/// 把一条 tool_result 写入 DB，附带可选的富渲染描述符和「真正干活的工具名」。
///
/// `render` 只供前端渲染，不会回传给 LLM —— 回给 LLM 的仍是 `content` 纯文本，
/// 以保持 token 开销可控。渲染描述符随 JSONB 一起持久化，刷新页面后仍能重建视图。
///
/// `display_name` 只有元工具会填：`tool.invoke` 的卡片名字永远是 `tool.invoke`，
/// 前端拿它查参数模板必然查不到，填上内层工具名才画得对。
#[allow(clippy::too_many_arguments)]
async fn save_tool_result(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Option<Uuid>,
    tool_use_id: &str,
    content: &str,
    render: Option<&ToolRender>,
    is_error: bool,
    display_name: Option<&str>,
) -> Result<(), String> {
    // 清洗非法 Unicode：裸 `\u`/`\x` 转义序列（如源文件里字面的 `\u0041`）
    // 会被 JSONB 编码路径二次解析，非法时直接报「不支持的 Unicode 转义序列」。
    // 落库前换成替换符，从根上避开。
    let content = sanitize_for_jsonb(content);

    let mut block = serde_json::json!({
        "type": "tool_result",
        "tool_use_id": tool_use_id,
        "content": &content,
        "is_error": is_error,
    });
    if let Some(render) = render {
        block["render"] =
            serde_json::to_value(render).map_err(|e| format!("serialize render: {e}"))?;
    }
    if let Some(name) = display_name {
        block["display_name"] = serde_json::json!(name);
    }
    // 落库**绝不失败**：结果已通过 SSE 发给前端，落库只为刷新后能重建视图。
    // 写不进去就用干净的错误信息再写一条降级记录，仍失败才放弃并上报错误 ——
    // 一条 tool_result 丢库，总好过整场对话崩掉。
    match MessageRepository::create(db, session_id, "user", &[block], step_id, None, None).await {
        Ok(_) => Ok(()),
        Err(e) => {
            let fallback = serde_json::json!({
                "type": "tool_result",
                "tool_use_id": tool_use_id,
                "content": format!("⚠️ 工具结果未能持久化：{e}"),
            });
            let _ = MessageRepository::create(db, session_id, "user", &[fallback], step_id, None, None).await;
            Err(format!("save tool result: {e}"))
        }
    }
}

/// 清洗字符串里会导致 JSONB 编码失败的字面转义序列。
///
/// 读文件工具直读原文，可能带 `\uXXXX` `\xXX` 这类**字面**反斜杠序列。
/// serde_json 会正确转义成 `\\uXXXX`，但 Postgres 的 jsonb 输入路径会把 `\u`
/// 再解析一次，遇到非法的（如 `\uD800` 孤代代理、`\x00`）就报错。
/// 这里保守地把 `\` 后紧跟 `u`/`x` 的字面序列换成替换符 U+FFFD。
fn sanitize_for_jsonb(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&n) = chars.peek() {
                if n == 'u' || n == 'x' {
                    out.push('\u{FFFD}');
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// 把一次工具预览补写进承载它的 assistant 消息。
///
/// 预览要**现场问插件**，只能在 assistant 消息落库之后才算出来，所以这里回填：
/// 找到对应 `tool_use` 块，写上 `preview_render` / `preview_summary`，整条
/// content 覆盖回去。落库后前端刷新 / 切会话直接读，不必再问插件
/// （见 `messageShape` 的历史重建）。
///
/// 找不到消息 / 解析不出 id 都当作「没什么可写的」静默返回 —— 这不是关键路径。
pub(crate) async fn persist_tool_preview(
    db: &DatabaseConnection,
    message_id: &str,
    tool_use_id: &str,
    preview: &ToolOutcome,
) -> Result<(), String> {
    let Ok(msg_id) = Uuid::parse_str(message_id) else {
        return Ok(());
    };
    let Some(mut msg) = MessageRepository::find_by_id(db, msg_id)
        .await
        .map_err(|e| format!("db: {e}"))?
    else {
        return Ok(());
    };
    let mut changed = false;
    for block in msg.content.iter_mut() {
        if block["type"] == "tool_use" && block["id"] == tool_use_id {
            if let Some(render) = &preview.render {
                block["preview_render"] =
                    serde_json::to_value(render).map_err(|e| format!("serialize preview: {e}"))?;
            }
            if !preview.content.is_empty() {
                block["preview_summary"] = serde_json::Value::String(preview.content.clone());
            }
            changed = true;
        }
    }
    if changed {
        MessageRepository::update_content(db, msg_id, &msg.content)
            .await
            .map_err(|e| format!("db: {e}"))?;
    }
    Ok(())
}

/// 元工具（`tool.invoke`）的执行者：只负责**执行**内层工具。
///
/// 裁决（白名单 + 策略 + 审批）已经上提到 `InCall::decide` 统一做，
/// 内层工具的放行结果通过执行段传进来。这里不再判 —— 判了就是两套规则管
/// 同一件事，出错时分不清是谁拦的。
pub(crate) struct ModeRunner<'a> {
    pub registry: &'a ToolRegistry,
    /// 当前生效的白名单表，给 `tool.list` 打标用。
    pub whitelist: HashMap<String, bool>,
}

#[async_trait::async_trait]
impl crate::tools::ToolRunner for ModeRunner<'_> {
    /// 返回 **API 名**（下划线）。模型会把这里看到的字符串原样写进
    /// `tool_use.name`，而入口 `lookup_by_api_name` 只认这个形式 —— 两边
    /// 必须是同一套写法，否则「列得出来、调不动」。
    async fn list(&self) -> Vec<(String, String, String)> {
        self.registry
            .all_names()
            .into_iter()
            .filter_map(|n| {
                self.registry.get(&n).map(|t| {
                    let d = t.def();
                    (
                        crate::tools::to_api_name(&d.name),
                        d.chinese_name.clone(),
                        d.description.clone(),
                    )
                })
            })
            .collect()
    }

    fn whitelist(&self) -> HashMap<String, bool> {
        self.whitelist.clone()
    }

    /// `name` 是 **API 名**，与 `list` 的输出、模型的 `tool_use.name` 同一套写法。
    async fn detail(&self, name: &str) -> Option<Value> {
        self.registry.lookup_by_api_name(name).map(|t| {
            let d = t.def();
            serde_json::json!({
                "name": crate::tools::to_api_name(&d.name),
                "chinese_name": d.chinese_name,
                "description": d.description,
                "parameters": d.parameters,
            })
        })
    }

    async fn invoke(&self, name: &str, params: Value) -> Result<ToolOutcome, String> {
        let Some(tool) = self.registry.lookup_by_api_name(name) else {
            return Err(format!("没有名为 `{name}` 的工具"));
        };
        let ctx = ToolContext::default();
        match tool.execute_rich(params, &ctx).await {
            // 原样把内层产物交回去：`content` 喂模型，`render` 给前端画卡片。
            // 加 `↳ ` 前缀：卡片上必须看得出这是**间接**调用，否则它和内层
            // 工具直接调用长得一模一样，排查问题时分不清走了哪条路。
            Ok(o) => Ok(ToolOutcome {
                display_name: Some(format!("↳ {name}")),
                ..o
            }),
            Err(e) => Err(format!("工具执行错误: {e}")),
        }
    }
}
