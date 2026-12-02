//! 流程引擎：**无状态推进** + 执行器注册表。
//!
//! 与旧版的根本区别：以前每会话一条 `mpsc` 队列 + 一个常驻 `run_loop`，
//! 进度活在内存里，进程一重启就没了。现在进度只存在 `flow_frames` 表里
//! （最后一条 = 当前所在节点），推进是一个纯函数式的过程：
//!
//! ```text
//! drive(session)       循环推到底，直到「需要外部输入」或「没有下游」
//!   step = frames 最后一条对应的节点
//!   if step 是 user_talk → 停住（它就是安全停点，等用户点卡片）
//!   执行 step → 拿下游列表 → 写一条新 frame → 继续
//! ```
//!
//! 于是：
//! - **重启不需要恢复**：`flow_frames` 还在，`flow_state` 直接查表。
//! - **没有队列、没有 Notify、没有 Slot**：`user_talk` 不再是「阻塞等待」，
//!   而是 `drive` 的终止条件。用户点卡片 → 走 `next` 接口再进一次 `drive`。
//!
//! 并发：同一个会话可能被两个请求同时推进，所以整个 `drive` 走 PG advisory
//! lock（会话 id 作 key），拿不到锁就直接返回「正在推进」。

pub mod executor;
pub mod runner;

use crate::models::flow::StepType;
use executor::FlowCtx;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

/// 执行器接口。返回「下一步要启动的端点」列表，空 = 无下游。
#[async_trait::async_trait]
pub trait StepExecutor: Send + Sync {
    async fn execute(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        step: &crate::sop::StepNode,
    ) -> Result<Vec<Uuid>, String>;
}

/// 按节点类型查执行器。
#[derive(Default)]
pub struct ExecutorRegistry {
    map: HashMap<StepType, Arc<dyn StepExecutor>>,
}

impl ExecutorRegistry {
    pub fn new() -> Self {
        let mut r = Self::default();
        r.register(StepType::SwitchMode, Arc::new(executor::SwitchModeExecutor));
        r.register(StepType::SendCommand, Arc::new(executor::SendCommandExecutor));
        r.register(StepType::UserTalk, Arc::new(executor::UserTalkExecutor));
        r.register(StepType::Prune, Arc::new(executor::PruneExecutor));
        r.register(StepType::ToolCall, Arc::new(executor::ToolCallExecutor));
        r
    }

    fn register(&mut self, ty: StepType, ex: Arc<dyn StepExecutor>) {
        self.map.insert(ty, ex);
    }

    pub fn get(&self, ty: StepType) -> Option<Arc<dyn StepExecutor>> {
        self.map.get(&ty).cloned()
    }
}

/// 推进引擎。**只持有注册表** —— 会话状态、进度全在 DB 里。
#[derive(Clone)]
pub struct FlowEngine {
    pub registry: Arc<ExecutorRegistry>,
}

/// 一次 `drive` 的结果，给调用方（API）决定怎么回前端。
pub enum DriveOutcome {
    /// 停在 user_talk 节点等用户
    #[allow(dead_code)]
    WaitingAt { step_id: Uuid },
    /// 走完了（没有下游）
    #[allow(dead_code)]
    Finished { last_step_id: Uuid },
}

impl FlowEngine {
    pub fn new() -> Self {
        Self {
            registry: Arc::new(ExecutorRegistry::new()),
        }
    }

