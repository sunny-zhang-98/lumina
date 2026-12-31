//! 会话级 run 注册表：把「一次 agent loop」从 HTTP 连接上解绑。
//!
//! # 角色
//!
//! - [`Run`]：一轮对话的**事件仓库**。按 seq 递增堆着这一轮产生的所有事件，
//!   并记着「哪些已经落库」。它自己不跑 loop，只是 loop 和连接共用的黑板。
//! - [`RunManager`]：`session_id → Run` 的登记表，保证一个会话同时只有一轮在跑；
//!   同时登记着所有连着的连接（连接编号 → 出口队列）。
//! - **主循环**：`api/ws` 里那个 `select!`，唯一能写 socket 的地方。它不认业务，
//!   只管从出口队列取帧往外发。
//!
//! 数据流：agent loop → `Run::push` → `Run.events` + **直接塞进每条连接的队列**
//! → 主循环 → 浏览器 socket。
//!
//! # 为什么是「推」而不是「扫」
//!
//! 以前每条连接有一个搬运工，醒来把所有 run 扫一遍挑出没搬过的。问题出在结束
//! 那一刻：run 结束会先把自己从表里摘掉，搬运工醒来就找不到它，最后那条 `done`
//! 永远发不出去 —— 流输出完了前端却不知道结束。
//!
//! 现在 `push` 自己负责塞队列，`done` 也走 `push`，塞完才返回。于是「run 摘表」
//! 发生在「所有连接都收到 `done`」之后，没有时序窗口。
//!
//! 塞用的是不阻塞的 `try_send`：慢连接塞不进去就被踢掉，让它重连补历史。
//! **绝不能阻塞** —— 卡在一个慢连接上会让整条 LLM 流停住。
//!
//! # 什么时候清理
//!
//! `events` 常驻到 run 结束（一轮一般几十 KB）。它必须留到最后：新连接要靠它补
//! 「自己连上之前」发生的事件，而前端刷新时读的是库，两者不重叠。
//! **不要**把 LLM 原始响应体塞进事件里。

use crate::models::agent_types::SseEvent;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

pub struct Run {
    run_id: String,
    session_id: Uuid,
    state: Mutex<RunState>,
    /// 每条连接的出口队列，`连接 id → 发送端`。
    ///
    /// 推事件时**直接往这里塞**，塞完才返回 —— 这是「最后一条不会丢」的全部
    /// 依据：`loop` 的 `send(Done)` 返回时，所有连接的队列里都已经有它了，
    /// 之后这个 run 从登记表里摘掉也不影响任何东西。
    ///
    /// 以前是「每条连接一个搬运工，醒来扫活跃表挑新的」，而 run 结束会先摘表，
    /// 搬运工醒来就找不到它 —— `done` 永远发不出去。改成主动推就没有这个
    /// 时序窗口。
    sinks: Arc<Mutex<HashMap<u64, mpsc::Sender<(Uuid, u64, SseEvent)>>>>,
    /// 用户主动中断（前端「停止」）。和「连接断了」是**两件事** —— loop 现在不跟
    /// 连接同生共死，所以中断必须显式发起（`POST /api/chat/abort`）。
    cancelled: std::sync::atomic::AtomicBool,
    cancel_notify: Notify,
}

struct RunState {
    /// 已分配的最大序号。从 1 开始，0 表示「还没有事件」。
    seq: u64,
    events: Vec<(u64, SseEvent)>,
    /// 已经落库的那条消息，其事件在 `events` 里所占区间的结束位置 ——
    /// 说白了就是「越过这个位置的事件，前端已经有了」。
    ///
    /// 新订阅者从这儿开始发，而不是从 0：刷新时前端刚读过库，已落库的内容不该重发。
    /// 用下标不用 seq，是因为事件列表只追加、天然有序，记下标就够了。
    persisted: usize,
    done: bool,
}

impl Run {
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn session_id(&self) -> Uuid {
        self.session_id
    }

