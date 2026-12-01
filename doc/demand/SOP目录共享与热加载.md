# SOP 目录共享与热加载

> 状态：方案待评审　|　涉及：`src/sop/`、`src/api/sops.rs`、`src/main.rs`、前端 SOP 编辑器

## 1. 问题

`~/.lumina/sops/` 是**共享目录**，用户、编辑器、脚本都该能直接改它。
但现在的实现把它当一个独占资源来管，结果是一处设计错位带来的三类故障。

### 1.1 症状：`PUT /api/sops/{name}` 返回 409

```
SOP 目录未加锁（可能有另一个实例在运行），本次不提供写入
```

这条来自 `src/api/sops.rs:248 / 308 / 412 / 515`。四个写接口（保存 / 改元信息 /
改模式 / 删除）进来第一件事就是检查 `state.sop_lock.is_none()`，不持有就拒写。

`state.sop_lock` 来自 `src/main.rs:294` 的 `sop::DirLock::acquire()` —— 用
`create_new(true)` 建 `~/.lumina/sops/.lumina.lock` 文件，进程退出时 `Drop` 删。
没有任何 pid 判活逻辑，注释里明确写了这是「有意取舍」。

它带来的失效路径：

| 路径 | 后果 |
|---|---|
| 真有两个实例 | 后启动的那个永远只读，前端要到点保存才知道 |
| `kill -9` / OOM / 断电 | 锁文件残留，此后**每次启动都只读**，只能人工 `rm` |
| `default_root()` 两次调用结果不同 | 锁加在 A 目录、写到 B 目录，表现为随机 409 |

共同点：**它挡的不是文件并发，而是「另一个 Lumina 实例」**。目标本身没错，
但用「进程独占锁」实现，代价是让共享目录变成独占资源 —— 与它作为共享文件的
定位直接冲突。

### 1.2 症状：内存索引与磁盘可能不一致

现在有**两套读法**：

- `get_sop` / `list_sops`（`src/api/sops.rs:163,184`）每次请求现扫盘，不读内存。
- 其余读路径走 `state.sops`（如 `src/main.rs:225`）。

于是同一时刻，接口返回的内容可能是内存索引里没有的。`SopRegistry::reload()`
存在（`src/sop/mod.rs:166`）但只被 `POST /api/sops/reload` 手工调用。

### 1.3 症状：写盘序列没有互斥

`store::save` / `store::update` / `store::remove` 是裸的 `std::fs` 调用，整个
「读盘 → 改 → 序列化 → 写 tmp → rename」序列没有任何进程内锁。

`SopRegistry` 里那两把 `RwLock` 保护的是**内存索引**，不保护磁盘写入 ——
`save()` 是先写盘、成功后才 `insert_loaded()`，写盘那段完全暴露。

> 关于 `.sop.yaml.tmp` 文件名固定：**加进程内锁之后这不是问题**。
> 每个 SOP 一把锁，同名写入串行化，临时文件不会撞。不加锁才需要随机后缀。

### 1.4 症状：`default_root()` 被反复调用

`src/sop/load.rs:104` 的 `default_root()` 每次读 `HOME` / `USERPROFILE`，
取不到退回 `.`。它在 5 处被调用：`main.rs:278`、`main.rs:294`、
`api/sops.rs:163`、`api/sops.rs:183`，以及 `SopRegistry::load_default()`。

两次调用之间环境若不同，得到的路径就不同 —— 锁、读、写可能落在不同目录。
属于隐患，不是当前 409 的主因，但应当一次性消除。

## 2. 目标

1. **共享目录就该能共享**：Lumina 和外部编辑器 / 脚本同时用，不做跨进程独占。
2. **磁盘为准**：外部改动要能进到系统里，而不是让用户重启或手点 reload。
3. **不丢数据**：任何自动同步都不能覆盖用户正在编辑的内容。
4. **分工明确**：接口（get / list）始终返回磁盘真相；内存索引是运行时快照，
   由监听驱动最终一致。两者短暂不一致是设计，不是要消灭的缺陷。

## 3. 非目标

- **不做跨进程写互斥**。并发写只来自「Lumina + 外部编辑器 / 脚本」，
  两个 Lumina 实例不该存在（同一端口起不来）。乐观锁（`expect_hash`）挡住的
  是「读之后被外部改过」；挡不住「比对到 rename 之间」的毫秒级窗口 —— 接受。
- 不做细粒度接口（加节点 / 改连线各发一次请求）。整份 `PUT` 不变。
- 不引入 DB。SOP 仍是纯文件。

## 4. 方案

### 4.1 删掉跨进程独占锁

