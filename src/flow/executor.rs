//! 三个节点执行器。
//!
//! 执行器只做「把本节点该干的事干完」，然后返回下一步要启动的端点列表。
//! 外部能力（DB、跑一轮消息循环、切角色）都通过 `FlowCtx` 传入，执行器本身不持有全局状态。

use crate::flow::StepExecutor;
use crate::repositories::flow::FlowStep;
use sea_orm::DatabaseConnection;
use std::sync::Arc;
use uuid::Uuid;

/// 跑一轮消息循环并等它结束。由 `main` 侧注入（拿到 AppState 才能起 run）。
#[async_trait::async_trait]
pub trait RunRunner: Send + Sync {
    /// 以 `role_id` 身份、在会话 `session_id` 里发一条 `content` 并跑完本轮。
    async fn run_once(
        &self,
        session_id: Uuid,
        role_id: Option<Uuid>,
        content: String,
        cfg: SendCommandConfig,
    ) -> Result<(), String>;

    /// 切换会话的工作模式（放行策略）。
    ///
    /// 只动工具放行策略，不动 prompt、不动工具集 —— 这也正是它能随时切
    /// 而不炸 LLM 缓存的原因。写 `SessionLive.mode_id`（内存，`run_agent_loop`
    /// 每轮现读），并落库到会话，供刷新后恢复。
    async fn switch_mode(&self, session_id: Uuid, mode_id: Uuid) -> Result<(), String>;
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
    #[serde(default)]
    pub max_loops: Option<u32>,
}

/// 执行器运行时依赖。
#[derive(Clone)]
pub struct FlowCtx {
    pub db: DatabaseConnection,
    pub runner: Arc<dyn RunRunner>,
    /// 流程状态广播：节点切换/结束时推整份状态给前端。
    pub flow_state_tx: tokio::sync::broadcast::Sender<(Uuid, serde_json::Value)>,
}

impl FlowCtx {
    /// 某节点的下游端点列表（空 = 无下游）。
    async fn downstream(&self, step_id: Uuid) -> Result<Vec<Uuid>, String> {
        Ok(crate::repositories::flow::ConnectRepository::downstream(&self.db, step_id)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|c| c.target_step_id)
            .collect())
    }
}

/// ── switch_mode ──
pub struct SwitchModeExecutor;

#[async_trait::async_trait]
impl StepExecutor for SwitchModeExecutor {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        _role_id: Uuid,
        step: &FlowStep,
    ) -> Result<Vec<Uuid>, String> {
        let mode_id = step
            .config
            .get("mode_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| "switch_mode 缺少 mode_id".to_string())?;

        ctx.runner.switch_mode(session_id, mode_id).await?;

        ctx.downstream(step.id).await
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
        _role_id: Uuid,
        step: &FlowStep,
    ) -> Result<Vec<Uuid>, String> {
        let cfg: SendCommandConfig =
            serde_json::from_value(step.config.clone()).map_err(|e| e.to_string())?;

        // 当前角色：优先节点配置里指定，否则用会话最近切到的角色。
        let role_id = step
            .config
            .get("role_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .or(
                crate::repositories::session::SessionRoleRepository::current_role(
                    &ctx.db, session_id,
                )
                .await
                .map_err(|e| e.to_string())?,
            );

        ctx.runner
            .run_once(session_id, role_id, cfg.content.clone(), cfg)
            .await?;

        ctx.downstream(step.id).await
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
        _role_id: Uuid,
        step: &FlowStep,
    ) -> Result<Vec<Uuid>, String> {
        // 下游 = 连线出口 + 可选的 jump_to 直达
        let mut out: Vec<Uuid> = ctx
            .downstream(step.id)
            .await?
            .into_iter()
            .collect();
        let jump = step
            .config
            .get("jump_to")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok());
        if let Some(j) = jump {
            if !out.contains(&j) {
                out.push(j);
            }
        }
        Ok(out)
    }
}