    pub fn last_seq(&self) -> u64 {
        self.state.lock().unwrap().seq
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// 请求中断本轮。幂等 —— 重复调用只是多重置一次标志。
    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
    }

    /// 追加一个事件，**顺手推给所有连接**，返回分配到的 seq。
    ///
    /// 推用的是不阻塞的写法：塞不进（连接断了，或它队列满了读不动）就把这条
    /// 连接从登记表里踢掉，让它重连后自己补历史。**这里绝不能阻塞** —— 一旦
    /// 卡在一个慢连接的队列上，大模型的整条流就停住了。
    ///
    /// **心跳不许走这里** —— ping/pong 是连接层的事，混进来会污染 seq，而 seq 是
    /// 重放的锚点，一旦跳号，重连补发就错位。
    fn push(&self, ev: SseEvent) -> u64 {
        let seq = {
            let mut s = self.state.lock().unwrap();
            s.seq += 1;
            let seq = s.seq;
            s.events.push((seq, ev.clone()));
            seq
        };
        {
            let mut sinks = self.sinks.lock().unwrap();
            sinks.retain(|id, tx| {
                let ok = tx.try_send((self.session_id, seq, ev.clone())).is_ok();
                if !ok {
                    eprintln!(
                        "⚠️ [hub] 连接 {id} 的队列拒收（满/已关），把它从 run 的订阅表里摘掉"
                    );
                }
                ok
            });
        }
        seq
    }

    /// 收尾：**补一条 `done` 推给所有连接**，然后标记结束。
    ///
    /// 这条必须走 `push` —— 它才有 seq，才进得了各连接的队列。以前只置个标志，
    /// 靠搬运工「发现它结束了」，那个发现本身就不可靠。
    ///
    /// 幂等：已经结束就直接返回。
    fn finish(&self) {
        {
            let mut s = self.state.lock().unwrap();
            if s.done {
                return;
            }
            s.done = true;
        }
        self.push(SseEvent::Done);
    }

    /// 取 `after` 之后还需要发的事件。
    ///
    /// - `after = None`：这条连接第一次见到这个 run。跳过已落库的部分（前端读库
    ///   就有），只发还没落库的。
    /// - `after = Some(seq)`：已经在跟了，从上次发到的位置往后取。**不再叠加落库
    ///   过滤**，否则实时跟到一半的内容会因落库而被跳过。
    pub fn replay_after(&self, after: Option<u64>) -> Vec<(u64, SseEvent)> {
        let s = self.state.lock().unwrap();
        let start = match after {
            Some(seq) => s.events.partition_point(|(q, _)| *q <= seq),
            None => s.persisted.min(s.events.len()),
        };
        s.events[start..].to_vec()
    }

    /// 标记「此刻之前的事件都已落库」。
    ///
    /// 落库点调用它，之后进来的订阅者就不会再收到这些事件 —— 它们已经在库里，
    /// 前端读库就能拿到。**只在落库之后调**；提前调等于把内容弄丢。
    ///
    /// 不真删 `events`：删了会让还在实时跟的订阅者游标错位，而内存代价很小
    /// （一轮几十 KB，`done` 时整个 run 回收）。
    fn persist_all(&self) {
        let mut s = self.state.lock().unwrap();
        s.persisted = s.events.len();
    }
}

/// 交给 `run_agent_loop` 的发送端。
///
/// `send` 的签名刻意保持 `Result`：`loop.rs` / `stream.rs` 里那 10 处
/// `let _ = tx.send(...).await` 因此**一行都不用改**，只有类型标注要换。
#[derive(Clone)]
pub struct RunTx {
    run: Arc<Run>,
}

impl RunTx {
    /// 等到用户中断为止。没被中断就一直挂着 —— 当作 `select!` 的一个分支用。
    pub async fn cancelled(&self) {
        if self.run.is_cancelled() {
            return;
        }
        // 先注册再复查，免得「查完、await 前」就被 cancel 掉而漏掉唤醒。
        let notified = self.run.cancel_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.run.is_cancelled() {
            return;
        }
        notified.await;
    }

