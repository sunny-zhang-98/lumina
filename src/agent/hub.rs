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
use tokio::sync::{mpsc, Notify};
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
                    eprintln!("⚠️ [hub] 连接 {id} 的队列拒收（满/已关），把它从 run 的订阅表里摘掉");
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
    pub fn last_seq(&self) -> u64 {
        self.run.last_seq()
    }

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

/// 会话级实时开关。**与会话同生命周期，不随 run 起停消失**。
///
/// 全部 `Atomic*` / `RwLock`：loop 里每次用到时现读，绝不缓存到入口，否则
/// 「改完立即生效」就退化成「下一轮才生效」。
#[derive(Default)]
pub struct SessionLive {
    pub thinking: std::sync::atomic::AtomicBool,
    pub model_id: std::sync::RwLock<Option<String>>,
    /// 会话绑定的 SOP 名。角色这套已经被 SOP 取代。
    pub sop_name: std::sync::RwLock<Option<String>>,
    /// 本会话的工作目录（绝对路径）。`None` = 没设 → 本机工具一律不可用。
    ///
    /// 与 `model_id` 同一套写法：loop 里每次用到时现读，绝不缓存到入口。
    /// 这样用户在界面上改完目录，下一次工具调用立即就在新目录里干活。
    pub workspace_root: std::sync::RwLock<Option<String>>,
    /// `workspace_root` 是否已经与数据库对齐过。
    ///
    /// **必需**：`SessionLive` 是进程内状态，重启后是空的；而 `workspace_root`
    /// 是**落库**的。没有这个标志就分不清「用户没设目录」和「还没来得及从库里读」
    /// —— 前者要让工具报 `NO_WORKSPACE`，后者必须先去查库。
    pub workspace_loaded: std::sync::atomic::AtomicBool,
}

impl SessionLive {
    pub fn thinking(&self) -> bool {
        self.thinking.load(Ordering::Relaxed)
    }

    /// 当前工作目录。没设返回 `None`。
    pub fn workspace_root(&self) -> Option<String> {
        self.workspace_root.read().unwrap().clone()
    }

    /// 若内存里还没有值，就从库里读一次并回填。
    ///
    /// **只在 `workspace_root` 为 `None` 且还没加载过时查库**：已经设过目录的
    /// 会话不必每次工具调用都查一遍 —— 那是热路径（一次对话里几十次工具调用）。
    ///
    /// 查库失败时静默当作「没设」：拿不到工作目录的后果是工具报 `NO_WORKSPACE`，
    /// 一个能看懂的错；而如果因此让整次工具调用失败，错误会变成一个面向数据库的
    /// 技术细节，对模型毫无用处。
    pub async fn ensure_workspace_root(&self, db: &sea_orm::DatabaseConnection, id: Uuid) {
        use std::sync::atomic::Ordering;
        if self.workspace_loaded.swap(true, Ordering::Relaxed) {
            return;
        }
        let from_db = crate::repositories::session::SessionRepository::workspace_root(db, id)
            .await
            .ok()
            .flatten();
        *self.workspace_root.write().unwrap() = from_db;
    }
}

/// 一个会话的全部运行时状态。
///
/// **流程不在这里**：流程是无状态的，进度存在 `flow_frames` 表里，
/// 每次推进都从 DB 现读。这里只剩「正在对话」和「实时开关」这类
/// 真的只活在进程里的东西。
pub struct SessionHolder {
    pub session_id: Uuid,
    /// 实时开关：run 起停不影响，随会话存活。
    pub live: Arc<SessionLive>,
    /// 进行中的对话，同会话最多一个。
    pub run: Mutex<Option<Arc<Run>>>,
    /// 流程推进锁：`next` / `start_flow` 的「读位置 → 校验 → 写位置」必须串行。
    ///
    /// 用 `tokio::sync::Mutex`：持锁期间要跨 await（推一步可能跑一整轮 LLM）。
    pub flow_lock: Arc<tokio::sync::Mutex<()>>,
}