    /// 当前所在节点 —— **判断「流程在哪」的唯一入口**。
    ///
    /// 先看 `flow_frames` 最后一条。没有记录不等于「没在跑」：流程没有「运行中」
    /// 这个状态，只有「当前位置在哪」。刚建的会话还没写过记录，当前位置就是
    /// 它角色的 start 节点。
    ///
    /// `None` = 真的没有流（角色没配 start 节点），或者已经走完了。
    pub async fn current_step(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
    ) -> Result<Option<crate::sop::StepNode>, String> {
        let frame = crate::repositories::flow::FrameRepository::current(&ctx.db, session_id)
            .await
            .map_err(|e| e.to_string())?;
        let Some(frame) = frame else {
            return self.start_step_of_session(ctx, session_id).await;
        };
        if frame.payload.get("finished").and_then(|v| v.as_bool()) == Some(true) {
            // 走完了 = 回到起点。流程没有「已结束」这种要停留的状态：
            // 起点通常是个 user_talk 节点，回去之后就是「用户在那儿一直对话」。
            return self.start_step_of_session(ctx, session_id).await;
        }
        Ok(ctx.sops.node(frame.step_id))
    }

    /// 会话所属 SOP 的 entry 节点。
    ///
    /// 会话挂哪个 SOP 在创建时就定死了，所以这里直接查，不用调用方传。
    async fn start_step_of_session(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
    ) -> Result<Option<crate::sop::StepNode>, String> {
        let Some(name) =
            crate::repositories::session::SessionRepository::sop_name(&ctx.db, session_id)
                .await
                .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        let Some(sop) = ctx.sops.get(&name) else {
            return Ok(None);
        };
        Ok(sop.node(sop.spec.entry).cloned())
    }

    /// 启动流程：把 start 节点记成当前位置，然后推进。
    pub async fn start_flow(
        &self,
        ctx: &FlowCtx,
        _role_id: Uuid,
        session_id: Uuid,
    ) -> Result<(), String> {
        // 会话挂的 SOP 决定起点。`role_id` 只留给旧接口占位，不再参与。
        let name = crate::repositories::session::SessionRepository::sop_name(&ctx.db, session_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "会话没有绑定 SOP".to_string())?;
        let sop = ctx
            .sops
            .get(&name)
            .ok_or_else(|| format!("SOP 未加载: {name}"))?;
        let start = sop.spec.entry;
        if sop.node(start).is_none() {
            return Err("SOP 的 entry 节点不存在".to_string());
        }

        self.commit_and_drive(ctx, session_id, start).await?;
        Ok(())
    }

    /// 用户点出口卡片：把目标记成当前位置，然后推进。
    pub async fn next(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        target_step_id: Uuid,
    ) -> Result<(), String> {
        let cur = self
            .current_step(ctx, session_id)
            .await?
            .ok_or_else(|| "当前没有在跑流程".to_string())?;

        if cur.step_type() != Some(StepType::UserTalk) {
            return Err("当前不在用户对话节点".to_string());
        }

        // 合法出口有两种：①节点自己声明的 next ②jump_to 直达
        let is_downstream = cur.next.iter().any(|e| *e == target_step_id);
        let is_jump = cur
            .config
            .get("jump_to")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            == Some(target_step_id);
        if !is_downstream && !is_jump {
            return Err("不是当前节点的下游".to_string());
        }

        self.commit_and_drive(ctx, session_id, target_step_id).await?;
        Ok(())
    }

    /// 记下「走到 target」并推进到底。
    async fn commit_and_drive(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
        target: Uuid,
    ) -> Result<DriveOutcome, String> {
        crate::repositories::flow::FrameRepository::append(
            &ctx.db,
            session_id,
            target,
            serde_json::json!({}),
        )
        .await
        .map_err(|e| e.to_string())?;
        self.drive(ctx, session_id).await
    }

