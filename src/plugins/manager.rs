//! 活跃连接表 + 实例注册表。
//!
//! v1 的 `PluginManager` 是「把 HTTP 注册请求写进 DB、再按 DB 重建工具」。v2 里
//! 它的职责完全变了：
//!
//! * **活跃连接表**：谁现在连着、是哪个插件的哪个实例 —— 这是运行时事实，不进 DB
//! * **工具注册/摘除**：跟着连接的生死走（最后一个实例断开 → 摘掉该插件的全部工具）
//!
//! 「插件在线」在 v2 里就等于「有一条活着的 WebSocket」，不再有 v1 那种滞后的
//! `status` 字段（「上次调用失败了」）。因此 `restore_from_db` 被删掉了 ——
//! 没有可恢复的东西，插件重连即恢复。

use crate::plugins::binding::BindingTable;
use crate::plugins::connection::{Outgoing, PluginConnection};
use crate::plugins::protocol::{
    self, is_valid_group, is_valid_instance_id, is_valid_local_name, is_valid_plugin_id,
    HelloParams, PluginToolDef, ProtocolErrorCode, RegisterParams, RegisterResult, RejectedItem,
    StateDef,
};
use crate::plugins::tool::PluginTool;
use crate::repositories::plugin::PluginRepository;
use crate::tools::{Tool, ToolRegistry};
use sea_orm::DatabaseConnection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tokio::sync::{broadcast, mpsc};

/// 插件上下线事件。前端面板要实时反映「谁在线」，所以这是个广播源，由 ⑤ 接到 SSE。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginStatusEvent {
    Online {
        plugin_id: String,
        instance_id: String,
        label: String,
    },
    Offline {
        plugin_id: String,
        instance_id: String,
    },
    /// `instance.update`：实例还在，只是显示名变了（如文件名 a.ts → b.ts）
    Renamed {
        plugin_id: String,
        instance_id: String,
        label: String,
    },
}

/// 一个插件**类型**的清单。类型级：同一 `plugin_id` 的所有实例共用同一份声明，
/// 工具与状态都**不按实例展开**。
///
/// 这也是 v2 能保持 `ToolDef` / LLM 工具列表完全不变的原因 —— 实例是运行时概念，
/// 不进工具命名空间。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PluginManifest {
    #[serde(default)]
    pub tools: Vec<PluginToolDef>,
    #[serde(default)]
    pub states: Vec<StateDef>,
}

impl PluginManifest {
    /// 落库用的 JSON 形式
    pub fn to_json(&self) -> serde_json::Value {
        json!({ "tools": self.tools, "states": self.states })
    }
}

/// 连接表的共享句柄。
///
/// 单独抽出来是为了让工具实例只依赖「一张能查的表」，而**不必**持有整个
/// [`PluginManager`] —— 后者通过 `registry` 反向持有工具，直接互相引用会形成
/// `Arc` 环，永远释放不掉。
#[derive(Clone, Default)]
pub struct ConnectionTable {
    /// `(plugin_id, instance_id)` → 连接。
    ///
    /// 只用这一张表、不另建 `plugin_id → [instance_id]` 索引：插件数量是个位数，
    /// 线性扫一遍比维护两份可能不一致的索引便宜得多。
    connections: Arc<RwLock<HashMap<(String, String), Arc<PluginConnection>>>>,
}

impl ConnectionTable {
    /// 某插件类型下**在线**的实例。
    pub fn instances_of(&self, plugin_id: &str) -> Vec<Arc<PluginConnection>> {
        self.connections
            .read()
            .unwrap()
            .iter()
            .filter(|((pid, _), _)| pid == plugin_id)
            .map(|(_, c)| c.clone())
            .collect()
    }

    /// 取指定实例的连接。会话绑定实例后用这个拿它。
    pub fn get(&self, plugin_id: &str, instance_id: &str) -> Option<Arc<PluginConnection>> {
        self.connections
            .read()
            .unwrap()
            .get(&(plugin_id.to_string(), instance_id.to_string()))
            .cloned()
    }

    /// 所有在线连接，按 `(plugin_id, instance_id)` 排序，供列表接口用。
    pub fn all(&self) -> Vec<Arc<PluginConnection>> {
        let map = self.connections.read().unwrap();
        let mut all: Vec<_> = map.values().cloned().collect();
        all.sort_by_key(|c| (c.plugin_id().to_string(), c.instance_id().to_string()));
        all
    }

    pub fn is_online(&self, plugin_id: &str) -> bool {
        self.connections
            .read()
            .unwrap()
            .keys()
            .any(|(pid, _)| pid == plugin_id)
    }
}

