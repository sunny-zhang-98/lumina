# 插件体系 v2 改造清单

> ⚠️ **历史存档，部分内容已过时。** 下方记录的是 v2 实施时的样子；后来「状态」
> 这一整块功能（`states` / `state.get` / `state.update` / 环境状态注入 /
> `state-probe`）被**整体删除**了，看现状请读
> [`plugin/protocol/plugin-protocol-v2.md`](plugin/protocol/plugin-protocol-v2.md)。

配套规范：[`plugin/protocol/plugin-protocol-v2.md`](plugin/protocol/plugin-protocol-v2.md)

目标：插件接入从 **HTTP 服务 + 系统回调** 改成 **WebSocket 长连接**；
可注册内容从 **工具** 扩展到 **工具 + 状态**；引入 **实例** 概念。

这次改动横跨传输层、协议、DB、Agent 内核、前端、Python 库六块。
下面的编号即建议的实现顺序，箭头表示硬依赖。

```
① 协议与类型 ──► ② WS 端点与握手        ✅
                 │
                 ├──► ③ 连接表与实例注册表 ──┬──► ⑤ Agent 内核（状态注入 / 实例路由）
                 │        ✅                 │        ✅
                 └──► ④ DB 迁移 ─────────────┘
                          ✅
                                              │
                              ⑥ 前端 SDK 与面板 ◄──┘
                                 ├─ ⑥-a JS SDK  ✅
                                 └─ ⑥-b 面板    ✅
                              ⑦ Python 库      ✅
                              ⑧ 文档收尾       ✅
```

## 当前状态（①～⑧ 全部落地）

整条链路**第一次能用**了：插件连上、注册工具与状态、被调用、断开、被顶替；
状态在界面里勾选、每轮取回、注入进 system；工具按会话绑定寻址到具体实例；
面板里能切实例、勾状态、按需现取一次值。

**JS 与 Python 两个 SDK 都已发布**，开发者只写 `run()` / `get()` 回调：

| SDK | 包名 | 版本 | 装法 |
|---|---|---|---|
| JS/TS | `@lumina-harness/plugin` | 0.2.0 | `pnpm add @lumina-harness/plugin` |
| Python | `agent-plugin` | 0.1.0 | `pip install agent-plugin` |

**文档已经和代码对齐**（⑧ 完成）：v2 规范是唯一入口、v1 归档、全仓链接校验通过。

### 还没做的（都不阻塞使用）

- 面板与工具分组弹窗的**浏览器手工验收**（一直没做；`pnpm dev` 代理到 3000）
- 迁移用户已有的真实插件服务到 v2
- 清理：`/tmp/e2e/e2e_panel.py` 是否入库、DB 里那条死的 `camera-studio` 记录、
  多余的 `idx_plugins_plugin_id` 索引

### 怎么验证

```bash
cargo test                                  # 61 项：协议类型、判帧、请求配对、超时、
                                            #   快照、绑定表、状态取值规则、体积截断、
                                            #   工具分组校验与「分组不进身份」
PORT=3100 cargo run &                       # 需要一份可连的 DATABASE_URL
python3 plugin/tests/smoke_ws.py 3100       # 11 组：鉴权 / hello / register /
                                            #   顶替 4409 / bye / 未知方法 / 列表接口
                                            #   （含分组透传到 /api/tools）
cd frontend && pnpm type-check              # 前端类型
```

端到端的台子（起假 LLM 在 9099，agent 在 3100，见 `/tmp/e2e`；台子不进仓库）。
四个脚本都要在 `/tmp/e2e` 里跑 —— `providers.yaml` 是按 **cwd** 找的
（`main.rs`），在项目根目录起会去连真的模型服务：

```bash
python3 /tmp/e2e/e2e_state.py               # 状态注入：勾选 → 注入 → 逐 key 降级
python3 /tmp/e2e/e2e_tool.py                # 工具寻址：绑定实例 → invoke 往返
python3 /tmp/e2e/e2e_panel.py               # 面板背后的两个端点：绑定写入 / 409 /
                                            #   探测寻址 / 离线探测 / null vs []
python3 /tmp/e2e/role_default.py            # 角色默认 vs 会话覆盖（会改第一个角色的
                                            #   state_selection，脚本自己会还原）
cd plugin/js && pnpm build && node test/e2e.mjs   # SDK 全链路 33 项
```

