//! 流程引擎：**无状态推进** + 执行器注册表。
//!
//! 与旧版的根本区别：以前每会话一条 `mpsc` 队列 + 一个常驻 `run_loop`，
//! 进度活在内存里，进程一重启就没了。现在进度只存在 `flow_frames` 表里
//! （最后一条 = 当前所在节点），推进是一个纯函数式的过程：
//!
//! ```text
//! drive(session)       循环推到底，直到「需要外部输入」或「没有下游」
//!   step = sessions.step_id 对应的节点
//!   if step 是 user_talk → 停住（它就是安全停点，等用户点卡片）
//!   if step 是 send_command 且 attach_input → 没带输入就停住（等用户填一句话）
//!   执行 step → 拿下游列表 → 写一条新 frame → 继续
//!   没有下游 → 停在原地不动（流程没有「结束」态，也不自动回起点）
//! ```
//!
//! 于是：
//! - **重启不需要恢复**：`flow_frames` 还在，`flow_state` 直接查表。
//! - **没有队列、没有 Notify、没有 Slot**：`user_talk` 不再是「阻塞等待」，
//!   而是 `drive` 的终止条件。用户点卡片 → 走 `next` 接口再进一次 `drive`。
//!
//! 并发：同一个会话可能被两个请求同时推进，所以 `next` 先拿
//! 会话级 `flow_lock`，拿不到就直接返回「正在推进」。

pub mod executor;

use crate::models::flow::StepType;
use crate::AppState;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