**改动**

- `src/sop/store.rs`：删除 `DirLock` 结构体及其 `Drop` 实现。
- `src/sop/mod.rs:16`：从 `pub use` 里去掉 `DirLock`。
- `src/main.rs:120,294`：`AppState.sop_lock` 字段删除，`acquire` 调用删除。
- `src/api/sops.rs`：四处 `if state.sop_lock.is_none() { ... 409 ... }` 删除
  （`:248`、`:308`、`:412`、`:515`）。

**顺带**：`sop::load::default_root()` 的结果只算一次，作为 `SopRegistry.root`
的初始值保留，所有地方改用 `state.sops.root()`，不再重新计算结果。
`main.rs` 里 seed 和 `load_from` 用同一个 `PathBuf`。

### 4.2 进程内写锁

**改动**

- `SopRegistry` 增加一个字段：

```rust
/// 写盘串行化。只锁磁盘写入，不锁内存索引（那两把 RwLock 各管各的）。
/// 粒度是整份 SOP 一根锁，不是全局一把 —— 不同 SOP 的写入可以并行。
write_locks: RwLock<HashMap<String, Arc<std::sync::Mutex<()>>>>,
```

- `save` / `update` / `remove` 进来先取本份 SOP 的锁，持锁期间做完
  「读盘 → 改 → 写 tmp → rename → 重新解析 → 换索引」。
- 锁不存在就懒创建；**锁项只增不删**（`remove` 后保留，重名新建复用）。
  数量就是出现过的 SOP 名字数（几十个），可忽略；换来的是「同一名字永远同一把锁」，
  避免删了再加时两个线程各拿一把新锁并发写。

**为什么是 `std::sync::Mutex` 而不是 tokio 的**：写盘全程是同步 `std::fs`，
持锁期间没有任何 `await`，不需要异步锁。（`tokio::sync::Mutex` 只在需要跨
`await` 持锁时才有意义。）

**顺序要求**：**先拿写锁，再动内存索引**。反过来会出现「索引已经是新内容、
磁盘还是旧的」的窗口，热加载会把这个旧值读回来覆盖掉。

**取锁顺序（防死锁）**：锁表是 `RwLock<HashMap<...>>`。拿锁必须
「读锁表 → clone `Arc` → 释放锁表 → 再拿 `Arc` 锁」。
绝不能在持着锁表锁的时候去 lock 那把 `Arc`，反之亦然。

### 4.3 文件监听与热加载

**新增 `src/sop/watch.rs`**

- 依赖 `notify`（跨平台 inotify / FSEvents / kqueue）。
- 监听模式用 **Recursive，再按路径过滤**：只有 `<root>/<name>/sop.yaml` 才算一份
  SOP。为什么要递归而不是 NonRecursive —— NonRecursive 只看得到子目录本身的
  增删，看不到子目录**里面**的文件写入。过滤逻辑在 `sop_name_of()`。
- **防抖 250 ms**：编辑器保存是「写 tmp + rename」或「truncate 后写」，
  一次保存会产生 3～5 个事件，且可能在半份 YAML 时就触发。合并成一个。
- 事件 → 判断文件当前是否存在：
  - 存在 → `load_one()` → 通过校验就 `insert_loaded()`，**失败则保留旧内存版本**，
    把错误记进加载报告。不能因为编辑器保存到一半就把在用的 SOP 摘掉。
  - 不存在 → 目录被删，从索引摘掉该名字。

**忽略自己写盘引发的事件**

`store::save` 的 `rename` 也会被 `notify` 看到，导致写完立刻重载一遍。
处理方式：写锁持有期间记一个「刚写入的 fingerprint」，监听线程看到同名
且 fingerprint 相同的变更就跳过。比按时间戳忽略更准，且不会误吞真正的外部修改。

**启动顺序（必须遵守）**

```
ensure_seeded  →  load_from  →  启动 watch 线程
```

`ensure_seeded`（`src/sop/builtin.rs:54`）会写文件，监听器若先起来会收到一串事件。

**读路径不动**

`get_sop` / `list_sops` **保持现扫盘**，这是对的：接口永远返回磁盘真相，
前端打开编辑器拿到的 spec + fingerprint 都来自磁盘，保存链路不变。
监听只负责更新内存索引，不碰接口这条已经正确的路。

`POST /api/sops/reload` **保留**，作为内存索引的兜底：inotify 队列溢出、
网络盘不支持事件时会漏。前端可以手动触发。

### 4.4 前端提醒：服务端推送，不轮询

**复用现有 WebSocket，不新开通道、不轮询**