`smoke_ws.py` 与这些 E2E 都是**手工**脚本，不进 CI —— 它们需要跑起来的服务端
和一份 `.env`，`smoke_ws.py` 还会往 `plugins` 表里留下一条 `editor` 记录
（可以用 `DELETE /api/plugins/editor` 清掉）。

⚠️ **`cargo test` 不会重建 `target/debug/agent`**。这是二进制 crate（没有 lib
target），`cargo test` 只编测试用的那一份。改完之后要先 `cargo build`
再重启服务端，否则 E2E 跑的还是旧二进制 —— 表现为「改的地方毫无反应」。

⚠️ **改了前端之后，`cargo build` 可能什么都不做**。前端 dist 是 `RustEmbed`
在**编译期**嵌进 `src/main.rs` 的，而 `vite build` 每次产出的**文件名都带新的
内容哈希**（`index-IffERoaH.js`）：旧文件被删、新文件出现，cargo 的依赖信息里
记的还是旧名字，于是它认为「无事发生」——`Finished in 0.08s`，二进制里还是上一版
界面。**`pnpm build` 之后要 `touch src/main.rs` 再 `cargo build`**，或者直接看
`cargo build` 的耗时判断有没有真的重编。

---

## ① 协议与类型 —— ✅ 已完成

**依赖：无。**

- [x] **新建 `src/plugins/protocol.rs`**，而**不是**改写 `types.rs`
  - 理由：① 只定类型、不接消费者。直接改写 `types.rs` 会让
    `manager.rs` / `client.rs` / `tool.rs` / `main.rs` 立刻编译不过，②③ 落地前
    整个仓库都是红的。**先加新的、再迁消费者、最后删旧的**，构建全程保持绿色。
  - `PROTOCOL_VERSION = "2"`，另有 `DEFAULT_INVOKE_TIMEOUT_MS`(30s) /
    `DEFAULT_STATE_GET_TIMEOUT_MS`(500ms) / 体积上限 / 关闭码 / 方法名常量
  - 命名校验 `is_valid_plugin_id` / `is_valid_instance_id` / `is_valid_local_name`
    —— 复用 `tools::is_valid_namespace` 与 `tools::is_valid_local_name`，
    不引入第二套命名规则
  - 信封 `Incoming { id?, method, params }` + `Success` / `Failure` / `ProtocolError`
  - `HelloParams` / `RegisterParams` / `StateDef` / `StateUpdateParams` /
    `InstanceUpdateParams` / `InvokeParams` / `StateGetParams` /
    `InvokeResult` / `StateGetResult` / `HelloResult` / `RegisterResult`
  - 全部用 **owned** 类型（`String` 而非 `&str`）：下行请求要进 mpsc 队列异步发送，
    必须 `'static`
  - 11 个单元测试（命名约束、信封判别、`state.get` 不含 `session_id` 等）
- [x] `plugin/protocol/schema/v2/messages.json` —— 单文件用 `$defs` 描述全部消息
      （v1 是每个端点一个文件；v2 共享同一个信封，拆开反而不好对照）
- [x] 顺带把 `tools::is_valid_local_name` 改为 `pub`（protocol 需要复用）
- [ ] **`types.rs`（v1）在 ③ 迁完消费者后删除**，届时 `protocol.rs` 成为唯一协议定义
- [ ] v1 的 `schema/` 保留不动，供对照

**过程中发现的一个协议性质**：响应帧不带 `method`，所以 `{id, result}` 的几种形状
在结构上无法区分（`oneOf` 判不出来）。这是 JSON-RPC / LSP 同类协议固有的，
**不改协议** —— schema 顶层因此按「插件请求 / 插件通知 / 系统请求 / 响应」四类判别，
并在 `$defs/Response` 里如实标注响应的校验局限（要按方法严格校验用对应 `$defs`）。
规范第 4 节也补了这一条。

**注意**：`StateDef.key` 的约束与工具局部名一致（`^[a-zA-Z0-9_-]+$`），
完整名拼法与工具相同（`<plugin_id>.<key>`）。不要引入第二套命名规则。

