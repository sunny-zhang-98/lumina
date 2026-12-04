//! 三个节点执行器。
//!
//! 执行器只做「把本节点该干的事干完」，然后返回下一步要启动的端点列表。
//! 外部能力（DB、跑一轮消息循环、切角色）都通过 `FlowCtx` 传入，执行器本身不持有全局状态。

use crate::flow::StepExecutor;
use sea_orm::DatabaseConnection;
use std::sync::Arc;
use uuid::Uuid;

/// 跑一轮消息循环并等它结束。由 `main` 侧注入（拿到 AppState 才能起 run）。
#[async_trait::async_trait]
pub trait RunRunner: Send + Sync {
    /// 在会话 `session_id` 里发一条 `content` 并跑完本轮。
    ///
    /// 以谁的身份跑由会话绑定的 SOP 决定，不用调用方指定。`step_id` 是发起
    /// 这一轮的节点 id —— 落库时写进消息的 `step_id` 列。
    async fn run_once(
        &self,
        session_id: Uuid,
        step_id: Uuid,
        content: String,
        cfg: SendCommandConfig,
    ) -> Result<(), String>;

    /// 切换会话的工作模式（放行策略），并写一条**模式切换记录**。
    ///
    /// 只动工具放行策略，不动 prompt、不动工具集 —— 这也正是它能随时切
    /// 而不炸 LLM 缓存的原因。写 `SessionLive.mode_id`（内存，`run_agent_loop`
    /// 每轮现读），并落库到会话，供刷新后恢复。
    ///
    /// 记录是一条 `role = "mode"` 的独立消息，**不写 `scene`** ——
    /// 模式切换不切分段，否则每次换权限都会顺手改变 prune 的范围。
    async fn switch_mode(
        &self,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        mode_id: Uuid,
    ) -> Result<(), String>;

    /// 写一条 `scene` 场景记录，开一个新的场景段。
    ///
    /// 这条记录不参与 LLM 对话，是消息列表的分隔线，也是 **prune 的分段边界**：
    /// 一段 = 最后一条 scene 之后的所有消息。
    async fn record_scene(&self, session_id: Uuid, step: &crate::sop::StepNode)
        -> Result<(), String>;

    /// 清理当前场景段：把最后一条 `scene` 之后、未打标记的**用户输入**标成 `exclude`。
    ///
    /// 只标锚点（`role = "user"`），助手消息跟随锚点自动消失；返回被标记的条数。
    async fn prune_scene(&self, session_id: Uuid) -> Result<u64, String>;

    /// 直接执行一个工具：固定参数、不问审批、不起 LLM 循环。
    ///
    /// 结果由实现方落一条消息，返回一句给日志看的摘要。工具不存在 / 执行报错一律
    /// 回 `Err` —— **本节点失败就是流程失败**，不静默吞掉（静默跳过会让用户看到
    /// 「流程莫名其妙继续走了」，比停下来报错难查得多）。
    async fn call_tool(
        &self,
        session_id: Uuid,
        step_id: Uuid,
        tool: &str,
        params: serde_json::Value,
    ) -> Result<(), String>;
}

/// `send_command` 节点配置（存在 flow_steps.config 里）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct SendCommandConfig {
    #[serde(default)]
    pub content: String,
    /// `None` = 没配，跑的时候跟随会话实时开关。
    #[serde(default)]
    pub thinking: Option<bool>,
    #[serde(default)]
    pub trust_level: Option<u8>,
    #[serde(default)]
    pub model_id: Option<String>,
    /// 本轮工具循环上限。`None` / `0` = 不限制。
    #[serde(default)]
    pub max_loops: Option<u32>,
    /// 本轮产生的消息默认打 `keep` 标记。
    ///
    /// 打了之后 prune 不会删它们（prune 只动 `action IS NULL` 的）。
    /// 也正因为带着 `keep`，它们不会走窗口裁剪 —— 这是有意的：
    /// 「这一轮要留」就该原样留，不该被简写成一行。
    #[serde(default)]
    pub keep_turn: bool,
}

/// 执行器运行时依赖。
#[derive(Clone)]
pub struct FlowCtx {
    pub db: DatabaseConnection,
    pub runner: Arc<dyn RunRunner>,
    /// SOP 注册表：节点的定义（类型、配置、下游）都从这里读，不再查 DB。
    pub sops: Arc<crate::sop::SopRegistry>,
    /// 流程状态广播：节点切换/结束时推整份状态给前端。
    pub flow_state_tx: tokio::sync::broadcast::Sender<(Uuid, serde_json::Value)>,
    /// 会话运行时表。流程推进要按会话加锁（`SessionHolder::flow_lock`）。
    pub runs: crate::agent::hub::RunManager,
}

impl FlowCtx {
    /// 某节点的下游端点列表（空 = 无下游）。
    ///
    /// 下游定义在节点自己身上（`sop.yaml` 的 `next`），不再查连线表。
    /// `jump_to` 是节点配置里的直达出口，一并算作下游去重。
    fn downstream(&self, node: &crate::sop::StepNode) -> Vec<Uuid> {
        let mut out: Vec<Uuid> = node.next.clone();
        if let Some(j) = node.jump_to() {
            if !out.contains(&j) {
                out.push(j);
            }
        }
        out
    }
}