    pub async fn send(&self, ev: SseEvent) -> Result<(), ()> {
        self.run.push(ev);
        Ok(())
    }

    /// 宣告「此刻之前的事件都已落库」。由 `loop.rs` 在每次写库**成功之后**调用。
    pub fn persisted(&self) {
        self.run.persist_all();
    }
}

use std::sync::atomic::Ordering;

/// 一个会话的全部运行时状态。**会话存在，它就存在**，不随 run 起停消失。
///
/// 全部 `Atomic*` / `RwLock`：loop 里每次用到时现读，绝不缓存到入口，否则
/// 「改完立即生效」就退化成「下一轮才生效」。
///
/// **流程不在这里**：流程是无状态的，进度存在 `flow_frames` 表里，每次推进都
/// 从 DB 现读。
pub struct SessionLive {
    pub session_id: Uuid,
    pub thinking: std::sync::atomic::AtomicBool,
    pub model_id: std::sync::RwLock<Option<String>>,
    /// 会话绑定的 SOP 名。角色这套已经被 SOP 取代。
    pub sop_name: std::sync::RwLock<Option<String>>,
    /// 本会话的工作目录（绝对路径）。`None` = 没设 → 本机工具一律不可用。
    ///
    /// 与 `model_id` 同一套写法：loop 里每次用到时现读，绝不缓存到入口。
    /// 这样用户在界面上改完目录，下一次工具调用立即就在新目录里干活。
    pub workspace_root: std::sync::RwLock<Option<String>>,
    /// 当前所在场景栈（底 → 顶）。栈顶 = 当前场景。空 = 没定位到。
    ///
    /// 只是为了让 `flow.get_scene` 报得出「我在哪几层场景里」，能力表本身仍由
    /// 每轮的 `sop_config` 现算（不在这里缓存）—— 按整个栈叠加。
    pub scene_stack: std::sync::RwLock<Vec<String>>,
    /// 进行中的对话，同会话最多一个。
    pub run: Mutex<Option<Arc<Run>>>,
    /// 流程推进锁：`next` 的「读位置 → 校验 → 写位置」必须串行。
    ///
    /// 用 `tokio::sync::Mutex`：持锁期间要跨 await（推一步可能跑一整轮 LLM）。
    pub flow_lock: Arc<tokio::sync::Mutex<()>>,
}