---

## ② WS 端点与握手 —— ✅ 已完成

**依赖：①**

- [x] `Cargo.toml`：`axum = { version = "0.8", features = ["ws"] }`
- [x] `src/main.rs`：`GET /api/plugin-ws` 路由 + `WebSocketUpgrade` handler
  - 握手鉴权：**优先 `Authorization` 头，回退 `?token=`**（浏览器不能设 WS 请求头）
  - 未配置 `PLUGIN_REGISTER_TOKEN` → `503`；不匹配 → `401`
  - 握手日志不含 query 串 —— 令牌在里面，而 `?token=` 是前端唯一的通道
- [x] 删除 `POST /api/plugins/register`、`POST /api/plugins/{id}/unregister`
- [x] `GET /api/plugins` 改成「连接视角」：在线/离线、实例列表（含各自的
      `state_values` 快照）、工具与状态清单；离线插件由 DB 里上次见到的清单兜底
- [x] 新增 `DELETE /api/plugins/{plugin_id}`：清理已离线插件的缓存记录。
      **在线时拒绝** —— 删缓存不该让活着的插件受影响
- [x] 空串处理（`.filter(|s| !s.is_empty())`）保留，空串仍是「未配置」

**顺带**：监听端口改为可用 `PORT` 覆盖（默认仍是 3000）。原本硬编码 3000，
导致调试插件接入时必须停掉正在跑的实例才能起第二份。

**socket 的所有权**：socket 由 `plugin_socket` 里那个 `select!` 循环独占
（拆成 sink/stream 两半，因为两个分支要同时用收发两侧）。`PluginConnection`
**不持有** socket，只持有下行队列的发送端 —— 于是「关闭」「顶替」「超时」都只是
「让那个循环退出」一件事，不需要额外的写任务和 abort 句柄。

**协议上发现的一处**：响应帧不带 `method`，而 `Incoming` 要求 `method` 必填 ——
照原样解析会让**所有**响应帧解析失败。因此新增 `proto::Frame`，按字段的有无判别
三种形状（`Call` / `Response` / `Failure`），顺序不能换（`Failure` 的字段可缺省，
必须排最后，否则会吞掉成功响应）。`plugin-protocol-v2.md` 第 4 节已就此说明，
`Frame` 上有对应测试守着这个顺序。

---

## ③ 连接表与实例注册表 —— ✅ 已完成

**依赖：②。这是整块改动里最核心的部分。**

- [x] `src/plugins/manager.rs` 重写为「**活跃连接表**」
  - 连接表只存一张 `HashMap<(plugin_id, instance_id), Arc<PluginConnection>>`，
    不另建 `plugin_id → [instance_id]` 索引 —— 插件数量是个位数，
    线性扫比维护两份可能不一致的索引便宜
  - 连接表的共享句柄单独抽成 **`ConnectionTable`**：工具实例按 `plugin_id` 查活连接，
    若让它直接持有 `PluginManager`，就会形成
    `manager → registry → tool → manager` 的 `Arc` 环
  - 顶替：新连接占用已存在的 `(plugin_id, instance_id)` → 旧连接收 `4409`
  - 断开清理**幂等且只清理自己**：按 `conn_id` 判断自己是否仍是在册的那条，
    顶替场景下旧连接的退出不会误删新连接
  - 「移除自己」与「是否还有别的实例」在**同一个临界区**内判断 ——
    分两次取锁的话，新实例可能夹在中间连上并注册，然后被这次清理摘掉
  - 删 `restore_from_db`
- [x] `src/plugins/client.rs` **已删除**；换成 `connection.rs` 的
      `request()`（`mpsc` 下行 + `oneshot` 等响应 + `tokio::time::timeout`）；
      `health()` 一并删掉
- [x] `src/plugins/tool.rs`：`HttpPluginTool` → `PluginTool`；去掉 `db: PgPool`
      与 `report_failure`（DB 里已经没有 `status` 了）；`full_name` 拼接与
      `view_html` 逻辑不变
- [x] 并发安全：待决表是 `std::sync::Mutex`（只在同步的插入/取出时持有，
      不跨 `.await`），下行发送走 `mpsc`，多个会话同时调一条连接互不阻塞