/// 这个节点执行前，要不要先跟用户要一句话？
///
/// 只看 `sop.yaml` 里有没有 `attach_input: true`，**不查库** ——
/// 「在等输入」是文件里的事实，刷新重算一遍就有，不用记一份会过期的状态。
fn wants_input(step: &crate::sop::StepNode) -> bool {
    step.r#type == "send_command"
        && step
            .config
            .get("attach_input")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

/// 执行器接口。返回「下一步要启动的端点」列表，空 = 无下游。
///
/// `input` 是**这一次运行才有的**东西，和 `step.config`（文件里写死的配置）
/// 严格分开：
/// - `step.config`：作者写好吗、每次跑都一样的；
/// - `input`：用户刚填的那句话之类，一次运行结束后就没了。
///
/// 目前只有 `send_command` 开了 `attach_input` 时才非空，形如
/// `{"input": "用户填的那句话"}`；其余情况传 `&json!({})`。
/// **引擎不改 `step.config`** —— 拼指令是执行器自己的事，一旦引擎插手改写，
/// 「这条指令到底长什么样」在执行器里就看不出来了。
#[async_trait::async_trait]
pub trait StepExecutor: Send + Sync {
    async fn execute(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        step: &crate::sop::StepNode,
        input: &serde_json::Value,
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
        r.register(StepType::Scene, Arc::new(executor::SceneExecutor));
        r.register(
            StepType::SendCommand,
            Arc::new(executor::SendCommandExecutor),
        );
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

impl FlowEngine {
    pub fn new() -> Self {
        Self {
            registry: Arc::new(ExecutorRegistry::new()),
        }
    }

    /// 拿本会话的流程推进锁。拿不到 = 另一个请求正在推进。
    ///
    /// 锁要包住「读位置 → 校验出口 → 写位置」整段，否则两个请求会各自通过校验、
    /// 各自往前推一步。
    async fn lock_flow(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
        let holder = state
            .runs
            .sessions
            .load_or_create(session_id, state.as_ref())
            .await;
        let lock = Arc::clone(&holder.flow_lock);
        lock.try_lock_owned()
            .map_err(|_| "流程正在推进中，请稍后".to_string())
    }

    /// 当前所在节点 —— **判断「流程在哪」的唯一入口**。
    ///
    /// 读 `sessions.step_id`，不读 `flow_frames` 最后一条：那只是轨迹，写失败或
    /// 并发写两条时会算出两个位置。没有记录（老会话 / 纯对话会话）就回落到 entry。
    ///
    /// `None` = 会话没绑 SOP，或 SOP 未加载。
    pub async fn current_step(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Result<Option<crate::sop::StepNode>, String> {
        let step_id =
            crate::repositories::session::SessionRepository::step_id(&state.sea_db, session_id)
                .await
                .map_err(|e| e.to_string())?;
        let Some(step_id) = step_id else {
            return self.start_step_of_session(state, session_id).await;
        };
        Ok(state.sops.node(step_id))
    }

    /// 会话所属 SOP 的 entry 节点 id。
    ///
    /// 会话挂哪个 SOP 在创建时就定死了，所以这里直接查，不用调用方传。
    /// `None` = 没绑 SOP / SOP 未加载 / entry 节点不存在 —— 此时流程无处可回。
    async fn entry_id_of_session(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Result<Option<Uuid>, String> {
        let Some(name) =
            crate::repositories::session::SessionRepository::sop_name(&state.sea_db, session_id)
                .await
                .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        let Some(sop) = state.sops.get(&name) else {
            return Ok(None);
        };
        let entry = sop.spec.entry;
        if sop.node(entry).is_none() {
            return Ok(None);
        }
        Ok(Some(entry))
    }

    /// 会话所属 SOP 的 entry 节点。
    async fn start_step_of_session(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Result<Option<crate::sop::StepNode>, String> {
        let Some(entry) = self.entry_id_of_session(state, session_id).await? else {
            return Ok(None);
        };
        Ok(state.sops.node(entry))
    }

    /// 用户点出口卡片 / 输入框 `/route` 跳到某个节点：把目标记成当前位置，然后推进。
    ///
    /// **不校验「当前必须是 user_talk」**：`/route` 可以从中间节点直接跳走；
    /// Ctrl+Enter 存下的新节点（`tool_call` / `switch_mode`）插在 `after` 之后，
    /// 也要靠这里走上去才能被流程执行器执行。
    pub async fn next(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        target_step_id: Uuid,
    ) -> Result<(), String> {
        let _guard = self.lock_flow(state, session_id).await?;
        // 当前位置只用来确认「有流程在跑」。位置本身由 `commit_position` 覆盖。
        if self.current_step(state, session_id).await?.is_none() {
            return Err("当前没有在跑流程".to_string());
        }

        // 不校验是不是下游：前端给什么就走到哪。这里只挡一种情况 —— 目标节点
        // 不存在，否则会把当前位置写成一个查不到的 id，之后页面就整片空了。
        if state.sops.node(target_step_id).is_none() {
            return Err("目标节点不存在".to_string());
        }

        self.commit_and_drive(state, session_id, target_step_id)
            .await?;
        Ok(())
    }

    /// `>` 导航：**先在 `from` 上连一条到 `to` 的边，再走上去**。
    ///
    /// 和 [`Self::next`] 的区别只有一件事：`next` 只改位置、不碰文件。
    /// 这里的「导航」是录制动作的一环 —— 走过的路要留在 `sop.yaml` 里，
    /// 下次不用再手画。
    ///
    /// 边是**追加**到 `from.next` 末尾的（已有出口一个不动）：`next` 是分支列表，
    /// 不是链表，删别人的出口等于悄悄改掉画布上别人画的图。`from.next` 里已经有
    /// `to` 就不重复加。
    ///
    /// 写盘走 `SopRegistry::update`（自带写锁 + 校验）。**写盘失败就不动位置** ——
    /// 位置走了、边没连上，用户看到的是「跳过去了，但图里没这条线」。
    pub async fn route_to(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        from_step_id: Uuid,
        to_step_id: Uuid,
    ) -> Result<(), String> {
        let _guard = self.lock_flow(state, session_id).await?;
        if self.current_step(state, session_id).await?.is_none() {
            return Err("当前没有在跑流程".to_string());
        }
        let Some(sop) = state.sops.get_by_step(from_step_id) else {
            return Err("起点节点不存在".to_string());
        };
        if sop.node(to_step_id).is_none() {
            return Err("目标节点不存在".to_string());
        }
        // 跨 SOP 的边画不出来：两份文件各管各的节点表。
        let target_sop_name = state.sops.get_by_step(to_step_id).map(|s| s.spec.name.clone());
        if target_sop_name.as_deref() != Some(sop.spec.name.as_str()) {
            return Err("目标节点不在同一份 SOP 里".to_string());
        }

        let name = sop.spec.name.clone();
        state
            .sops
            .update(&name, None, |spec| {
                let Some(pos) = spec.nodes.iter().position(|n| n.id == from_step_id) else {
                    return Err(vec![format!("起点节点不存在: {from_step_id}")]);
                };
                if spec.nodes[pos].next.contains(&to_step_id) {
                    return Ok(()); // 已经连着，不重复加
                }
                spec.nodes[pos].next.push(to_step_id);
                let errs = crate::sop::validate::validate(spec, &name);
                if errs.is_empty() {
                    Ok(())
                } else {
                    Err(errs)
                }
            })
            .map_err(|e| e.to_string())?;

        self.commit_and_drive(state, session_id, to_step_id)
            .await?;
        Ok(())
    }

    /// 用户在「等输入」的节点上提交那句话，然后继续推进。
    ///
    /// **不落库**：这句话的唯一去处是拼进本轮的 `content`，之后它就是一条普通的
    /// user 消息（`send_command` 执行器会落库），别处再存一份只会问「哪份算数」。
    pub async fn submit_input(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        text: String,
    ) -> Result<(), String> {
        let _guard = self.lock_flow(state, session_id).await?;
        let cur = self
            .current_step(state, session_id)
            .await?
            .ok_or_else(|| "当前没有在跑流程".to_string())?;

        if !wants_input(&cur) {
            return Err("当前节点不需要用户输入".to_string());
        }
        let text = text.trim();
        if text.is_empty() {
            return Err("输入不能为空".to_string());
        }

        self.drive(state, session_id, Some(text.to_string())).await
    }

    /// 记下「走到 target」并推进到底。
    async fn commit_and_drive(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        target: Uuid,
    ) -> Result<(), String> {
        crate::repositories::flow::FrameRepository::commit_position(
            &state.sea_db,
            session_id,
            target,
        )
        .await
        .map_err(|e| e.to_string())?;
        self.drive(state, session_id, None).await
    }

    /// 从当前位置一路推到「需要外部输入」或「没有下游」。
    ///
    /// 这是 [`drive_inner`] 的包壳：**任何失败都要广播出去**。
    /// 流程推进是 `tokio::spawn` 里跑的，错误只 `eprintln` 到服务端的话，
    /// 前端只会看到「界面卡住不动」，完全不知道为什么 —— 这个坑踩过一次。
    ///
    /// `input` = 用户刚填的那句话。**只这一次调用有效**，用掉就没了 ——
    /// 提交它的那个 HTTP 请求一直握到跑完，中间没有断开的地方，不需要落库。
    async fn drive(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        input: Option<String>,
    ) -> Result<(), String> {
        let out = self.drive_inner(state, session_id, input).await;
        if let Err(e) = &out {
            // ① 记进当前位置那条 frame —— 广播是一次性的，用户刷新时早就没了。
            //    `flow_state` 每次都会读最后一条，所以错误能一直挂在那儿，
            //    直到有人推进流程（那时会 append 新的一条）才消失。
            if let Ok(Some(cur)) =
                crate::repositories::flow::FrameRepository::current(&state.sea_db, session_id).await
            {
                // 只改 payload，不新增一条：当前位置没变，变的只是「它为什么停在这」。
                let _ =
                    crate::repositories::flow::FrameRepository::set_error(&state.sea_db, cur.id, e)
                        .await;
            }
            // ② 同时广播，正在看页面的人立刻看到。
            let _ = state.flow_state_tx.send((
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
    /// 每推一步都在同一事务里改 `sessions.step_id` 并追加一条轨迹。
    async fn drive_inner(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        mut input: Option<String>,
    ) -> Result<(), String> {
        loop {
            let Some(step) = self.current_step(state, session_id).await? else {
                return Err("流里还没有当前位置".to_string());
            };

            let Some(ty) = step.step_type() else {
                return Err(format!("未知节点类型 {}", step.r#type));
            };

            // user_talk 就是安全停点：不执行、不往后推，等用户点卡片。
            // 停下也要推一次状态 —— 否则前端不知道流已经到位了，会一直显示
            // 「未运行」，而实际上它正停在等用户点卡片。
            if ty == StepType::UserTalk {
                let _ = state.flow_state_tx.send((
                    session_id,
                    serde_json::json!({
                        "running": true,
                        "current_step": &step,
                    }),
                ));
                return Ok(());
            }

            // send_command 开了 `attach_input`：先拿到用户的一句话再跑。
            // 没拿到就停在这儿等 —— 和上面 user_talk 同一种安全停点：
            // 不占 `flow_lock`、不挂常驻任务，用户提交后走 `submit_input` 再进一次。
            //
            // 引擎只负责把这句话**递进** `input` 字典，拼接是 `SendCommandExecutor`
            // 自己的事。引擎改 `step.config` 再递下去的话，执行器读到的
            // `cfg.content` 就是被人悄悄改过的一份，「这条指令到底长什么样」
            // 在真正发出去的地方反而看不出来。
            let step_input = match (wants_input(&step), input.take()) {
                (true, Some(text)) => serde_json::json!({ "input": text }),
                (true, None) => {
                    let _ = state.flow_state_tx.send((
                        session_id,
                        serde_json::json!({ "running": true, "current_step": &step }),
                    ));
                    return Ok(());
                }
                // 不需要输入的节点：用户那句话（如果还有）直接丢弃。
                // 走到这里说明上一个节点没用掉它，留到下一个节点只会串味。
                (false, _) => serde_json::Value::Null,
            };

            let Some(ex) = self.registry.get(ty) else {
                return Err(format!("没有注册 {} 的执行器", step.r#type));
            };
            let nexts = ex
                .execute(state, session_id, &step, &step_input)
                .await?;

            let Some(next) = nexts.first().copied() else {
                // 无下游 = 这一圈走完了。**停在原地**，不回写 entry。
                //
                // 回写 entry 会让「当前节点」永远不稳定：刚跑完一个叶子节点，位置
                // 立刻被拉回入口，用户在输入框里「在当前节点后面插一个」就插错了地方。
                // 想重新开始，走 `/route` 跳到某个用户节点（`POST /api/flows/next`）。
                //
                // 不写 `finished` 之类的一次性标记 —— 那种标记只是「读的时候
                // 假装在起点」，DB 里其实还停在旧节点上，history 里也会攒一堆
                // 与节点无关的脏记录。
                let _ = state
                    .flow_state_tx
                    .send((session_id, serde_json::json!({ "running": false })));
                return Ok(());
            };

            // 多下游时取第一条继续推 —— 其余出口是「用户可能选的路」，
            // 在 user_talk 那里由卡片表达，这里不铺开并行分支。
            crate::repositories::flow::FrameRepository::commit_position(
                &state.sea_db,
                session_id,
                next,
            )
            .await
            .map_err(|e| e.to_string())?;

            // 推的是**下一步**，不是刚走完的那个：前端拿它高亮当前位置。
            // current_step 的内容下轮开头会读到同一行，所以这里省一次查询，
            // 直接只报「到了哪个节点」——完整结构由前端按需拉 `flow_state`。
            let _ = state.flow_state_tx.send((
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