impl SessionLive {
    /// 建一个空壳。**状态由 `load_state` 补上** —— 建壳不能查库（`get` 到处
    /// 都在同步调），但状态必须来自库。
    pub fn new(session_id: Uuid) -> Self {
        Self {
            session_id,
            thinking: std::sync::atomic::AtomicBool::default(),
            model_id: std::sync::RwLock::new(None),
            sop_name: std::sync::RwLock::new(None),
            workspace_root: std::sync::RwLock::new(None),
            scene_stack: std::sync::RwLock::new(Vec::new()),
            run: Mutex::new(None),
            flow_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// 从库里把会话状态一次性读齐：`sop_name` / `workspace_root` / 模式。
    ///
    /// **这是「会话状态只有一份、且只在加载时读一次」的落点**：读齐之后，
    /// 只有「切换」会改它们（`set_mode`、改目录、改模型），其余地方直接读内存。
    pub async fn load_state(&self, state: &crate::AppState) {
        use sea_orm::EntityTrait;
        let row = crate::repositories::session::entity::Entity::find_by_id(self.session_id)
            .one(&state.sea_db)
            .await
            .ok()
            .flatten();
        let sop_name = row.as_ref().and_then(|s| s.sop_name.clone());
        let workspace_root = row.as_ref().and_then(|s| s.workspace_root.clone());

        eprintln!(
            "-------------------------------- load state {}, {}",
            sop_name.as_deref().unwrap_or("None"),
            workspace_root.as_deref().unwrap_or("None")
        );

        *self.sop_name.write().unwrap() = sop_name.clone();
        *self.workspace_root.write().unwrap() = workspace_root;

        // 优先用 scene 记录的栈快照；无快照则按 step_id 反查单层栈；都没有则留空。
        let branch = crate::repositories::session::SessionRepository::active_branch(
            &state.sea_db,
            self.session_id,
        )
        .await
        .ok()
        .flatten();
        let snapshot =
            crate::repositories::message::last_scene_stack(&state.sea_db, self.session_id, branch)
                .await
                .ok()
                .flatten();
        let scene = match (&sop_name, &row) {
            (Some(name), Some(r)) => r.step_id.and_then(|id| {
                state
                    .sops
                    .get(name)
                    .and_then(|s| s.scene_of_step(id).map(str::to_string))
            }),
            _ => None,
        };
        let stack = snapshot.unwrap_or_else(|| scene.into_iter().collect());
        *self.scene_stack.write().unwrap() = stack;
    }

    pub fn thinking(&self) -> bool {
        self.thinking.load(Ordering::Relaxed)
    }

    /// 当前工作目录。没设返回 `None`。
    pub fn workspace_root(&self) -> Option<String> {
        self.workspace_root.read().unwrap().clone()
    }

    /// 当前所在 scene 名（栈顶）。没定位到返回 `None`。
    pub fn scene(&self) -> Option<String> {
        self.scene_stack.read().unwrap().last().cloned()
    }

    /// 场景栈（底 → 顶）。
    pub fn scene_stack(&self) -> Vec<String> {
        self.scene_stack.read().unwrap().clone()
    }

    /// 重设场景栈（底 → 顶）。**唯一写入口**。
    pub fn set_scene_stack(&self, stack: Vec<String>) {
        *self.scene_stack.write().unwrap() = stack;
    }

    /// 单场景版本：把栈重置成 `[scene]`（旧语义：切到某场景）。
    pub fn set_scene(&self, scene: Option<String>) {
        *self.scene_stack.write().unwrap() = scene.into_iter().collect();
    }

    /// 追加**消息**：播给前端。调用方负责落库，推这条统一走这里。
    ///
    /// 别处不再手写 `user_message_tx.send`。
    pub async fn append_message(
        &self,
        state: &crate::AppState,
        session_id: Uuid,
        msg: crate::models::session::Message,
    ) {
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });
    }

    /// 落位置：写 `sessions.step_id` + 记一条 frame。
    ///
    /// 流程里所有「推进到某节点」都走这里，别处不再直接调 `commit_position`。
    pub async fn commit_position(&self, node: Uuid
    ) -> Result<crate::repositories::flow::Frame, String> {
        crate::repositories::flow::FrameRepository::commit_position(
            &self.app().sea_db,
            self.session_id,
            node,
        )
        .await
        .map_err(|e| e.to_string())
    }

    /// 推一条流程运行态给前端（`flow_state_tx`）。所有 emit 都走这里。
    pub fn emit_state(
        &self,
        running: bool,
        scene: Option<&str>,
        current_step: Option<&crate::sop::spec::StepNode>,
        current_step_id: Option<Uuid>,
        choices: Vec<serde_json::Value>,
    ) {
        let mut map = serde_json::Map::new();
        map.insert("running".into(), serde_json::json!(running));
        map.insert("scene".into(), serde_json::json!(scene));
        map.insert("current_step".into(), serde_json::json!(current_step));
        map.insert(
            "current_step_id".into(),
            serde_json::json!(current_step_id),
        );
        map.insert("choices".into(), serde_json::json!(choices));
        map.insert("error".into(), serde_json::Value::Null);
        let _ = self
            .app()
            .flow_state_tx
            .send((self.session_id, serde_json::Value::Object(map)));
    }