- [x] `src/plugins/types.rs`（v1 类型）**已删除**，`protocol.rs` 成为唯一协议定义
- [x] 实例路由的**临时占位**：`ConnectionTable::resolve_one` —— 只有一个在线实例就用它，
      多个则拒绝。⑤ 把它换成「读会话绑定」即可，`PluginTool` 不必改
- [x] `state.update` 推来的值缓存在连接上（`snapshot`），`null` 表示删除；
      列表接口把它发给前端，面板可直接显示

**过程中修掉的一个真 bug**：`register` 原本把**原始清单**存进 manifest，
于是被拒的条目（如 `bad.name`）也进了清单和 DB —— 离线插件会在面板上谎报一个
根本不存在的工具。改为只收真正注册成功的条目。

**风险点**：插件进程假死（TCP 不断但不应答）不会被 WS 断开捕获 ——
靠 `invoke` 的超时兜底。这是可接受的：v1 连这个都没有。

---

## ④ DB 迁移 —— ✅ 已完成

**依赖：①（可与 ②③ 并行）**

- [x] `plugins` 表降级为缓存（`20261002000001_plugins_v2.sql`）
  - 删 `base_url`、`token`、`status`、`last_error`
  - 删 `label` —— 显示名现在是**实例**的属性，类型级别放一个名字没有意义
  - 留 `protocol_version`：记录最后一次按哪个协议版本接入，排查老插件有用
  - 加 `last_seen_at TIMESTAMPTZ`
  - `manifest` 保留，语义变为「上次见到时的清单」，**不再用于重建任何东西**
- [x] `src/repositories/plugin.rs` 去掉重建逻辑；`upsert` 改为
      「注册时写清单」+ `touch_last_seen`「断开时刷活跃时间」
- [x] `sessions.state_selection` / `roles.state_selection`
      （`20261003000001_plugin_state.sql`）
  - 会话级 **NULL = 跟随角色默认**，与空数组 `[]`（明确表示一个都不要）是两回事，
    所以会话列可空且默认值不是 `'[]'`
- [x] **`plugin_bindings` 列：决定不加**。原计划要加，⑤ 落地时推翻了 ——
      它绑的是「会话此刻在跟哪个实例打交道」，而实例的存在就等于「有一条活着的
      WebSocket」，进程一重启绑定就指向一个不存在的东西。持久化它只会得到一份
      需要清理的幻觉。绑定改为只活在内存里（`plugins::binding`）

**注意**：勾选项的 key 是**类型级**的完整名 `<plugin_id>.<state_key>`，与实例
无关 —— 和工具白名单同一套规则：换实例不改变勾选，也不改变生效结果。

---

## ⑤ Agent 内核 —— ✅ 已完成

**依赖：③ ④**

### 状态注入

- [x] 新增 `src/agent/state.rs`：本轮状态的收集与拼装
  ```
  收集勾选（会话覆盖 > 角色默认）
    → 按插件分组（顺序固定）
    → 解析出目标实例（会话绑定，见 plugins::binding）
    → 对实例 state.get(局部名)，超时 500ms
    → 逐 key 取值：实时值 > state.update 快照 > 标「不可用」
    → 体积截断（单值 8KB / 总量 32KB）
    → 拼成 <环境状态> 块
  ```
- [x] `src/models/agent_types.rs`：`AnthropicRequest.system` 从 `Option<String>`
      改成**块数组**（`SystemBlock`）
  - 这是必须的：状态块要作为**独立 block 接在静态 system prompt 之后**，
    才能既隔离指令区又不破坏 prompt caching
- [x] `src/agent/mod.rs`：`StateInjector` 接进 agent loop，每轮 LLM 调用前注入
- [x] **注入发生在 agent loop 内部**（每轮 LLM 调用前），不是每次用户发言前 ——
      因为工具调用本身会改变状态
  - 200ms 节流。正常一轮里两次注入隔着一整次 LLM 往返（秒级），基本不命中；
    它挡的是**没有 LLM 参与的快循环**（模型连续给未知工具名时循环毫秒级空转）
- [x] 状态快照缓存：`state.update` 推来的值存在连接上（`PluginConnection::snapshot`）