/// 仅供测试：往表里塞一条假连接。
///
/// 生产代码里写这张表的只有 [`PluginManager::attach`] 一处（同模块，直接访字段）。
/// [`super::binding`] 的测试要的是「表里有这么几条连接」，不值得为此把真 socket 拉起来。
#[cfg(test)]
impl ConnectionTable {
    pub fn insert_for_test(&self, conn: Arc<PluginConnection>) {
        self.connections.write().unwrap().insert(
            (conn.plugin_id().to_string(), conn.instance_id().to_string()),
            conn,
        );
    }
}

/// `hello` 通过后的结果，交回给 WS 事件循环。
pub struct Attached {
    pub connection: Arc<PluginConnection>,
}

#[derive(Clone)]
pub struct PluginManager {
    /// 与 AppState 里的 registry 共享同一份内部状态
    registry: ToolRegistry,
    sea_db: DatabaseConnection,
    table: ConnectionTable,
    /// 会话 → 实例的运行时绑定。与连接表一样只活在内存里，理由见 [`super::binding`]。
    bindings: BindingTable,
    /// `plugin_id` → 该类型最后一次注册的清单。插件全部离线后**保留**，
    /// 供面板展示「它上次提供了什么」（与 DB 里 manifest 的语义一致）。
    manifests: Arc<RwLock<HashMap<String, PluginManifest>>>,
    next_conn_id: Arc<AtomicU64>,
    status_tx: broadcast::Sender<PluginStatusEvent>,
}

impl PluginManager {
    pub fn new(registry: ToolRegistry, sea_db: DatabaseConnection) -> Self {
        // 容量只是环形缓冲的下限，不是订阅者数量上限；没有订阅者时 send 返回 Err，
        // 这里刻意忽略。
        let (status_tx, _) = broadcast::channel(64);
        Self {
            registry,
            sea_db,
            table: ConnectionTable::default(),
            bindings: BindingTable::default(),
            manifests: Arc::new(RwLock::new(HashMap::new())),
            next_conn_id: Arc::new(AtomicU64::new(1)),
            status_tx,
        }
    }

    /// 连接表句柄。工具实例、状态收集都用它按 `plugin_id` 找活连接。
    pub fn table(&self) -> ConnectionTable {
        self.table.clone()
    }

    /// 绑定表句柄。工具实例与状态收集都用它问「本会话该操作哪个实例」。
    pub fn bindings(&self) -> BindingTable {
        self.bindings.clone()
    }

    /// 订阅插件上下线事件（前端 SSE 用）。没有订阅者时事件直接丢掉，不积压。
    pub fn subscribe_status(&self) -> broadcast::Receiver<PluginStatusEvent> {
        self.status_tx.subscribe()
    }

    fn publish(&self, event: PluginStatusEvent) {
        // 返回 Err 仅表示「当前没有订阅者」，不是错误
        let _ = self.status_tx.send(event);
    }

    // ── 连接生命周期 ──────────────────────────────────────────────────────

    /// `hello` 的处理：校验身份、登记连接，必要时顶替同名旧连接。
    ///
    /// 校验放在这里而不是 WS handler 里，是为了让「什么算合法身份」只有一处定义。
    /// 错误带着协议错误码一起返回，好让插件知道自己是哪条规则没过，而不是只看到
    /// 一句「连不上」。
    pub fn attach(
        &self,
        hello: &HelloParams,
        outbound: mpsc::Sender<Outgoing>,
    ) -> Result<Attached, (ProtocolErrorCode, String)> {
        if hello.protocol_version != protocol::PROTOCOL_VERSION {
            return Err((
                ProtocolErrorCode::ProtocolVersionMismatch,
                format!(
                    "协议版本不兼容：本系统支持 `{}`，插件声明 `{}`",
                    protocol::PROTOCOL_VERSION,
                    hello.protocol_version
                ),
            ));
        }
        if !is_valid_plugin_id(&hello.plugin_id) {
            return Err((
                ProtocolErrorCode::InvalidPluginId,
                format!(
                    "plugin_id `{}` 非法：须匹配 ^[a-z0-9][a-z0-9-]*$（禁 `.` 禁 `_`）",
                    hello.plugin_id
                ),
            ));
        }
        if !is_valid_instance_id(&hello.instance_id) {
            return Err((
                ProtocolErrorCode::InvalidInstanceId,
                format!(
                    "instance_id `{}` 非法：须匹配 ^[a-zA-Z0-9_-]{{1,64}}$",
                    hello.instance_id
                ),
            ));
        }

        let conn_id = self.next_conn_id.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(PluginConnection::new(
            conn_id,
            hello.plugin_id.clone(),
            hello.instance_id.clone(),
            hello.label.clone(),
            hello.version.clone(),
            outbound,
        ));

        let key = (hello.plugin_id.clone(), hello.instance_id.clone());
        let previous = self
            .table
            .connections
            .write()
            .unwrap()
            .insert(key, conn.clone());

        // 顶替：让旧连接自己发关闭帧并退出。它的收尾逻辑会发现注册表里已经不是它，
        // 从而什么都不做（见 `detach`）。
        let replaced = previous.is_some();
        if let Some(old) = previous {
            old.shutdown(protocol::close_code::REPLACED, "被同身份的新连接顶替");
        }

        println!(
            "＋ 插件 `{}` 实例 `{}`{} 已连接{}",
            hello.plugin_id,
            hello.instance_id,
            if hello.label.is_empty() {
                String::new()
            } else {
                format!("（{}）", hello.label)
            },
            if replaced {
                "，顶替了旧连接"
            } else {
                ""
            }
        );
        self.publish(PluginStatusEvent::Online {
            plugin_id: hello.plugin_id.clone(),
            instance_id: hello.instance_id.clone(),
            label: hello.label.clone(),
        });

        Ok(Attached { connection: conn })
    }