项目已经有 `/api/ws` 长连接，`ServerFrame` 里已有 `PluginStatus` / `FlowState` /
`UserMessage` 三种连接级事件，都是 `AppState` 上一个 `broadcast::Sender` +
`api/ws/mod.rs` 里 spawn 一个转发任务。SOP 变更照抄这套：

```rust
// main.rs：AppState 新增
pub(crate) sop_changed_tx: tokio::sync::broadcast::Sender<SopChangedNotice>,

#[derive(Debug, Clone, serde::Serialize)]
pub struct SopChangedNotice {
    pub name: String,
    /// 新内容的指纹。`ok: false` 时为空 —— 此时磁盘上的内容不可用。
    pub fingerprint: String,
    /// 加载是否成功。false = 外部改坏了，内存里仍是旧版本（见 4.3）。
    pub ok: bool,
    /// 文件被删了。与「yaml 改坏了」区分开 —— 两者都 `ok: false`，
    /// 但前端该说的话不一样：一个是「这份 SOP 没了」，一个是「有人在改、改坏了」。
    pub deleted: bool,
    /// `ok: false` 时的逐条错误。
    pub errors: Vec<String>,
}

// api/ws/frame.rs：ServerFrame 新增
SopChanged { notice: SopChangedNotice },
```

`src/sop/watch.rs` 每完成一次重载就 `sop_changed_tx.send(...)`；
`api/ws/mod.rs` 加第四个转发任务，与另外三个完全同构（含 `Lagged` 时 `continue`）。

**前端：加一条模块级总线，不动 socket 单例**

`agentSocket` 是 `ChatView` 里 `new` 出来的局部实例，SOP 编辑器（`FlowEditor` /
`RoleSettingsDialog`，走 `useSopDraft`）够不着它。把它提成模块单例要连带改
「ChatView 卸载时关不关连接」「各处 `onFrame` 要不要退订」，牵连太大。

所以中间放一层 `frontend/src/api/sopEvents.ts`：

```
ChatView 的 socket ──帧──▶ emitSopChanged ──▶ 各个 useSopDraft 实例
```

`ChatView` 加一个 `onFrame` 分派（和 `plugin_status` / `flow_state` 那几处同构），
`useSopDraft` 用 `onSopChanged` 订阅并在 `onScopeDispose` 退订。

已知限制：SOP 编辑器目前只在 `/`（ChatView）页面里开，所以帧一定收得到。
以后要在别的页面编辑 SOP，那个页面也得接一次 `emitSopChanged`。

**前端逻辑：收到事件才动，不收到什么都不做。**

```
收到 SopChanged:
  fingerprint === 手上的 baseHash ?  → 忽略（可能是自己刚保存的回声）
  当前没打开这份 SOP              → 什么都不做
  打开了，且 dirty === false      → 用新内容替换草稿，Toast「已同步」
  打开了，且 dirty === true       → 弹三选一，绝不替用户选
```

关键点：**没有修改时是「等通知 → 直接替换」，不需要任何轮询**。
只有 dirty 时才需要人工决策，而那也是事件触发的，不是轮询触发的。

**「自己保存的回声」怎么处理**

`store::save` 成功后内存指纹已经变了，watch 会再推一次 `SopChanged`。
4.3 里已经在写锁持有期间记了「刚写入的 fingerprint」，监听线程看到同值就跳过 ——
**在服务端跳过，而不是靠前端比对**。前端的 `baseHash` 比对只是第二道保险
（保存后前端会重新 `GET` 一次刷新 `baseHash`，见 `useSopDraft.ts:101`）。

**三选一的三个出口**

| 选项 | 行为 |
|---|---|
| 保留我的 | 用当前草稿覆盖磁盘，`expect_hash` 传 `null`（明确表示「我知道我在覆盖」） |
| 加载新的 | 丢弃草稿，`load(name)` 重新拉 |
| 稍后再说 | 什么都不做，但**在这份 SOP 上停止再弹**，直到用户下次操作 |

现在 `useSopDraft` 的 409 文案是「请关掉重开再改」，等于让用户手动重做一遍，
体验很差 —— 上面三个出口是补这个洞。

## 5. 改动清单