**拼装必须逐字节稳定**：分组顺序、组内顺序都排过序，不按用户勾选顺序、也不按
`HashMap` 迭代顺序。后者会让同一组状态每轮拼出不同的字面量，于是「什么都没变」
的两轮之间缓存前缀也不同，白烧 token。

### 实例路由

- [x] 新增 `src/plugins/binding.rs`：会话 → 实例的**运行时**绑定表（`BindingTable`）
  - 只有 1 个实例 → 自动用它
  - 多个实例且未绑定 → **不执行**，返回明确错误给 LLM（「未选择实例」）
- [x] `resolve_tool_uses` 里在角色白名单校验**之后**解析目标实例
- [x] `ConnectionTable::resolve_one` 占位逻辑已换成绑定表

**绑定不入库**（与 ④ 里 `plugin_bindings` 的决定一致）：绑定指向的是「一条活着的
WebSocket」，重启后那个实例已经不存在了，按「只有一个就自动用」重新决定即可。
因此**换实例不产生任何持久化副作用**，规则是类型级的，结果只取决于此刻在线的实例。

### SSE 事件

- [x] `SseEvent` 新增 `plugin_status` —— 插件实例上线/离线/改名，前端面板据此实时反映
  - 状态不可用的信息**不走 SSE**，它是注入内容的一部分（给模型看，不是给用户看）

### 保持不动的部分

- [x] `ToolRender` / `ToolOutcome` / `ToolContext`（`tools/mod.rs:64-95`）**不变**
- [x] `Tool` trait（`:124-145`）签名**不变**
- [x] 工具审批链路（`auto_run` + `pending_notifies` + `/api/chat/approve`）**不变** ——
      v2 只换了工具的**寻址方式**，没换审批模型
- [x] 工具名转换与命名约束（`to_api_name` / `is_valid_namespace`，`:17-29`）**不变**

> 能做到「四不变」是因为 v2 里工具仍是**类型级**的：实例是运行时概念，
> 不进工具命名空间。这个决定直接省掉了 `ToolDef` 和 LLM 工具列表的一堆改动。

---

## ⑥ 前端 SDK 与面板

**依赖：② ③ ⑤**

### ⑥-a JS SDK —— ✅ 已完成

- [x] 建在 `plugin/js/`（与 `plugin/python/` 对称），包名 **`@lumina-harness/plugin`**
  - `definePlugin({ id, tools, states }).connect({ url, token })`
  - 开发者只写 `run(args, ctx)` / `get()` 回调，**完全不碰 WS**
  - SDK 内部负责：建立连接、握手、`register`、id 配对、**自动重连（退避）**、
    响应 `invoke` / `state.get`、节流推送 `state.update`
  - 零运行时依赖；`src/protocol.ts` 是 Rust 侧 `protocol.rs` 的镜像，
    线上帧的形状只有这一处定义
- [x] `instance_id`：自动生成并存 **`sessionStorage`**（键
      `agent-plugin-instance:<pluginId>`，形态 `tab-8f3a1c`）
  - 必须是 `sessionStorage` 不是 `localStorage` —— 前者 per-tab（两个标签页各一个实例），
    后者跨标签页共享（会撞）
- [x] **复制标签页**：随机后缀治不了（`sessionStorage` 会被一并复制），所以解法放在
      **重连逻辑**里 —— 收到 `4409` 就换一个新 `instance_id` 重连并写回
      `sessionStorage`，两个标签页各自分叉成独立实例。对编辑器来说这正是想要的
- [x] `vite` library 模式 + `vite-plugin-dts`（主应用 `vite.config.ts` 现在是应用配置，
      没有 `build.lib`，SDK 包需要自己的一套）；出 ESM + CJS + `.d.ts`
- [x] `pnpm typecheck` / `pnpm build` / **对真服务端的 33 项 E2E**（`test/e2e.mjs`）
- [ ] 发布到 Nexus npm
  - 上传：`npm publish --registry http://localhost:8081/repository/npm/`
    （`~/.npmrc` 里已有该仓库的 authToken）
  - 安装走 `npm-group`，其成员含 hosted 的 `npm`
  - 坑：`~/.npmrc` 里有 `https-proxy=http://127.0.0.1:10809`，
    若 publish 卡住或流量跑到代理，补 `noproxy` 或 `--no-proxy`
    （外加一条约束：**不修改 `~/.npmrc`**，那是全局配置）