    /// 连接退出时的清理。幂等，且**只清理自己**：
    /// 若这条连接已被顶替，表里的 `conn_id` 已经变了，这里直接返回。
    pub async fn detach(&self, conn: &Arc<PluginConnection>) {
        let key = (conn.plugin_id().to_string(), conn.instance_id().to_string());
        let plugin_id = conn.plugin_id().to_string();

        // 「移除自己」与「是否还有别的实例」必须在**同一个临界区**里判断：
        // 分成两次取锁的话，新实例可能刚好夹在中间连上并注册工具，
        // 然后被我们这次清理摘掉。
        //
        // 这里在持有连接表写锁的情况下调用 `registry.unregister_namespace`（两者
        // 都是同步操作，不会跨 `.await` 持锁）。锁序固定为「连接表 → 注册表」，
        // 全项目没有反向取锁的地方。
        let (offline, removed_tools) = {
            let mut map = self.table.connections.write().unwrap();
            if map.get(&key).map(|c| c.conn_id()) != Some(conn.conn_id()) {
                // 已被新连接顶替（或被清理过一次），这条连接的退出与插件无关
                return;
            }
            map.remove(&key);
            let offline = !map.keys().any(|(pid, _)| pid == &plugin_id);
            let removed = if offline {
                // 工具是类型级的：只有最后一个实例走了才摘，
                // 否则一个实例断开会让另一个在线实例的工具凭空消失
                self.registry.unregister_plugin(&plugin_id)
            } else {
                0
            };
            (offline, removed)
        };

        conn.on_closed();

        if offline {
            // DB 只是缓存，失败不影响内存里的真相，因此只记日志
            if let Err(e) = PluginRepository::touch_last_seen(&self.sea_db, &plugin_id).await {
                eprintln!("⚠️ 更新插件 `{plugin_id}` 活跃时间失败: {e}");
            }
            println!("－ 插件 `{plugin_id}` 已全部离线，移除 {removed_tools} 个工具");
        } else {
            println!(
                "－ 插件 `{plugin_id}` 实例 `{}` 已断开（该插件仍有实例在线）",
                conn.instance_id()
            );
        }

        self.publish(PluginStatusEvent::Offline {
            plugin_id,
            instance_id: conn.instance_id().to_string(),
        });
    }