    /// 全局状态。
    pub fn app(&self) -> Arc<crate::AppState> {
        crate::AppState::global()
    }
}

/// 会话运行时状态表。`session_id → SessionLive`，唯一入口。
#[derive(Clone, Default)]
pub struct SessionTable {
    map: Arc<Mutex<HashMap<Uuid, Arc<SessionLive>>>>,
}

impl Default for SessionLive {
    /// 默认值只给测试 / 不需要真实会话的地方用，`session_id` 取 nil。
    /// 真正的会话状态必须走 `SessionTable::create`（查库读齐）。
    fn default() -> Self {
        Self::new(Uuid::nil())
    }
}

impl SessionTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// 只看表里有没有，不创建。
    pub fn get(&self, session_id: Uuid) -> Option<Arc<SessionLive>> {
        self.map.lock().unwrap().get(&session_id).cloned()
    }

    /// 建一个状态齐全的 SessionLive 并放进表里，返回它。
    ///
    /// 查库发生在入表**之前**：放进表的那一刻它就是完整的，其他线程拿到
    /// 不会看到半截状态。
    pub async fn create(&self, session_id: Uuid, state: &crate::AppState) -> Arc<SessionLive> {
        let live = Arc::new(SessionLive::new(session_id));
        live.load_state(state).await;
        Arc::clone(self.map.lock().unwrap().entry(session_id).or_insert(live))
    }

    /// 取（必要时创建）某会话的状态，**保证状态已从库读齐**。
    ///
    /// **唯一的创建入口**：会话首次被访问、或进程重启后第一次访问旧会话时，
    /// 内存是空的 —— 这里查库补上。命中缓存就直接返回，不重复查库：读齐只在
    /// 第一次发生，之后只有「切换」会改这些字段。
    pub async fn load_or_create(
        &self,
        session_id: Uuid,
        state: &crate::AppState,
    ) -> Arc<SessionLive> {
        if let Some(existing) = self.get(session_id) {
            return existing;
        }
        self.create(session_id, state).await
    }

    /// 会话删了，顺手丢掉整个状态。
    pub fn remove(&self, session_id: Uuid) {
        self.map.lock().unwrap().remove(&session_id);
    }

    /// 所有现存的状态（克隆引用，不改表）。
    pub fn all_holders(&self) -> Vec<Arc<SessionLive>> {
        self.map.lock().unwrap().values().cloned().collect()
    }
}

/// 活跃 run 表。`Clone` 是故意的：`RunGuard` 要拿着它才能在 Drop 里摘掉自己。
#[derive(Clone, Default)]
pub struct RunManager {
    /// 会话运行时状态表。`live` / `run` / `flow` 都在 Holder 里。
    pub sessions: SessionTable,
    /// 所有连着的连接。run 推事件时挨个往这里塞 —— 它同时是「谁在收」的唯一
    /// 真相，没有 per-run 的订阅表。
    sinks: Arc<Mutex<HashMap<u64, mpsc::Sender<(Uuid, u64, SseEvent)>>>>,
}