**读循环不能 await 处理器。** `invoke` 可以并发到达，派发出去的 Promise 一律不
await、响应由它自己写回。否则一个慢 `run()` 会堵住整条连接，后面的 `state.get`
必然撞上 500ms 超时 —— 表现为「插件好好的，但状态全是不可用」。

### ⑥-b 面板 —— ✅ 已完成

后端两个新端点：

- [x] `PUT /api/sessions/:id/plugin-bindings` —— 写会话 → 实例的绑定
  - **离线实例返回 409，不静默接受**。`resolve` 的规则 3 是「恰好一个实例在线就
    自动用它」**并且会覆盖失效的绑定**，所以接受一个指向离线实例的绑定不会让
    绑定大声失败，而是服务端**静默改用另一个实例**：面板显示 `tab-1`、下一轮实际
    操作 `tab-2`。409 才能保住「表里每条绑定都指向活实例」这个不变量
  - 清绑定（`instance_id` 缺省）对**任何** `plugin_id` 都放行，**包括已离线的** ——
    否则插件一下线，用户就再也没法把指向它的绑定解开
  - 会话不存在 → 404（旧的 `state-selection` 是 UPDATE 0 行也返回 200，新端点
    不继承这个毛病）
- [x] `POST /api/plugins/:id/state-probe` —— 「现在取一次」
  - **不需要会话**：面板可能正在显示用户刚在下拉框里选中、还没保存的实例，
    所以按 `(plugin_id, instance_id)` 直接查连接表，不走绑定表
  - 超时沿用 `DEFAULT_STATE_GET_TIMEOUT_MS`（500ms）：探测若比注入宽松，
    面板就会谎报「模型能看见」
  - 实例离线 → **200 + `ok:false`**（查看陈旧面板时的正常情况），返回原始 JSON
- [x] `plugins::probe::resolve_keys` —— 取值规则**只定义一次**，注入与探测共用。
  两边各写一套的话迟早分叉，而分叉的表现是「面板说 42、模型看到的是旧值」，
  这种 bug 没有任何症状，只会让人开始不信任面板

前端：

- [x] `PluginModal.vue` 重写：实例下拉（含「自动（由系统决定）」）、状态逐条勾选
      （勾选框挨着该状态的实时值）、「现在取一次」、来源标注（实时 / 快照 /
      插件推送 / 已截断 / 未取到）
- [x] **`null` 与 `[]` 在界面上必须可分辨**：`null` = 跟随角色默认，`[]` = 明确一个
      都不要。勾选框**只产生数组**，`null` 只能由「恢复跟随角色默认」按钮产生 ——
      从「跟随默认」取消一个勾选得到的是「默认减去这一个」，而不是 `null`
      （后者会把那个取消动作吃掉）
- [x] 无会话时**只读**：实例与勾选按角色默认显示成「本来会注入什么」，
      写操作禁用（绑定表的键就是会话 id，空 id 写不进去）；但「现在取一次」
      照常可用，它是读操作
- [x] 无法识别的勾选**可见可删**：后端遇到指向已卸载状态的勾选只会跳过，
      于是它会永远留在 `state_selection` 里。看不见的话，用户会被一个不存在的
      勾选卡住 —— 明明取消了所有看得见的，注入块里却还有东西
- [x] `RolePanel.vue` + 新的 `StatePickerModal.vue`：角色默认勾选。状态的比较
      **必须与顺序无关**（不能照抄 `toolsChanged` 的按下标比较，否则「加一个再删
      一个」会被报成没改）
- [x] `api/chat.ts`：`plugin_status` 事件、`SessionDetail` 的两个新字段、
      `setStateSelection` / `setPluginBinding` / `probeStates`
  - ⚠️ `plugin_status` **必须在 `streamChat` 和 `resumeChat` 里各注册一次** ——
    这两个函数各有一份重复的 `handle(...)` 列表，只改一处会导致「第一轮有、
    恢复时没有」
- [x] 未绑定实例的提示（工具调用会返回「未选择实例」，面板上就是那个下拉）