    /// `register` 的处理：按清单重建该插件类型的工具。
    ///
    /// **幂等且是类型级的**：任何一个实例报备的清单都会成为整个类型的清单，
    /// 因此先摘掉该命名空间下的全部旧工具再重建 —— 插件删掉的工具也会随之消失。
    /// 同一类型的多个实例若上报不同清单，以最后报备的为准（正常实现里它们一致）。
    pub async fn register(
        &self,
        conn: &Arc<PluginConnection>,
        params: RegisterParams,
    ) -> Result<RegisterResult, String> {
        let plugin_id = conn.plugin_id().to_string();

        let mut registered = Vec::new();
        let mut rejected = Vec::new();
        // 只收**真正被接受**的条目。清单是「这个插件提供了什么」的答案，
        // 把被拒的条目也记进去，面板和 DB 缓存就会谎报一个不存在的工具。
        let mut tools = Vec::new();
        let mut states = Vec::new();

        // 先摘旧的，再按新清单重建。按**提供者**摘，不按名字前缀 ——
        // 前缀只对「一个插件一个命名空间」成立，而这里恰恰不是。
        self.registry.unregister_plugin(&plugin_id);

        for tool in params.tools {
            let full_name = format!("{}.{}", tool.namespace_or(&plugin_id), tool.name);
            eprintln!(
                "🔍 [诊断] register {full_name}: approval={:?} timeout={:?}",
                tool.approval, tool.invoke_timeout_ms
            );
            if !is_valid_local_name(&tool.name) {
                rejected.push(RejectedItem {
                    name: full_name,
                    reason: "工具名非法：须匹配 ^[a-zA-Z0-9_-]+$（禁 `.`）".to_string(),
                });
                continue;
            }
            // 分组非法就**整条拒绝**，而不是丢掉 group 照收工具。丢掉的话，插件作者
            // 会以为声明生效了，面板却显示成另一组 —— 「声明与呈现不一致」是最难查的
            // 一类问题。这里报错他当场就能改，和上面状态 key 的处理保持一致。
            if !is_valid_group(&tool.group) {
                rejected.push(RejectedItem {
                    name: full_name,
                    reason: "分组非法：按 `.` 分段后每段不能为空、不能含控制字符、总长不超过 64"
                        .to_string(),
                });
                continue;
            }
            let instance = PluginTool::new(
                plugin_id.clone(),
                tool.clone(),
                self.table(),
                self.bindings(),
            );
            eprintln!(
                "🔍 [诊断] 构造 {full_name}: approval={:?}",
                instance.approval_mode()
            );
            match self.registry.register(Arc::new(instance)) {
                Ok(()) => {
                    registered.push(full_name);
                    tools.push(tool);
                }
                Err(e) => rejected.push(RejectedItem {
                    name: full_name,
                    reason: e.to_string(),
                }),
            }
        }

        for state in params.states {
            if !is_valid_local_name(&state.key) {
                rejected.push(RejectedItem {
                    name: format!("{plugin_id}.{}", state.key),
                    reason: "状态 key 非法：须匹配 ^[a-zA-Z0-9_-]+$（禁 `.`）".to_string(),
                });
                continue;
            }
            // 状态也要进 `registered`：协议里它是「工具与状态混在一起的完整名」，
            // 插件作者靠它确认自己声明的东西被收下了。只回工具的话，一个状态
            // 声明得好好的插件从应答里看不出任何迹象 —— 而这正是
            // 「状态为什么没生效」最容易卡住的地方。
            registered.push(format!("{plugin_id}.{}", state.key));
            states.push(state);
        }

        let (tool_count, state_count) = (tools.len(), states.len());
        let manifest = PluginManifest { tools, states };
        self.manifests
            .write()
            .unwrap()
            .insert(plugin_id.clone(), manifest.clone());

        // 落库失败不影响这次注册：连接是真相，DB 只是缓存
        if let Err(e) = PluginRepository::upsert(
            &self.sea_db,
            &plugin_id,
            conn.version(),
            protocol::PROTOCOL_VERSION,
            &manifest.to_json(),
        )
        .await
        {
            eprintln!("⚠️ 保存插件 `{plugin_id}` 清单失败: {e}");
        }

        println!(
            "↻ 插件 `{}` 注册：{} 个工具、{} 个状态",
            plugin_id, tool_count, state_count
        );
        for r in &rejected {
            eprintln!("  ✗ `{}` 被拒绝: {}", r.name, r.reason);
        }

        Ok(RegisterResult {
            ok: true,
            registered,
            rejected,
        })
    }

    /// `instance.update`：只改显示名。
    pub fn rename(&self, conn: &Arc<PluginConnection>, label: String) {
        conn.set_label(label.clone());
        self.publish(PluginStatusEvent::Renamed {
            plugin_id: conn.plugin_id().to_string(),
            instance_id: conn.instance_id().to_string(),
            label,
        });
    }

    // ── 查询 ──────────────────────────────────────────────────────────────

    /// 该插件类型的清单（离线插件也返回：面板要显示它上次提供了什么）。
    pub fn manifest(&self, plugin_id: &str) -> Option<PluginManifest> {
        self.manifests.read().unwrap().get(plugin_id).cloned()
    }

    /// 清理一个已离线插件的缓存记录。在线时拒绝 —— 那会把一个活着的东西的清单删掉。
    pub async fn forget(&self, plugin_id: &str) -> Result<bool, String> {
        if self.table.is_online(plugin_id) {
            return Err(format!("插件 `{plugin_id}` 仍有实例在线，不能清理记录"));
        }
        self.manifests.write().unwrap().remove(plugin_id);
        PluginRepository::delete(&self.sea_db, plugin_id)
            .await
            .map_err(|e| format!("db: {e}"))
    }
}
