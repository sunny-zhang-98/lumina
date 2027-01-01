//! 工具调用的统一处理：校验 → 裁决 → 审批 → 执行。
//!
//! 从 `loop.rs` 拆出。整个 agent loop 里**只有这里**执行外部工具，所以策略、
//! 审批、落库这三件事都收在这一个文件，避免散落回 loop 里各处。
//!
//! # 环境从哪来
//!
//! 以前这里有一层 `CallCtx`，把 `db` / `session_id` / `tx` / `live` / `staging` …
//! 十个字段从 `run_agent_loop` 原样抄一遍，构造两次。现在直接收 [`RunEnv`] ——
//! 那是**同一份**信息的唯一来源，工具执行不再另立一份平行结构。
//!
//! 分层只剩两个：
//!
//! - [`RunEnv`]：一批调用共用的环境（进程级资源 + 轮次规格 + 运行通道）。
//! - [`InCall`]：**一次**调用。它只加「这一次」才有的东西（tool_use id、入参、
//!   命中的工具），其余从 `env` 现取。
//!
//! 设计与伪代码见 `doc/role-tool-mode.md`。

use crate::models::agent_types::{
    ContentBlock, ImageSource, ImagePayload, SopConfig, SseEvent, TOutputBlock, ToolResultContent,
};
use crate::repositories::session::MessageRepository;
use crate::tools::{Tool, ToolContext, ToolOutcome, ToolRender};
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use super::env::RunEnv;

/// 裁决结论。审批和执行只看这个，不关心它是谁判出来的。
enum Verdict {
    /// 直接执行
    Allow,
    /// 转人工，附上为什么要问
    Ask {
        reason: Option<String>,
        danger: bool,
    },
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
    env: &'a RunEnv,
    /// 承载这批 tool_use 的 assistant 消息 id。审批预览要回填到它上面。
    msg_id: &'a str,
    /// 模型给的 tool_use id，落库、审批、卡片都靠它锚定
    id: &'a str,
    /// 模型侧的工具名（下划线形态），用于报「未知工具」
    api_name: &'a str,
    /// 原样入参，执行时给工具
    input: &'a Value,
    /// 这次要执行的工具。`tool.invoke` 已在 `loop.rs` 落库前展开，
    /// 正常情况这里一定拿得到；拿不到就是模型瞎调了一个不存在的名字。
    tool: Option<Arc<dyn Tool>>,
    /// 内部名，带点
    internal_name: String,
    /// 这次调用是模型经 `tool.invoke` 转出来的（`loop` 入口已展开成内层工具）。
    /// 只影响显示：卡片上标「↳」，让用户看得出不是直接调用。
    via_invoke: bool,
    /// 被裁决的名字。展开之后就是工具自己，不再有「外层 / 内层」之分。
    judged_name: String,
    /// 被裁决的参数，同上
    judged_input: Value,
    /// 本次生效的白名单表（工具名 → 是否免审）。`tool.list` 靠它打标。
    whitelist: HashMap<String, bool>,
}