**`plugin_status` 不能当作刷新机制。** 它只在 `/api/chat/stream` 的流里转发
（`SseEvent::PluginStatus`），没有对话在流式传输时它等于不存在。面板开着时的
**3 秒轮询**才是真正的刷新机制，SSE 事件只是让它更跟手（且要防抖：插件上下线会
成串到达，先 offline 再 online）。

**不要复用 `PluginSandbox` 来跑 SDK。** 沙箱的 CSP 是 `connect-src 'none'`，
**里面连不了 WebSocket**；而且 SDK 是可信的自家代码，放进给不可信 HTML 用的隔离层
没有意义。沙箱只用于渲染 `view_html` / `render.html`。

---

## ⑦ Python 库（`agent-plugin`）—— ✅ 已完成

**依赖：①**

- [x] `plugin/python/agent_plugin.py` 重写为 **WS 客户端**
  - 依赖 `websockets>=12`。Python 标准库**没有** WebSocket 客户端
    （只有 `http.client`），手写帧编解码约 200 行；而既然定为发布包，
    「零依赖单文件」不再是约束，直接用 `websockets`
  - **保留单模块结构**（仍是一个 `agent_plugin.py`），外面套包 ——
    导入名不变（`from agent_plugin import …`），"想直接复制"的人也依然能复制。
    wheel 里就一个 `agent_plugin.py`，已验证
  - `websockets` 13/14 之间把 `extra_headers` 改名成 `additional_headers`，
    所以是**问签名**决定的，不是钉版本（`_header_kwarg()`）。
    两条分支都真跑过：venv 里 `websockets==12.0` 走 `extra_headers`，
    系统里 15.0.1 / 17.1 走 `additional_headers`
- [x] 装饰器
  ```python
  @plugin.tool("echo", description="…", parameters={...})
  def echo(input, ctx): ...

  @plugin.state("uptime", description="…", schema={...})
  def uptime(): ...
  ```
  **偏离原计划一处**：计划里写的是 `@plugin.tool("echo", schema={...})`，
  实际用的是 `parameters=`。理由是**跟协议字段名对齐** —— 协议正文、JSON Schema、
  JS SDK 都叫 `parameters`（只有状态才叫 `schema`）。SDK 另起一个名字只会多出
  第三套词汇
- [x] `pyproject.toml`（构建后端 `hatchling`）
  - 包名 **`agent-plugin`**，版本 `0.1.0`，`requires-python = ">=3.9"`
  - 用 `only-include = ["agent_plugin.py"]` 保住单模块形状
- [x] 发布到 PyPI —— `twine upload dist/*` 成功
- [x] 本地开发用 `pip install -e .`
- [x] `plugin/python/examples/plugin-echo/` 改写成 v2 示例（echo + reverse + uptime）
- [x] **新增** `plugin/tests/e2e_py_sdk.py` —— `plugin/js/test/e2e.mjs` 的对等物，
  断言同一批行为，免得两个 SDK 悄悄长歪

### ⑦ 的验证（都真跑过，不是「应该能行」）

```sh
python3 plugin/tests/e2e_py_sdk.py 3100      # 30 项断言
```

对手写 WS 的 `smoke_ws.py` 之外，这一份走的是 **SDK 自己的代码路径**：
握手 → 注册 → 真的跑一轮对话（工具调用 + 状态注入进 system 块）→ 被顶替后换
`instance_id` 重连 → 令牌错误报错 → `bye` 干净退出。全绿。

**发布产物本身也验过**，不只是上传成功：干净 venv 里 `pip install agent-plugin`
（从 `pypi-group` 解析到 wheel + `websockets>=12`），然后用**装出来的那份**再跑一遍
同一个 e2e —— 全绿。这正是 npm 那边学到的教训：上传输出不算数，装一次才算。

> 顺带修了 §8.4 的文档漂移：那段示例写的是 `<环境状态>` 里每行 `[editor.cursor] 光标位置`，
> 而实际拼出来是**按插件分组**、每行 `- 中文名（key）: 值 —— 描述`。e2e 打出来的
> 真实状态块是证据。

---

## ⑧ 文档收尾

**依赖：实现落地后**