    /// 从当前位置一路推到「需要外部输入」或「没有下游」。
    ///
    /// 这是 [`drive_inner`] 的包壳：**任何失败都要广播出去**。
    /// 流程推进是 `tokio::spawn` 里跑的，错误只 `eprintln` 到服务端的话，
    /// 前端只会看到「界面卡住不动」，完全不知道为什么 —— 这个坑踩过一次。
    async fn drive(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
    ) -> Result<DriveOutcome, String> {
        let out = self.drive_inner(ctx, session_id).await;
        if let Err(e) = &out {
            // ① 记进当前位置那条 frame —— 广播是一次性的，用户刷新时早就没了。
            //    `flow_state` 每次都会读最后一条，所以错误能一直挂在那儿，
            //    直到有人推进流程（那时会 append 新的一条）才消失。
            if let Ok(Some(cur)) =
                crate::repositories::flow::FrameRepository::current(&ctx.db, session_id).await
            {
                // 只改 payload，不新增一条：当前位置没变，变的只是「它为什么停在这」。
                let _ = crate::repositories::flow::FrameRepository::set_error(
                    &ctx.db,
                    cur.id,
                    e,
                )
                .await;
            }
            // ② 同时广播，正在看页面的人立刻看到。
            let _ = ctx.flow_state_tx.send((
                session_id,
                serde_json::json!({
                    "running": false,
                    "error": e,
                }),
            ));
        }
        out
    }

    /// 真正的推进循环。
    ///
    /// 每推一步都往 `flow_frames` 写一条 —— 那既是轨迹也是**唯一**的进度来源。
    /// 中途崩溃最多丢掉「还没写下来的那一步」，不会出现内存和 DB 对不上的情况。
    async fn drive_inner(
        &self,
        ctx: &FlowCtx,
        session_id: Uuid,
    ) -> Result<DriveOutcome, String> {
        loop {
            let Some(step) = self.current_step(ctx, session_id).await? else {
                return Err("流里还没有当前位置".to_string());
            };

            let Some(ty) = step.step_type() else {
                return Err(format!("未知节点类型 {}", step.r#type));
            };

            // user_talk 就是安全停点：不执行、不往后推，等用户点卡片。
            // 停下也要推一次状态 —— 否则前端不知道流已经到位了，会一直显示
            // 「未运行」，而实际上它正停在等用户点卡片。
            if ty == StepType::UserTalk {
                let _ = ctx.flow_state_tx.send((
                    session_id,
                    serde_json::json!({
                        "running": true,
                        "current_step": &step,
                    }),
                ));
                return Ok(DriveOutcome::WaitingAt { step_id: step.id });
            }

            let Some(ex) = self.registry.get(ty) else {
                return Err(format!("没有注册 {} 的执行器", step.r#type));
            };
            let nexts = ex.execute(ctx, session_id, &step).await?;

            let Some(next) = nexts.first().copied() else {
                // 无下游 = 流走完了。记一条终止标记 —— `flow_state` 靠它区分
                // 「停住了在等人」和「已经走完了」，否则照片最后一条算，会一直
                // 说 running:true。
                let _ = crate::repositories::flow::FrameRepository::append(
                    &ctx.db,
                    session_id,
                    step.id,
                    serde_json::json!({ "finished": true }),
                )
                .await;
                let _ = ctx.flow_state_tx.send((
                    session_id,
                    serde_json::json!({ "running": false }),
                ));
                return Ok(DriveOutcome::Finished { last_step_id: step.id });
            };

            // 多下游时取第一条继续推 —— 其余出口是「用户可能选的路」，
            // 在 user_talk 那里由卡片表达，这里不铺开并行分支。
            crate::repositories::flow::FrameRepository::append(
                &ctx.db,
                session_id,
                next,
                serde_json::json!({}),
            )
            .await
            .map_err(|e| e.to_string())?;

            // 推的是**下一步**，不是刚走完的那个：前端拿它高亮当前位置。
            // current_step 的内容下轮开头会读到同一行，所以这里省一次查询，
            // 直接只报「到了哪个节点」——完整结构由前端按需拉 `flow_state`。
            let _ = ctx.flow_state_tx.send((
                session_id,
                serde_json::json!({
                    "running": true,
                    "current_step_id": next,
                }),
            ));
        }
    }
}

impl Default for FlowEngine {
    fn default() -> Self {
        Self::new()
    }
}
