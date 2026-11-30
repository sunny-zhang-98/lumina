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

1. **共享目录就该能共享**：多个实例、外部编辑器同时用，不做跨进程独占。
2. **磁盘为准**：外部改动要能进到系统里，而不是让用户重启或手点 reload。
3. **不丢数据**：任何自动同步都不能覆盖用户正在编辑的内容。
4. **一致**：同一份 SOP 在内存、接口、磁盘上不出现三个版本。

## 3. 非目标

- **不做跨进程写互斥**。两个实例同时改同一份 SOP，后写的会覆盖先写的。
  指纹比对只能挡住「读之后被改」，挡不住「比对到 rename 之间的窗口」。
  这是明确接受的取舍：目录是共享的，靠「改完提示刷新」兜底，不靠锁。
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
write_locks: RwLock<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
```

- `save` / `update` / `remove` 进来先取本份 SOP 的锁，持锁期间做完
  「读盘 → 改 → 写 tmp → rename → 重新解析 → 换索引」。
- 锁不存在就懒创建；`remove` 完成后顺手删掉。

**为什么是 `tokio::sync::Mutex`**：写盘在 async handler 里，持锁期间会
`await`（虽然目前是同步 IO）。用 `std::sync::Mutex` 跨 `await` 会触发
`Send` 问题。这一处 IO 是本地小文件，同步做也可接受，但锁类型用 tokio 的更稳。

**顺序要求**：**先拿写锁，再动内存索引**。反过来会出现「索引已经是新内容、
磁盘还是旧的」的窗口，热加载会把这个旧值读回来覆盖掉。

### 4.3 文件监听与热加载

**新增 `src/sop/watch.rs`**

- 依赖 `notify`（跨平台 inotify / FSEvents / kqueue）。
- 监听 `root` 下**一级子目录**的 `sop.yaml`，不递归 —— `assets/`、备份目录不该触发。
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

**读路径统一**

- `api/sops.rs:163,184` 改成读 `state.sops`，不再现扫盘。
  **这一步必须和 4.3 一起上线** —— 现在「现扫盘」本身就在提供热更新，
  单改读内存而监听没做好，是行为退化。
- `POST /api/sops/reload` **保留**，作为兜底：inotify 队列溢出、网络盘不支持
  事件时会漏。前端可以手动触发。

### 4.4 前端提醒

**A. 指纹来源变更**

`GET /api/sops/{name}` 的 `fingerprint` 从「现扫盘算出」变成「内存里算」。
监听漏事件时指纹是旧的 → 保存会误报 409。这是保留 `/reload` 的理由。

**B. 变更通知**

新增 `GET /api/sops/hashes` → `{ "programming": "ab12...", "code-writer": "cd34..." }`。
只返回指纹，不返回 spec（大 SOP 全量返回吃带宽）。

前端每 8 秒轮询一次，与手上的 `baseHash` 比对。**三种情况必须分开**：

| 状态 | 行为 |
|---|---|
| 没在编辑这份 | 静默刷新，Toast 一句「`programming` 已被外部更新」 |
| 在编辑，**无**未保存改动 | 自动换成新内容，提示已同步 |
| 在编辑，**有**未保存改动 | **不自动换**，弹「磁盘内容已变：保留我的 / 加载新的 / 放弃编辑」，绝不替用户选 |

第三种是最容易做错的一种。现在 `useSopDraft` 的 409 文案是「请关掉重开再改」，
等于让用户手动重做一遍，体验很差 —— 这里要补上「保留我的」这个出口：
选它就直接用当前草稿覆盖，把 `expect_hash` 置为 `null`。

## 5. 改动清单

| # | 文件 | 内容 | 性质 |
|---|---|---|---|
| 1 | `src/sop/store.rs` | 删 `DirLock`；`save`/`update`/`remove` 不再自带指纹校验职责外的逻辑 | 修复 |
| 2 | `src/sop/mod.rs` | 加 `write_locks`；`save`/`update`/`remove` 取锁；`root()` 复用 | 修复 |
| 3 | `src/api/sops.rs` | 删 4 处 409；`get_sop`/`list_sops` 改读内存；加 `hashes` | 修复 + 新增 |
| 4 | `src/main.rs` | 删 `sop_lock` 字段与 `acquire`；`default_root()` 只算一次 | 修复 |
| 5 | `src/sop/watch.rs` | 新建：`notify` + 防抖 + 单份重载 + 失败保留旧版 | 新增 |
| 6 | `src/main.rs` | 启动 watch 线程（seed → load → watch） | 新增 |
| 7 | `src/main.rs` | 路由加 `GET /api/sops/hashes` | 新增 |
| 8 | `frontend/src/api/flow.ts` | 加 `getSopHashes()` | 新增 |
| 9 | `frontend/src/composables/useSopDraft.ts` | 轮询 + 三态处理 + 「保留我的」出口 | 新增 |
| 10 | `Cargo.toml` | 加 `notify` | 依赖 |

**1～4 是修 bug**，不改行为语义，可先单独上线。
**5～9 是功能**，其中第 3 条的「改读内存」必须与第 5 条同时。

## 6. 风险

### 高

**R1：删锁后跨进程覆盖会暴露。**
两个 Lumina 实例同时改同一份 SOP，后写覆盖先写，无防护。
→ 接受。前端「有未保存改动」的弹窗是唯一兜底。

**R2：读路径改内存 + 监听失效 = 行为退化。**
现在 `get_sop` 现扫盘，外部改动立刻可见。改成读内存后若 inotify 漏事件，
用户看到的是旧内容且**自己保存不了**（指纹旧 → 409）。
→ 缓解：保留 `POST /api/sops/reload`；`hashes` 轮询本身也是一次校正机会。

### 中

**R3：`remove` 与监听器打架。**
删目录触发一串事件；用户「删了又重建」时，事件顺序可能导致索引状态错乱。
→ 防抖后按「文件当前是否存在」判断，而不是按事件类型判断。

**R4：`ensure_seeded` 也写盘。**
启动时写 `sop.yaml`，监听器若先起来会收到一堆事件。
→ 用 4.3 的启动顺序强制 seed → load → watch。

**R5：内存里的 `Arc<LoadedSop>` 是快照。**
`get()` 返回 `Arc`，热重载替换后，**已经在跑流程的调用方仍持旧 `Arc`**。
这是对的（不该中途换掉正在执行的流程），但要确认没有地方期望「立刻看到新内容」。

**R6：409 语义变了。**
之前 409 有两种含义（未加锁 / 磁盘被改），删锁后只剩一种（Stale）。
前端有按 409 做分支的地方（`useSopDraft.ts:106`、`RoleSettingsDialog.vue:198`），
要确认它们只依赖「Stale」这一种语义。

### 低

**R7：`notify` 新依赖。**
需要重启 `cargo run` 才生效。网络盘（NFS/SMB）通常不支持 inotify 事件 ——
那种部署下热加载等同于不工作，只能靠 `/reload`。

**R8：`sop_lock` 字段的其它引用。**
删除前需全量搜索确认没有别处用它判断「是否可写」。

## 7. 验收

1. 启动两个实例 → 两个都能写，没有 409。
2. `kill -9` 后重启 → 能写，不需要人工删文件。
3. 外部编辑器改 `sop.yaml` → 8 秒内前端收到提示，内存索引已更新。
4. 外部把 `sop.yaml` 改成坏 YAML → 内存里旧版本**仍可用**，接口报加载错误。
5. 编辑器打开、有未保存改动时外部改文件 → 弹三选一，选「保留我的」能覆盖成功。
6. 两个请求同时 `PUT` 同一份 → 串行完成，无交错内容。