- [x] `plugin-protocol-v2.md` 第 11 节写着「绑定持久化在会话上（`sessions` 表加一列
      JSONB）」—— **与代码相反**（`binding.rs` 与迁移文件都明确说绑定不落库）。
      这份文档是别人照着实现的依据，留一句错的会把人带沟里。顺手也改了第 8.5 节的
      「按勾选顺序保留」（实际是按排序后的顺序，否则同样的状态每轮会拼出不同结构，
      白烧缓存）
- [x] `README.md`：API 表删掉两个插件端点（`POST /api/plugins/register`、
      `POST /api/plugins/:id/unregister`）、加上 `GET /api/plugin-ws` 与
      `DELETE /api/plugins/{plugin_id}`；`PLUGIN_REGISTER_TOKEN` 的注释、
      目录树（原来还写着**已删除的** `client.rs`）、「外部插件」章节、
      文档表全部重写
- [x] `DESIGN.md`：那节原本论证「插件自带 HTTP 服务」，改写成 v2 的长连接形态，
      并补上「方向反过来」的三个实质差别（不再要求可被访问 / 双 token 变单 token /
      失联立刻知道）。代码示例从 `HttpPluginTool` 换成 `PluginTool`
- [x] `plugin/README.md`：总览改成 v2 入口
- [x] **删掉「单文件、零依赖，直接复制进你的项目」的表述** ——
      两个 SDK 都已改为发布包，这句过时了。出现在
      `plugin/README.md`、`plugin/protocol/plugin-protocol-v2.md` 第 0 节、
      `plugin/protocol/plugin-quickstart.md`
- [x] `plugin/protocol/plugin-quickstart.md`：出 v2 版本（改用 JS SDK，
      Python 版删除 —— 它整篇建立在 v1 的 HTTP 服务上）
- [x] `plugin-protocol-v2.md` 去掉顶部「草案」标记，补上「已实现，是当前唯一有效
      的协议」；顺手把 `schema/v2/（待补）` 改对（文件早就在了）与 §0 的
      `pip install agent-plugin` 删掉（见下）
- [x] v1 规范归档（`plugin-protocol.md` → `plugin-protocol-v1.md`，
      `schema/*.json` → `schema/v1/*.json`，全仓引用一并改）
- [x] 机器可读定义补 `group`：`schema/v2/messages.json` 的 `PluginToolDef`
      原来漏了这个字段，和规范正文对不上

### ⑧ 当时的一处**偏离**（⑦ 落地后已消解）

**做 ⑧ 时没有写 `pip install agent-plugin`。** 那时 ⑦ 没开工、包也没发布，
写了就是在文档里描述一个不存在的东西。Python 那节当时明确写着「SDK 尚未迁移到 v2」，
并让读者照规范手写 WS 客户端。

**⑦ 完成后这段已经翻过来了** —— `plugin/README.md`、`plugin-protocol-v2.md` 的第 0 节
与头部说明、`plugin-quickstart.md`、根 `README.md` 现在都直接给
`pip install agent-plugin` 与 Python 示例。**文档里不该存在「尚未发布」的措辞了。**

### ⑧ 顺带发现、但**故意没动**的

- `migrations/20261001000001_add_plugins.sql` 第 2 行的注释还写着
  「插件通过 `POST /api/plugins/register` 主动报备自己」。**没改** ——
  `src/db.rs:16` 用的是 `sqlx::migrate!()`，sqlx 会校验**已应用迁移的 checksum**，
  改一个字（哪怕只是注释）都会让服务端启动时报
  「migration was previously applied but has been modified」。
  要修就单开一条新迁移，或者接受它作为历史记录。

---

## 附：这次改动顺手消掉的债

| 债 | v1 现状 | v2 |
|---|---|---|
| 双 token | 注册 token + 回调 token | 单 token |
| 失联检测 | 无（协议明确写「不做主动健康轮询」） | 断开即知 |
| 死代码 | `PluginEndpoint::health()` 写了没人调 | 删除 |
| 启动耦合 | `restore_from_db` 依赖 DB 里的 manifest | 删除，改为插件重连恢复 |
| 可达性 | 插件必须能被系统访问 | 插件只要能连出 |
| `status` 语义 | 「上次调用是否失败」的滞后信号 | 真正的在线/离线 |