/// ── switch_mode ──
///
/// **只切模式**，外加一条自己的切换记录。不写 `scene`、不分段 —— 分段是
/// `scene` 节点的职责，两者分开之后「想分一段」不必顺手切个模式。
pub struct SwitchModeExecutor;

#[async_trait::async_trait]
impl StepExecutor for SwitchModeExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        let mode_id = step
            .config
            .get("mode_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| "switch_mode 缺少 mode_id".to_string())?;

        ctx.runner.switch_mode(session_id, step, mode_id).await?;

        // 切完之后立刻把新模式摊开给模型看：免确认哪些、需确认哪些、哪些未授权。
        //
        // 为什么要主动播这一下：模式只影响放行，不进系统提示词 —— 模型切完
        // 之后没有任何途径知道自己换了模式，于是要么白解释一通，要么以为
        // 某个危险工具免确认就直接发出去。
        //
        // 失败**不阻断流程**：这只是一条信息公告，工具没注册（比如 SOP 关了
        // `meta_tools`）时 `call_tool` 会报错，但模式已经切成功了，这里再把
        // 整个节点判成失败反而是倒退。所以只打日志。
        if let Err(e) = ctx
            .runner
            .call_tool(session_id, step.id, "flow.get_mode", serde_json::json!({}))
            .await
        {
            eprintln!("⚠️ 切换模式后播报 flow.get_mode 失败（不影响流程推进）: {e}");
        }

        Ok(ctx.downstream(step))
    }
}

/// ── scene ──
///
/// 开一个新的场景段：只写一条 `scene` 记录，**不碰模式、不碰工具**。
///
/// 这条记录有两个作用，都和权限无关：
/// - 消息列表里的分隔线（用户看得出「从这儿开始是新的一段」）；
/// - **prune 的分段边界** —— 一段 = 最后一条 scene 之后的全部消息。
///
/// 名字取节点 `title`，空标题退回节点 id：消息列表里留一条空白分隔线等于没写。
pub struct SceneExecutor;

#[async_trait::async_trait]
impl StepExecutor for SceneExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        ctx.runner.record_scene(session_id, step).await?;
        Ok(ctx.downstream(step))
    }
}

/// ── send_command ──
pub struct SendCommandExecutor;

#[async_trait::async_trait]
impl StepExecutor for SendCommandExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        let cfg: SendCommandConfig =
            serde_json::from_value(step.config.clone()).map_err(|e| e.to_string())?;

        ctx.runner
            .run_once(session_id, step.id, cfg.content.clone(), cfg)
            .await?;

        Ok(ctx.downstream(step))
    }
}

/// ── prune ──
///
/// 把「当前场景段」里没打标记的**用户输入**标成删除。**只标，不删**。
///
/// 场景段 = 会话里最后一条 `scene` 消息之后（含它自己）的全部消息。
/// 只动 `role = "user"` 的锚点 —— 轮的处置由锚点决定，助手消息 `NULL` 自动跟随
/// 锚点一起消失，所以不必逐条标助手。
/// 已经标过 `keep` 的（例如摘要节点产出的自保持消息、`keep_turn` 那一轮）
/// 不受影响 —— 所以典型的用法是：
///
/// ```text
/// send_command(摘要) → 产出一条 keep 消息
/// prune              → 本轮其余过程消息全部标记删除
/// ```
pub struct PruneExecutor;

#[async_trait::async_trait]
impl StepExecutor for PruneExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        ctx.runner.prune_scene(session_id).await?;
        Ok(ctx.downstream(step))
    }
}

/// ── tool_call ──
///
/// 按流程规定机械地跑一次工具：**固定参数、不问审批、不起 LLM 循环**。
/// 跑完把结果落一条消息，然后照常往下游走。
///
/// 与 `send_command` 的分水岭：那个要跑一整轮消息循环（LLM + 工具 + token）；
/// 这个只是「到点了，去把这个工具执行掉」，确定性、可预期、不花钱。
///
/// `config`：
/// ```yaml
/// config:
///   tool: fs.read_file          # 必填，内部名（带点）
///   params: { path: a.txt }     # 必填，固定参数，不做模板渲染
/// ```
pub struct ToolCallExecutor;

#[async_trait::async_trait]
impl StepExecutor for ToolCallExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        let tool = step
            .config
            .get("tool")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "tool_call 缺少 tool".to_string())?
            .to_string();

        let params = step
            .config
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        // 不给 `null` 留口子：工具的入参一律当对象处理，写成 null 等于没写。
        let params = if params.is_null() {
            serde_json::json!({})
        } else {
            params
        };

        ctx.runner
            .call_tool(session_id, step.id, &tool, params)
            .await?;

        Ok(ctx.downstream(step))
    }
}

/// ── user_talk ──
///
/// **不阻塞**。无状态化之后它是 `drive` 的终止条件：引擎看到这个类型就停下，
/// 把「等用户点哪张卡片」交给前端。执行到这里返回下游列表，那些就是卡片。
pub struct UserTalkExecutor;

#[async_trait::async_trait]
impl StepExecutor for UserTalkExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        _session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String> {
        // 下游 = 连线出口 + 可选的 jump_to 直达（已在 downstream 内去重合并）
        Ok(ctx.downstream(step))
    }
}