impl<'a> InCall<'a> {
    /// 段一：认工具、定「判谁」。不查任何配置，纯解析。
    fn new(
        env: &'a RunEnv,
        msg_id: &'a str,
        id: &'a str,
        api_name: &'a str,
        input: &'a Value,
        via_invoke: bool,
        sop_config: &Option<SopConfig>,
    ) -> Self {
        let tool = env.state.registry.lookup_by_api_name(api_name);
        let internal_name = tool
            .as_ref()
            .map(|t| t.def().name.clone())
            .unwrap_or_else(|| api_name.to_string());
        // 裁决用名字 / 入参就是工具自己的 —— 到这里的 `tool.invoke` 只可能是
        // **没展开成功**的（loop.rs 已在落库前把能展开的都展开了），让它照常
        // 走校验，缺 `name` 之类的错误由 `validate` 报出来。
        let judged_name = internal_name.clone();
        let judged_input: Value = input.clone();
        // 这条调用所属的授权表。执行时随 `ToolContext` 交给元工具（`tool.list`
        // 靠它过滤）；裁决则直接用 `sop_config` 现查，不依赖这里。
        let whitelist = sop_config
            .as_ref()
            .map(|c| c.tool_auto_run.clone())
            .unwrap_or_default();
        Self {
            env,
            msg_id,
            id,
            api_name,
            input,
            tool,
            internal_name,
            via_invoke,
            judged_name,
            judged_input,
            whitelist,
        }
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
        //
        // `tool.invoke` 也固定放行 —— 它只是**路由容器**，本身不碰任何数据。
        // 真正干活的工具已在 `loop` 入口被展开成一次普通调用，那一层会照常
        // 走白名单 + 策略链；在这里拦等于拦了个空壳，还会把内层工具一并拦死。
        // 走到这一步的 `tool.invoke` 只可能是**展开失败**的那些（没给 name /
        // 名字查不到），后面 `execute_with` 会给出明确错误。
        //
        // 捷径二：request 会改角色数据，固定审批。理由由这里给 —— 它的 whitelist
        //         本来是空的，交给 evaluate 只会得到一句没有信息量的「需确认」。
        match self.internal_name.as_str() {
            "tool.list" | "tool.detail" | "tool.invoke" => return Verdict::Allow,
            // 捷径三：`flow.get_scene` 只读自身上下文，不碰任何数据。
            // 它要能在**任何**模式下被调用 —— 模式本身就是它要回答的内容，
            // 走白名单会变成「先有模式才能查模式」的死结。
            "flow.get_scene" => return Verdict::Allow,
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
        // 白名单与策略链都来自 `sop_config`（按当前 scene 合并好了）。
        let (auto_run, chains, danger, resources, resource_default, decls) = (
            sop_config
                .as_ref()
                .and_then(|c| c.auto_run_for(&self.judged_name)),
            sop_config
                .as_ref()
                .and_then(|c| c.tool_policies.get(&self.judged_name).cloned())
                .unwrap_or_default(),
            sop_config
                .as_ref()
                .map(|c| c.global_danger.clone())
                .unwrap_or_default(),
            sop_config
                .as_ref()
                .map(|c| c.resources.clone())
                .unwrap_or_default(),
            sop_config
                .as_ref()
                .map(|c| c.resource_default)
                .unwrap_or(crate::sop::spec::ResourceMode::Ask),
            sop_config
                .as_ref()
                .and_then(|c| c.tool_resources.get(&self.judged_name).cloned())
                .unwrap_or_default(),
        );

        let Some(auto_run) = auto_run else {
            return Verdict::Deny(format!(
                "🚫 当前角色未授权使用工具 `{}`，已拒绝执行。",
                self.judged_name
            ));
        };

        // 资源命中时把 `_resource` 注入给策略脚本（不改原 params）。
        let judged_input = {
            let hits = crate::agent::policy::extract_resources(&decls, &self.judged_input);
            if let Some(h) = hits.first() {
                let mut v = self.judged_input.clone();
                if let Some(obj) = v.as_object_mut() {
                    obj.insert(
                        "_resource".to_string(),
                        serde_json::json!({
                            "kind": h.kind,
                            "value": h.value,
                            "access": match h.access {
                                crate::sop::spec::ResourceAccess::Read => "read",
                                crate::sop::spec::ResourceAccess::Create => "create",
                                crate::sop::spec::ResourceAccess::Update => "update",
                                crate::sop::spec::ResourceAccess::Delete => "delete",
                            },
                        }),
                    );
                }
                v
            } else {
                self.judged_input.clone()
            }
        };

        match crate::agent::policy::evaluate_with_resources(
            &chains,
            &danger,
            &self.judged_name,
            auto_run,
            &judged_input,
            &resources,
            &decls,
            resource_default,
        ) {
            crate::agent::policy::Decision::Execute => Verdict::Allow,
            crate::agent::policy::Decision::Deny(reason) => Verdict::Deny(if reason.is_empty() {
                format!(
                    "🚫 工具策略拒绝了 `{}` 的这次调用，已拒绝执行。",
                    self.judged_name
                )
            } else {
                format!(
                    "🚫 工具策略拒绝了 `{}` 的这次调用：{reason}",
                    self.judged_name
                )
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
    /// 裁决在**这里**做（`decide`），调用方只调一次 `execute` —— 构造 → 执行，
    /// 中间不再有「先把裁决拿出来、再递回去」这一步。
    async fn execute(
        &self,
        sop_config: &Option<SopConfig>,
        results: &mut Vec<ContentBlock>,
    ) -> Flow {
        // 一次 match 取完「怎么办」：Deny 直接落地返回，Allow / Ask 转成同一组参数。
        // 原来分两段（先 if let Deny，再 match 出三元组），中间夹着 `unreachable!()`，
        // 等于把「已经判过 Deny」这件事又交给编译器猜一遍。
        let (auto_run, ask_reason, ask_danger) = match self.decide(sop_config) {
            Verdict::Allow => (true, None, false),
            Verdict::Ask { reason, danger } => (false, reason, danger),
            Verdict::Deny(msg) => {
                self.fail(msg, results).await;
                return Flow::Next;
            }
        };

        // 元工具（`tool.list` / `tool.detail`）要从这里拿工具表和授权表 ——
        // 它们不再经 runner 注入，而是和会话上下文一样随 `ToolContext` 走。
        // 授权表用 `effective` 那张（含模式工具），模型才看得见模式里的工具。
        // 放在 match 之后：Deny 分支已经提前返回，不必白造一次上下文。
        let tctx = self.env.tool_context(self.id, self.whitelist.clone());

        let mut reject_reason: Option<String> = None;
        let mut approved = auto_run;

        if !auto_run && !approved {
            // ① 预览：只拿**纯 JSON 预览数据**（工具没实现 / 插件离线 / 超时 → None）。
            //    渲染是前端拿 `tpl.preview` 做的事 —— 预览不产出 HTML，也不参与审批。
            let preview = match &self.tool {
                Some(t) => t.preview(self.judged_input.clone(), &tctx).await,
                None => None,
            };
            // 预览落库：承载它的 assistant 消息早就写库了，此刻把预览补写回去。
            // 失败静默 —— 事件里仍带着预览。
            if let Some(pv) = &preview {
                if let Err(e) =
                    persist_tool_preview(&self.env.state.sea_db, self.msg_id, self.id, pv).await
                {
                    eprintln!("⚠️ 预览落库失败（不影响审批）: {e}");
                }
            }

            // ② 发起审批：宿主 SSE（卡片）+ 插件 WS（`tool.approval`）**双通道并行**。
            // TODO 插件在 preview 的时候已经发了，这里只管宿主前端
            let _ = self
                .env
                .tx
                .send(SseEvent::ToolApprovalRequired {
                    message_id: self.msg_id.to_string(),
                    id: self.id.to_string(),
                    name: self.judged_name.clone(),
                    input: self.judged_input.clone(),
                    preview_data: preview.clone(),
                    policy_note: ask_reason.filter(|s| !s.is_empty()),
                    danger: ask_danger,
                })
                .await;

            // 先把「等审批」的坑位占好：预览已经发出去、插件界面已经弹了，用户随时
            // 可能点 —— 插件回决定时 `submit_approval` 要能看见这个 key。
            let notify = {
                let mut map = self.env.state.pending_notifies.lock().unwrap();
                map.entry(self.id.to_string())
                    .or_insert_with(|| Arc::new(tokio::sync::Notify::new()))
                    .clone()
            };

            let alive = tokio::select! {
                _ = notify.notified() => true,
                _ = self.env.tx.cancelled() => false,
            };
            let settled = !alive
                && self
                    .env
                    .state
                    .approvals
                    .lock()
                    .unwrap()
                    .contains_key(self.id);
            if !alive && !settled {
                return Flow::Cut;
            }
            self.env
                .state
                .pending_notifies
                .lock()
                .unwrap()
                .remove(self.id);
            let decision = self
                .env
                .state
                .approvals
                .lock()
                .unwrap()
                .remove(self.id)
                .unwrap_or(crate::agent::ApprovalDecision {
                    approved: false,
                    reason: None,
                    by: "host".to_string(),
                });
            approved = decision.approved;
            // ③ 告诉前端这一条已经定了：让**另一侧**的卡片收起来。
            let _ = self
                .env
                .tx
                .send(SseEvent::ToolApprovalSettled {
                    tool_use_id: self.id.to_string(),
                    approved: decision.approved,
                    by: decision.by.clone(),
                })
                .await;
            // 同时也告诉插件（自己那个审批界面该收起来了）—— 只有插件工具有界面，
            // 而且必须发给**弹这次 preview 的那个实例**：解析走的是路径与 preview
            // 相同的那一套（会话绑定 → 实例）。
            if let Some(p) = self.tool.as_ref().and_then(|t| t.as_plugin()) {
                p.notify_settled(
                    &tctx.session_id,
                    &self.id.to_string(),
                    decision.approved,
                    &decision.by,
                    decision.reason.as_deref(),
                );
            }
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

    /// 执行工具并落库。
    async fn run_tool(&self, tctx: &ToolContext, results: &mut Vec<ContentBlock>) {
        let outcome = match &self.tool {
            Some(t) => t.execute_with(self.input.clone(), tctx).await,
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
        let parts = store_outcome(&outcome);
        let _ = self
            .env
            .tx
            .send(SseEvent::ToolResult {
                tool_use_id: self.id.to_string(),
                content: outcome.content.clone(),
                images: parts.for_frontend,
                render: outcome.render.clone(),
                is_error,
                display_name: outcome.display_name.clone(),
            })
            .await;
        if let Err(e) = save_tool_result(
            &self.env.state.sea_db,
            self.env.spec.session_id,
            self.env.spec.step_id,
            self.id,
            parts.for_db,
            outcome.render.as_ref(),
            is_error,
            outcome.display_name.as_deref(),
        )
        .await
        {
            eprintln!("⚠️ tool_result 落库失败（不影响本轮）: {e}");
        }
        self.env.tx.persisted();
        results.push(ContentBlock::ToolResult {
            tool_use_id: self.id.to_string(),
            content: parts.for_model,
            is_error,
        });
    }

    /// 一条失败结果：发事件、落库、进本批结果。五个拦截点共用。
    async fn fail(&self, msg: String, results: &mut Vec<ContentBlock>) {
        let name = self.inner_display();
        let _ = self
            .env
            .tx
            .send(SseEvent::ToolResult {
                tool_use_id: self.id.to_string(),
                content: msg.clone(),
                images: Vec::new(),
                render: None,
                is_error: true,
                display_name: name.clone(),
            })
            .await;
        if let Err(e) = save_tool_result(
            &self.env.state.sea_db,
            self.env.spec.session_id,
            self.env.spec.step_id,
            self.id,
            serde_json::json!(sanitize_for_jsonb(&msg)),
            None,
            true,
            name.as_deref(),
        )
        .await
        {
            eprintln!("⚠️ tool_result 落库失败（不影响本轮）: {e}");
        }
        self.env.tx.persisted();
        results.push(ContentBlock::ToolResult {
            tool_use_id: self.id.to_string(),
            content: ToolResultContent::Text(msg),
            is_error: true,
        });
    }

    /// 卡片上该显示的名字。间接调用加 `↳ `，否则用户分不清走了哪条路。
    fn inner_display(&self) -> Option<String> {
        self.via_invoke.then(|| format!("↳ {}", self.internal_name))
    }

    /// 错误文案里的主语：元工具报内层工具名，其余报自己。
    fn short(&self) -> String {
        format!("`{}`", self.internal_name)
    }

    /// 参数校验：按工具自己声明的 schema 校。
    fn validate(&self) -> Result<(), String> {
        match &self.tool {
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
pub(crate) fn check_params(def: &crate::tools::ToolDef, input: &Value) -> Result<(), String> {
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
            if at.is_empty() {
                e.to_string()
            } else {
                format!("{at}: {e}")
            }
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

/// 给一个未执行的 `tool_use` 补一条「已拒绝」的 tool_result：推事件、落库、记
/// `persisted()`，并返回要回给模型的块。**每个 tool_use 必须配对一条**，
/// 否则历史里留下孤儿块。
///
/// 两处用到：本轮禁用工具（逐条）、连接中断（剩下的逐条）。
async fn reject_tool_use(
    env: &RunEnv,
    id: &str,
    msg: &str,
    results: &mut Vec<ContentBlock>,
) {
    let _ = env
        .tx
        .send(SseEvent::ToolResult {
            tool_use_id: id.to_string(),
            content: msg.to_string(),
            images: Vec::new(),
            render: None,
            is_error: true,
            display_name: None,
        })
        .await;
    if let Err(e) = save_tool_result(
        &env.state.sea_db,
        env.spec.session_id,
        env.spec.step_id,
        id,
        serde_json::json!(sanitize_for_jsonb(msg)),
        None,
        true,
        None,
    )
    .await
    {
        eprintln!("⚠️ 补 tool_result 落库失败（不影响本轮）: {e}");
    }
    env.tx.persisted();
    results.push(ContentBlock::ToolResult {
        tool_use_id: id.to_string(),
        content: ToolResultContent::Text(msg.to_string()),
        is_error: true,
    });
}

/// 处理一批工具调用。循环体只干两件事：构造、执行（裁决在 `execute` 里）。
///
/// `msg_id` 是承载这批 `tool_use` 的 assistant 消息 id —— 审批预览要回填到它上面，
/// 所以必须显式传：它不属于「一轮」，而属于「那条消息」。
pub(crate) async fn resolve_tool_uses(
    tool_uses: &[(String, String, Value, bool)],
    env: &RunEnv,
    msg_id: &str,
    sop_config: &Option<SopConfig>,
) -> Result<(Vec<ContentBlock>, bool), String> {
    let mut results = Vec::new();

    // 本轮禁用工具放行：tools 清单不变，但每个 tool_use 一律拒绝。
    // 逐条拒绝、不中断（每条都要配对），所以把剩余段一并交给下面的拒绝补位。
    let mut flow = Flow::Next;

    if env.spec.disable_tools {
        for (id, api_name, _, _) in tool_uses {
            let msg = format!("本轮已禁用工具，{api_name} 未执行。");
            reject_tool_use(env, id, &msg, &mut results).await;
        }
        return Ok((results, false));
    }

    for (id, api_name, input, via_invoke) in tool_uses {
        let call = InCall::new(
            env,
            msg_id,
            id,
            api_name,
            input,
            *via_invoke,
            sop_config,
        );
        let _ = env
            .tx
            .send(SseEvent::ToolCall {
                id: id.clone(),
                name: call.internal_name.clone(),
                input: input.clone(),
                via_invoke: call.via_invoke,
            })
            .await;

        flow = call.execute(sop_config, &mut results).await;
        if matches!(flow, Flow::Cut) {
            break;
        }
    }

    // 连接断了：本批还没处理的（含刚中断的那条）统统补「用户拒绝」，一条不落。
    // `results.len()` 就是已处理的条数 —— 每条路径都恰好 push 一条。
    // **只有 Cut 才补**：没 Cut 时 results 已与 tool_uses 一一配对，再补就重复了。
    if matches!(flow, Flow::Cut) {
        for (id, api_name, _, _) in &tool_uses[results.len()..] {
            let msg = format!(
                "用户拒绝了工具 {api_name} 的执行。不要重试，也不要改用其他工具绕过；\
                请停下，用一句话说明你原本打算做什么，然后等待用户指示。"
            );
            reject_tool_use(env, id, &msg, &mut results).await;
        }
        return Ok((results, true));
    }

    Ok((results, false))
}

/// 工具产物的三种去向，一次算清。
struct ToolResultParts {
    /// 回给模型的内容块 —— 图片是 **base64**（API 要求）
    for_model: ToolResultContent,
    /// 落库的 JSON —— 图片只存 **asset_id**（库里不出现 base64）
    for_db: serde_json::Value,
    /// 发给前端的图片引用 —— 只有 id，前端用 `assetUrl()` 取图
    for_frontend: Vec<ImagePayload>,
}

/// 把工具产物拆成三种去向的形状。
///
/// **图片在这里落盘一次**（`assets::store_prepared`），拿到 asset_id 之后：
/// - 库里只写 id（与用户发的图同形）
/// - 前端拿 id 去 `/api/assets/:id` 取图
/// - 回模型的那份编成 base64（API 要求，下一轮从库里重读时也会重新编码）
///
/// base64 只编一次，且**不落库** —— 这是「库不膨胀」与「出站格式正确」两件事
/// 同时成立的关键：一个类型装不下两种形状，所以这里分开产出。
///
/// 落盘失败**降级成文本**而不是让整次调用失败：文件确实读到了，模型该知道
/// 它多大、什么格式，只是这次图没能存下来。
fn store_outcome(outcome: &ToolOutcome) -> ToolResultParts {
    if outcome.images.is_empty() {
        let text = sanitize_for_jsonb(&outcome.content);
        return ToolResultParts {
            for_model: ToolResultContent::Text(outcome.content.clone()),
            for_db: serde_json::json!(text),
            for_frontend: Vec::new(),
        };
    }

    let mut model_blocks = vec![TOutputBlock::Text {
        text: outcome.content.clone(),
    }];
    let mut db_blocks = vec![serde_json::json!({
        "type": "text",
        "text": sanitize_for_jsonb(&outcome.content),
    })];
    let mut payloads = Vec::with_capacity(outcome.images.len());
    let mut dropped = 0usize;

    for img in &outcome.images {
        // 工具交过来的图**已经是解码校验过的**（`assets::prepare` 的产物），
        // 这里只写盘，不再解一遍 —— 以前两处各缩一次，白花一倍 CPU。
        match crate::assets::store_prepared(img) {
            Ok(stored) => {
                // 出站：直接用 `img.data` 编码，**不**再绕道 `read_base64` 读回来。
                //
                // `store_prepared` 是逐字节原样写盘（不解码、不重编码），所以
                // `img.data` 与落盘字节完全相同 —— 读回来只会白搭一次磁盘读和
                // 一次 base64 编码。同理 `media_type` 直接取 `img` 的，它俩同源。
                model_blocks.push(TOutputBlock::Image {
                    source: ImageSource::Base64 {
                        media_type: img.media_type.to_string(),
                        data: crate::assets::encode_base64(&img.data),
                    },
                });
                // 落库：只有 id
                db_blocks.push(serde_json::json!({
                    "type": "image",
                    "asset_id": stored.asset_id,
                    "media_type": stored.media_type,
                    "w": stored.width,
                    "h": stored.height,
                }));
                payloads.push(ImagePayload {
                    asset_id: stored.asset_id,
                    media_type: stored.media_type,
                    w: stored.width,
                    h: stored.height,
                });
            }
            Err(e) => {
                eprintln!("⚠️ 工具图片落盘失败（降级为文字）: {e}");
                dropped += 1;
            }
        }
    }

    // 图全丢了：退回纯文本，别给模型一个只有文字块的 Blocks ——
    // 那和 `Text` 等价，却让下游多走一条分支。
    if payloads.is_empty() {
        let text = format!("{}\n（图片未能保存：{dropped} 张）", outcome.content);
        return ToolResultParts {
            for_model: ToolResultContent::Text(text.clone()),
            for_db: serde_json::json!(sanitize_for_jsonb(&text)),
            for_frontend: Vec::new(),
        };
    }

    ToolResultParts {
        for_model: ToolResultContent::Blocks(model_blocks),
        for_db: serde_json::Value::Array(db_blocks),
        for_frontend: payloads,
    }
}

/// 把一条 tool_result 写入 DB，附带可选的富渲染描述符和「真正干活的工具名」。
///
/// `render` 只供前端渲染，不会回传给 LLM —— 回给 LLM 的仍是 `content` 纯文本，
/// 以保持 token 开销可控。渲染描述符随 JSONB 一起持久化，刷新页面后仍能重建视图。
///
/// `display_name` 只有元工具会填：`tool.invoke` 的卡片名字永远是 `tool.invoke`，
/// 前端拿它查参数模板必然查不到，填上内层工具名才画得对。
///
/// `content` 由 `store_outcome` 备好：无图时是字符串，有图时是块数组，
/// 图片块只含 `asset_id`（与用户发的图同形）—— **库里不出现 base64**。
#[allow(clippy::too_many_arguments)]
async fn save_tool_result(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Option<Uuid>,
    tool_use_id: &str,
    content: serde_json::Value,
    render: Option<&ToolRender>,
    is_error: bool,
    display_name: Option<&str>,
) -> Result<(), String> {
    let mut block = serde_json::json!({
        "type": "tool_result",
        "tool_use_id": tool_use_id,
        "content": content,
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
            let _ =
                MessageRepository::create(db, session_id, "user", &[fallback], step_id, None, None)
                    .await;
            Err(format!("save tool result: {e}"))
        }
    }
}

/// 清洗字符串里会导致 JSONB 编码失败的字面转义序列。
///
/// 读文件工具直读原文，可能带 `\uXXXX` `\xXX` 这类**字面**反斜杠序列。
/// serde_json 会正确转义成 `\\uXXXX`，但 Postgres 的 jsonb 输入路径会把 `\`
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
/// 预览要**现场问工具**，只能在 assistant 消息落库之后才算出来，所以这里回填：
/// 找到对应 `tool_use` 块，写上 `preview_data`，整条 content 覆盖回去。落库后
/// 前端刷新 / 切会话直接读，不必再问一次（见 `messageShape` 的历史重建）。
///
/// 找不到消息 / 解析不出 id 都当作「没什么可写的」静默返回 —— 这不是关键路径。
pub(crate) async fn persist_tool_preview(
    db: &DatabaseConnection,
    message_id: &str,
    tool_use_id: &str,
    preview: &Value,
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
            block["preview_data"] = preview.clone();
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn def(parameters: Value) -> crate::tools::ToolDef {
        crate::tools::ToolDef {
            name: "test.edit".into(),
            chinese_name: "测试".into(),
            group: String::new(),
            description: String::new(),
            parameters,
            tpl: Default::default(),
            resources: Vec::new(),
            write: false,
        }
    }

    /// 和 `vscode.apply_edit` 同名同形的 schema：路径字段叫 `file`。
    fn edit_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "file": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" }
            },
            "required": ["file", "old_string", "new_string"]
        })
    }

    #[test]
    fn params_ok_pass() {
        let d = def(edit_schema());
        let input = json!({"file": "a.txt", "old_string": "x", "new_string": "y"});
        assert!(check_params(&d, &input).is_ok());
    }

    /// 传了别的键（比如别处惯用的 `path`）必须被 schema 挡下来，
    /// 而不是让工具自己拿到 `undefined` 再炸。
    #[test]
    fn wrong_path_key_is_rejected_with_reason() {
        let d = def(edit_schema());
        let input = json!({"path": "a.txt", "old_string": "x", "new_string": "y"});
        let err = check_params(&d, &input).unwrap_err();
        assert!(err.contains("参数校验不通过"), "{err}");
    }

    #[test]
    fn missing_required_field_is_rejected() {
        let d = def(edit_schema());
        let err = check_params(&d, &json!({"file": "a.txt"})).unwrap_err();
        assert!(err.contains("参数校验不通过"), "{err}");
    }

    #[test]
    fn wrong_type_is_rejected() {
        let d = def(edit_schema());
        let input = json!({"file": 1, "old_string": "x", "new_string": "y"});
        assert!(check_params(&d, &input).is_err());
    }

    /// schema 缺失 / 为空 / 不合法时一律放行 —— 校验是帮忙，不是新的故障点。
    #[test]
    fn empty_or_invalid_schema_passes_through() {
        let input = json!({"anything": 1});
        assert!(check_params(&def(json!({})), &input).is_ok());
        assert!(check_params(&def(Value::Null), &input).is_ok());
        assert!(check_params(&def(json!("not a schema")), &input).is_ok());
    }
}