impl RunManager {
    /// 用外部传入的会话表构造 —— 全进程只有一份 `SessionTable`。
    pub fn with_sessions(sessions: SessionTable) -> Self {
        Self {
            sessions,
            sinks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 起一个 run，返回 RAII 守卫。
    ///
    /// 同一会话已有 run 时**拒绝** —— 两个 loop 同时往一个会话写库会产生交错的
    /// 消息历史，`tool_use` / `tool_result` 的配对也会错乱。
    ///
    /// **不查库**：起 run 只需要 `run` 槽和连接表，与会话状态无关。`live` 由
    /// 调用方先 `runs.live(&id, state).await` 取好再传进来。
    pub fn start(&self, live: Arc<SessionLive>) -> Result<RunGuard, String> {
        let session_id = live.session_id;
        let mut slot = live.run.lock().unwrap();
        if let Some(existing) = slot.as_ref() {
            return Err(format!(
                "该会话已有进行中的对话（run {}）",
                existing.run_id()
            ));
        }
        let run = Arc::new(Run {
            run_id: Uuid::new_v4().to_string(),
            session_id,
            state: Mutex::new(RunState {
                seq: 0,
                events: Vec::new(),
                persisted: 0,
                done: false,
            }),
            sinks: Arc::clone(&self.sinks),
            cancelled: std::sync::atomic::AtomicBool::new(false),
            cancel_notify: Notify::new(),
        });
        *slot = Some(Arc::clone(&run));
        drop(slot);
        Ok(RunGuard {
            run,
            session_id,
            manager: self.clone(),
        })
    }

    pub fn get(&self, session_id: &Uuid) -> Option<Arc<Run>> {
        let live = self.sessions.get(*session_id)?;
        live.run.lock().unwrap().clone()
    }

    /// 取（必要时创建）某会话的运行时状态。**不做淘汰** —— 会话数量���下这点内存
    /// 不值得引入过期策略。状态保证已从库读齐。
    pub async fn live(&self, session_id: &Uuid, state: &crate::AppState) -> Arc<SessionLive> {
        self.sessions.load_or_create(*session_id, state).await
    }

    /// 会话删了，顺手丢掉它的开关。
    pub fn drop_live(&self, session_id: &Uuid) {
        self.sessions.remove(*session_id);
    }

    /// 中断某会话正在跑的 run。返回是否真有东西被中断。
    pub fn cancel(&self, session_id: &Uuid) -> bool {
        match self.get(session_id) {
            Some(run) => {
                run.cancel();
                true
            }
            None => false,
        }
    }

    /// 摘掉一条。`run_id` 必须对上 —— 顶替场景下旧 guard 退出时表里可能已经是新 run，
    /// 无脑 `remove` 会把别人的删掉（和 `PluginConnection::conn_id` 同一个坑）。
    fn remove(&self, session_id: &Uuid, run_id: &str) {
        let Some(live) = self.sessions.get(*session_id) else {
            return;
        };
        let mut slot = live.run.lock().unwrap();
        let same = slot.as_ref().map(|r| r.run_id() == run_id).unwrap_or(false);
        if same {
            *slot = None;
        }
    }

    /// 当前所有活跃 run 的快照（克隆 `Arc`，不改表）。连接建好的时候用它补历史。
    pub(crate) fn all(&self) -> Vec<Arc<Run>> {
        self.sessions
            .all_holders()
            .iter()
            .filter_map(|l| l.run.lock().unwrap().clone())
            .collect()
    }

    /// 连接的出口队列建好后登记进来，返回它的编号（注销时要用）。
    ///
    /// 登记之后所有 run 的事件都会推进来。所以调用方**必须先把历史补进自己的
    /// 队列再登记**，否则会漏掉「登记之前」已经发生的那些。
    pub fn register_conn(&self, tx: mpsc::Sender<(Uuid, u64, SseEvent)>) -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.sinks.lock().unwrap().insert(id, tx);
        id
    }

    /// 连接走了。不调也不会错（推送失败时会被自动踢掉），但调了能立刻释放。
    pub fn unregister_conn(&self, id: u64) {
        self.sinks.lock().unwrap().remove(&id);
    }
}

/// run 的 RAII 守卫：Drop 时标记 done 并把自己从表里摘掉。
///
/// 用 Drop 而不是让调用方手动收尾，是因为 loop **panic 时也要解绑** —— 否则那个会话
/// 会永远卡在「已有进行中的对话」，用户再也发不出消息。
pub struct RunGuard {
    run: Arc<Run>,
    session_id: Uuid,
    manager: RunManager,
}

impl RunGuard {
    pub fn tx(&self) -> RunTx {
        RunTx {
            run: Arc::clone(&self.run),
        }
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.run.finish();
        self.manager.remove(&self.session_id, self.run.run_id());
    }
}