| # | 文件 | 内容 | 性质 |
|---|---|---|---|
| 1 | `src/sop/store.rs` | 删 `DirLock` | 修复 |
| 2 | `src/sop/mod.rs` | 加 `write_locks`；`save`/`update`/`remove` 取锁；锁表取锁顺序写死 | 修复 |
| 3 | `src/api/sops.rs` | 删 4 处 409；`get_sop`/`list_sops` 改带 State、用同一个 root，仍扫盘 | 修复 |
| 4 | `src/main.rs` | 删 `sop_lock` 字段与 `acquire`；`default_root()` 只算一次 | 修复 |
| 5 | `src/sop/watch.rs` | 新建：`notify` + 防抖 + 单份重载 + 失败保留旧版 + 广播（含 remove） | 新增 |
| 6 | `src/main.rs` | 启动 watch 线程（seed → load → watch）；新增 `sop_changed_tx` | 新增 |
| 7 | `src/api/ws/frame.rs` + `ws/mod.rs` | `ServerFrame::SopChanged` + 第四个转发任务 | 新增 |
| 8 | `frontend/src/api/socket/frames.ts` | `sop_changed` 帧 + `SopChangedNotice` 类型 | 新增 |
| 9 | `frontend/src/api/sopEvents.ts` | 模块级总线：帧 → 各 `useSopDraft` | 新增 |
| 10 | `frontend/src/composables/useSopDraft.ts` | 订阅 + 三态处理 + `resolveExternalChange` | 新增 |
| 11 | `frontend/src/components/flow/FlowEditor.vue` | 裁决条 UI（保留我的 / 加载新的 / 稍后再说） | 新增 |
| 12 | `frontend/src/views/ChatView.vue` | `sop_changed` 帧分派 → `emitSopChanged` | 新增 |
| 13 | `Cargo.toml` | 加 `notify` | 依赖 |

**1～4 是修 bug**，不改行为语义，可先单独上线。
**5～13 是功能**。第 3 条里「带 State」只是拿同一个 root，扫盘行为不变。

## 6. 风险

### 中

**R1：`remove` 与监听器打架。**
删目录触发一串事件；用户「删了又重建」时，事件顺序可能导致索引状态错乱。
→ 防抖后按「文件当前是否存在」判断，而不是按事件类型判断。

**R2：`ensure_seeded` 也写盘。**
启动时写 `sop.yaml`，监听器若先起来会收到一堆事件。
→ 用 4.3 的启动顺序强制 seed → load → watch。

**R3：内存里的 `Arc<LoadedSop>` 是快照。**
`get()` 返回 `Arc`，热重载替换后，**已经在跑流程的调用方仍持旧 `Arc`**。
这是对的（不该中途换掉正在执行的流程），但要确认没有地方期望「立刻看到新内容」。

**R4：409 语义收窄。**
之前 409 有两种含义（未加锁 / 磁盘被改），删锁后只剩 `Stale` 一种。
前端按 409 分支的地方（`useSopDraft.ts:106`、`RoleSettingsDialog.vue:198`）
要确认只依赖 `Stale` 语义。

**R5：`broadcast` 容量与 `Lagged`。**
SOP 变更频率极低，容量 64 足够。`Lagged` 时按现有三个转发任务的做法 `continue`
—— 丢一次事件意味着前端停在旧内容，直到用户手动刷新或保存时撞 409。
可接受，但要在注释里写明这是有意取舍。

**R6：监听失效只影响运行时快照，不影响接口。**
inotify 漏事件时，`get_sop` 仍返回磁盘真相（因为扫盘），保存不会因此 409。
受影响的是内存索引不更新 → 新开的流程读到旧 spec。
→ 缓解：保留 `POST /api/sops/reload`。

### 低

**R7：`notify` 新依赖。**
需要重启 `cargo run` 才生效。网络盘（NFS/SMB）通常不支持 inotify 事件。

**R8：`sop_lock` 字段的其它引用。**
删除前需全量搜索确认没有别处用它判断「是否可写」。

## 7. 验收

1. 删锁后重启 → 能写，没有 409；`kill -9` 后重启 → 能写，不需要人工删文件。
2. 外部编辑器改 `sop.yaml` → WebSocket 收到 `sop_changed`，内存索引已更新。
3. 外部把 `sop.yaml` 改成坏 YAML → 内存里旧版本**仍可用**，事件里 `ok: false` + 错误。
4. 外部删掉整个目录 → 事件里 `deleted: true`，内存索引已摘掉，接口返回 404。
5. 编辑器打开、有未保存改动时外部改文件 → 出现裁决条，选「保留我的」能覆盖成功。
6. 编辑器打开、无改动时外部改文件 → 自动同步，无需任何点击。
7. 两个请求同时 `PUT` 同一份 → 串行完成，无交错内容。
8. 自己保存后 → **不应**收到 `sop_changed`（服务端已按指纹跳过）。
9. 启动时不应因为 `ensure_seeded` 的写盘触发一轮 `sop_changed`（watch 在 seed 之后才起）。