impl SessionHolder {
    fn new(session_id: Uuid) -> Self {
        Self {
            session_id,
            live: Arc::new(SessionLive::default()),
            run: Mutex::new(None),
            flow_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// 拿一份实时开关的引用（给 API 层用）。
    pub fn live_arc(&self) -> Arc<SessionLive> {
        Arc::clone(&self.live)
    }
}

/// 会话运行时状态表。`session_id → SessionHolder`，唯一入口。
#[derive(Clone, Default)]
pub struct SessionTable {
    map: Arc<Mutex<HashMap<Uuid, Arc<SessionHolder>>>>,
}

impl SessionTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// 取（必要时创建）某会话的 Holder。
    pub fn get_or_create(&self, session_id: Uuid) -> Arc<SessionHolder> {
        Arc::clone(
            self.map
                .lock()
                .unwrap()
                .entry(session_id)
                .or_insert_with(|| Arc::new(SessionHolder::new(session_id))),
        )
    }

    /// 会话删了，顺手丢掉整个 Holder。
    pub fn remove(&self, session_id: Uuid) {
        self.map.lock().unwrap().remove(&session_id);
    }

    /// 所有现存的 Holder（克隆引用，不改表）。
    pub fn all_holders(&self) -> Vec<Arc<SessionHolder>> {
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
    pub fn start(&self, session_id: Uuid) -> Result<RunGuard, String> {
        let holder = self.sessions.get_or_create(session_id);
        let mut slot = holder.run.lock().unwrap();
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
        let holder = self.sessions.get_or_create(*session_id);
        let r = holder.run.lock().unwrap().clone();
        r
    }

    /// 取（必要时创建）某会话的实时开关。**不做淘汰** —— 会话数量级下这点内存
    /// 不值得引入过期策略。
    pub fn live(&self, session_id: &Uuid) -> Arc<SessionLive> {
        // SessionLive 在 Holder 里且不可变，用 Arc 转出一份引用即可 ——
        // 但要拿 `Arc<SessionLive>`，得让它本身是 Arc 字段。见下方 `SessionHolder`。
        self.sessions.get_or_create(*session_id).live_arc()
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

    /// 所有活跃 run 的 `(session_id, run_id, last_seq)`。给 `/api/sessions` 算角标用，
    /// 一次取完 —— 别按会话逐个查（那是 N+1）。
    pub fn snapshot(&self) -> Vec<(Uuid, String, u64)> {
        self.sessions
            .all_holders()
            .iter()
            .filter_map(|h| h.run.lock().unwrap().clone())
            .map(|r| (r.session_id(), r.run_id().to_string(), r.last_seq()))
            .collect()
    }

    /// 摘掉一条。`run_id` 必须对上 —— 顶替场景下旧 guard 退出时表里可能已经是新 run，
    /// 无脑 `remove` 会把别人的删掉（和 `PluginConnection::conn_id` 同一个坑）。
    fn remove(&self, session_id: &Uuid, run_id: &str) {
        let holder = self.sessions.get_or_create(*session_id);
        let mut slot = holder.run.lock().unwrap();
        let same = slot
            .as_ref()
            .map(|r| r.run_id() == run_id)
            .unwrap_or(false);
        if same {
            *slot = None;
        }
    }

    /// 当前所有活跃 run 的快照（克隆 `Arc`，不改表）。连接建好的时候用它补历史。
    pub(crate) fn all(&self) -> Vec<Arc<Run>> {
        self.sessions
            .all_holders()
            .iter()
            .filter_map(|h| h.run.lock().unwrap().clone())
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

    pub fn run(&self) -> &Arc<Run> {
        &self.run
    }

    pub fn session_id(&self) -> Uuid {
        self.session_id
    }

    pub fn run_id(&self) -> &str {
        self.run.run_id()
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.run.finish();
        self.manager.remove(&self.session_id, self.run.run_id());
    }
}
