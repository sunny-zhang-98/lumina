//! 会话 → 实例的**运行时**绑定。
//!
//! 一个插件类型可以有多个实例（两个编辑器标签页、两路视频流）。而工具与状态都是
//! **类型级**的 —— 角色白名单里写的是 `editor.apply_patch`，用户勾选的状态是
//! `editor.cursor`，都不带实例。所以「这次调用到底发给哪一个实例」只能等到调用的
//! 那一刻再决定。这就是这张表存在的全部理由。
//!
//! # 为什么不落库
//!
//! 实例本身就是「一条活着的 WebSocket」。进程重启后这个事实自动消失，把绑定落库
//! 只会留下一份指向已消失实例的记录，还得额外写清理逻辑。不落库的代价是重启后要
//! 重新决定一次 —— 而下面的规则让这件事通常是自动的。
//!
//! 反过来说，绑定**不能**在实例断开时就清掉：前端 SDK 把 `instance_id` 存在
//! `sessionStorage` 里，同一个标签页重连会带同一个 id。留着绑定，重连即恢复。
//! 一个指向已离线实例的绑定由 [`BindingTable::resolve`] 按「实例在不在线」判掉。
//!
//! # 规则与实例无关
//!
//! 工具授不授权、状态勾不勾得上，判的都是**类型级**的名字（`<plugin_id>.<名字>`），
//! 与绑定了哪个实例无关。所以切换实例不会让任何东西从「允许」变成「不允许」，
//! 也不会让勾选失效 —— 它只是把同一个调用交给另一个实例去做。

use crate::plugins::connection::PluginConnection;
use crate::plugins::manager::ConnectionTable;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// `session_id` → `plugin_id` → `instance_id`。
///
/// 键用 `String` 而不是 `Uuid`：调用方（[`crate::tools::ToolContext`]）手里拿到的
/// 就是字符串，而且它可能是空的（没有会话上下文直接执行工具）。转 `Uuid` 只会多出
/// 一条永远不该发生的错误路径。
///
/// 只在会话真正用到某个插件时才会有条目，且每条只有几十字节。没有做容量上限 ——
/// 会有条目数上限的是「同时存在的会话数」，那是别处的问题。
#[derive(Clone, Default)]
pub struct BindingTable {
    bindings: Arc<RwLock<HashMap<String, HashMap<String, String>>>>,
}

impl BindingTable {
    /// 本会话在该插件上绑定的实例。没有绑定（或从没绑过）时为 `None`。
    pub fn get(&self, session_id: &str, plugin_id: &str) -> Option<String> {
        if session_id.is_empty() {
            return None;
        }
        self.bindings
            .read()
            .unwrap()
            .get(session_id)
            .and_then(|m| m.get(plugin_id))
            .cloned()
    }

    /// 本会话的全部绑定，供接口/面板显示「这个会话现在在操作哪些实例」。
    pub fn bindings_of(&self, session_id: &str) -> HashMap<String, String> {
        self.bindings
            .read()
            .unwrap()
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }

    /// 写入绑定。空 `session_id` 直接忽略 —— 那是「没有会话上下文」，
    /// 不是「绑定到空会话」。
    pub fn set(&self, session_id: &str, plugin_id: &str, instance_id: &str) {
        if session_id.is_empty() {
            return;
        }
        self.bindings
            .write()
            .unwrap()
            .entry(session_id.to_string())
            .or_default()
            .insert(plugin_id.to_string(), instance_id.to_string());
    }

    /// 清掉本会话在该插件上的绑定，交回 [`Self::resolve`] 自动决定。
    ///
    /// 这是面板上「自动（由系统决定）」那一项要写的东西。它和 [`Self::set`] 的区别
    /// 不是「删一行」那么表面 —— 语义上它是**放弃选择**：只有一个实例在线时
    /// `resolve` 照样会用那一个，所以「清了绑定」不等于「这个插件不能用了」。
    ///
    /// 返回是否真的删掉了一条（调用方用它区分「刚才有绑定」和「本来就没有」）。
    /// 空 `session_id` 返回 `false`，与 [`Self::set`] / [`Self::get`] 一致。
    pub fn clear(&self, session_id: &str, plugin_id: &str) -> bool {
        if session_id.is_empty() {
            return false;
        }
        let mut map = self.bindings.write().unwrap();
        let Some(plugin_map) = map.get_mut(session_id) else {
            return false;
        };
        let removed = plugin_map.remove(plugin_id).is_some();
        // 内层空了就把会话条目一并删掉。留着空壳的话 `bindings_of` 返回的仍是 `{}`，
        // 看行为没差别，但会话一个个建、绑定一次次清，表里会稳定堆积空壳 ——
        // 这是那种永远不会报错、只会慢慢长大的泄漏。
        if plugin_map.is_empty() {
            map.remove(session_id);
        }
        removed
    }

    /// 会话被删除时调用。不调也只是留下一点死数据，不影响正确性。
    pub fn forget_session(&self, session_id: &str) {
        self.bindings.write().unwrap().remove(session_id);
    }

    /// 解析出本会话此刻该操作的那个实例。
    ///
    /// 这是[实例路由](super)的唯一入口，工具调用与状态收集都走它。规则的顺序是
    /// **先信绑定、再退化为自动**，因为绑定是用户明确选过的：
    ///
    /// 1. 绑定的实例在线 → 用它。常态路径。
    /// 2. 一个实例都没有 → 插件离线，没得选，报错。
    /// 3. 只有一个在线实例 → 自动绑上它。这覆盖了「插件只跑一个实例」和
    ///    「原来那个关了、只剩这一个」两种情况，用户不必先去面板点一次。
    /// 4. 多个在线实例且没有可用绑定 → 只能让用户选，报错说明有哪些可选。
    ///
    /// 注意第 3 步会**覆盖**一个指向已离线实例的旧绑定。这是有意的：留着它只会让
    /// 插件一直不可用，而「只剩一个实例在线」时用户想要的显然是那个。
    pub fn resolve(
        &self,
        session_id: &str,
        plugin_id: &str,
        table: &ConnectionTable,
    ) -> Result<Arc<PluginConnection>, String> {
        let bound = self.get(session_id, plugin_id);

        // 1. 绑定的那个还在线 —— 直接用
        if let Some(ref instance_id) = bound {
            if let Some(conn) = table.get(plugin_id, instance_id) {
                return Ok(conn);
            }
        }

        let instances = table.instances_of(plugin_id);

        // 2. 插件整个离线
        if instances.is_empty() {
            return Err(format!("插件 `{plugin_id}` 当前没有实例在线"));
        }

        // 3. 只剩一个在线实例 —— 自动绑定
        if instances.len() == 1 {
            let conn = instances.into_iter().next().unwrap();
            let switched = bound.as_deref().is_some_and(|b| b != conn.instance_id());
            if bound.is_none() || switched {
                println!(
                    "⇄ 会话 {session_id} {}插件 `{plugin_id}` 的实例 `{}`",
                    if switched {
                        "改绑到"
                    } else {
                        "自动绑定"
                    },
                    conn.instance_id()
                );
            }
            self.set(session_id, plugin_id, conn.instance_id());
            return Ok(conn);
        }

        // 4. 多个实例，没有可用的绑定
        let names: Vec<String> = instances
            .iter()
            .map(|c| match c.label() {
                l if l.is_empty() => c.instance_id().to_string(),
                l => format!("{}（{l}）", c.instance_id()),
            })
            .collect();
        let prefix = match bound {
            Some(id) => format!("本会话绑定的实例 `{id}` 已离线"),
            None => "本会话还没有选择要操作哪一个实例".to_string(),
        };
        Err(format!(
            "{prefix}；插件 `{plugin_id}` 现有 {} 个实例在线：{}。\
             请让用户在插件面板中选择一个 —— 切换实例不影响工具授权与状态勾选，\
             那些规则都是按插件类型生效的。",
            names.len(),
            names.join("、")
        ))
    }
}

// ── 测试 ──────────────────────────────────────────────────────────────────
//
// 这里测的全是**规则分支**，所以只需要假连接和一张假表，不碰 socket。

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::connection::outbound_channel;

    fn conn(plugin_id: &str, instance_id: &str, label: &str) -> Arc<PluginConnection> {
        let (tx, _rx) = outbound_channel();
        Arc::new(PluginConnection::new(
            1,
            plugin_id.to_string(),
            instance_id.to_string(),
            label.to_string(),
            "1.0".to_string(),
            tx,
        ))
    }

    fn table(conns: &[Arc<PluginConnection>]) -> ConnectionTable {
        let t = ConnectionTable::default();
        for c in conns {
            t.insert_for_test(c.clone());
        }
        t
    }

    #[test]
    fn single_instance_is_bound_automatically() {
        let b = BindingTable::default();
        let t = table(&[conn("editor", "tab-1", "a.ts")]);

        let got = b.resolve("sess", "editor", &t).unwrap();
        assert_eq!(got.instance_id(), "tab-1");
        // 自动绑定要落进表里，否则下一个工具调用又要重新决定
        assert_eq!(b.get("sess", "editor").as_deref(), Some("tab-1"));
    }

    #[test]
    fn bound_instance_wins_even_with_others_online() {
        let b = BindingTable::default();
        let t = table(&[
            conn("editor", "tab-1", "a.ts"),
            conn("editor", "tab-2", "b.ts"),
        ]);
        b.set("sess", "editor", "tab-2");

        assert_eq!(
            b.resolve("sess", "editor", &t).unwrap().instance_id(),
            "tab-2"
        );
    }

    /// 多个实例且没绑过 → 不能瞎猜，必须让用户选。
    #[test]
    fn multiple_instances_without_binding_is_an_error() {
        let b = BindingTable::default();
        let t = table(&[
            conn("editor", "tab-1", "a.ts"),
            conn("editor", "tab-2", "b.ts"),
        ]);

        let err = b.resolve("sess", "editor", &t).err().unwrap();
        assert!(err.contains("还没有选择"), "实际是: {err}");
        // 错误里要列出可选项，否则用户不知道该选什么
        assert!(
            err.contains("tab-1") && err.contains("tab-2"),
            "实际是: {err}"
        );
        assert!(b.get("sess", "editor").is_none(), "失败时不该留下绑定");
    }

    /// 绑定的实例离线、只剩另一个在线 → 改绑，而不是干等用户。
    #[test]
    fn stale_binding_falls_back_to_the_only_online_instance() {
        let b = BindingTable::default();
        let t = table(&[conn("editor", "tab-2", "b.ts")]);
        b.set("sess", "editor", "tab-1"); // tab-1 已经不在表里了

        assert_eq!(
            b.resolve("sess", "editor", &t).unwrap().instance_id(),
            "tab-2"
        );
        assert_eq!(b.get("sess", "editor").as_deref(), Some("tab-2"));
    }

    /// 绑定的实例离线、还有多个在线 → 报错时要说清是「原来那个掉了」，
    /// 而不是「你还没选过」。
    #[test]
    fn stale_binding_with_multiple_online_reports_the_stale_one() {
        let b = BindingTable::default();
        let t = table(&[
            conn("editor", "tab-2", "b.ts"),
            conn("editor", "tab-3", "c.ts"),
        ]);
        b.set("sess", "editor", "tab-1");

        let err = b.resolve("sess", "editor", &t).err().unwrap();
        assert!(
            err.contains("tab-1") && err.contains("已离线"),
            "实际是: {err}"
        );
    }

    #[test]
    fn offline_plugin_is_an_error() {
        let b = BindingTable::default();
        let t = ConnectionTable::default();
        assert!(b
            .resolve("sess", "editor", &t)
            .err()
            .unwrap()
            .contains("没有实例在线"));
    }

    /// 绑定是**按会话**的：同一份角色在两个标签页里可以操作不同实例。
    #[test]
    fn bindings_are_per_session() {
        let b = BindingTable::default();
        let t = table(&[
            conn("editor", "tab-1", "a.ts"),
            conn("editor", "tab-2", "b.ts"),
        ]);
        b.set("sess-a", "editor", "tab-1");
        b.set("sess-b", "editor", "tab-2");

        assert_eq!(
            b.resolve("sess-a", "editor", &t).unwrap().instance_id(),
            "tab-1"
        );
        assert_eq!(
            b.resolve("sess-b", "editor", &t).unwrap().instance_id(),
            "tab-2"
        );
    }

    /// 没有会话上下文（空 id）时不能写表，但仍要能用唯一实例。
    #[test]
    fn empty_session_uses_the_only_instance_without_binding() {
        let b = BindingTable::default();
        let t = table(&[conn("editor", "tab-1", "a.ts")]);
        assert_eq!(b.resolve("", "editor", &t).unwrap().instance_id(), "tab-1");
        assert!(b.bindings_of("").is_empty());
    }

    #[test]
    fn forget_session_drops_only_that_session() {
        let b = BindingTable::default();
        b.set("sess-a", "editor", "tab-1");
        b.set("sess-b", "editor", "tab-2");

        b.forget_session("sess-a");
        assert!(b.get("sess-a", "editor").is_none());
        assert_eq!(b.get("sess-b", "editor").as_deref(), Some("tab-2"));
    }

    // ── clear：面板上的「自动（由系统决定）」 ──────────────────────────────

    /// 清掉一个插件的绑定不能碰到同一会话在别的插件上的绑定。
    #[test]
    fn clear_drops_only_that_plugin() {
        let b = BindingTable::default();
        b.set("sess", "editor", "tab-1");
        b.set("sess", "video", "player-1");

        assert!(b.clear("sess", "editor"));
        assert!(b.get("sess", "editor").is_none());
        assert_eq!(b.get("sess", "video").as_deref(), Some("player-1"));
    }

    /// 清完最后一个绑定，会话条目要一起消失，别留空壳。
    #[test]
    fn clear_removes_the_empty_session_entry() {
        let b = BindingTable::default();
        b.set("sess", "editor", "tab-1");

        assert!(b.clear("sess", "editor"));
        assert!(b.bindings_of("sess").is_empty());
        // 空壳会表现为「会话在表里、但一个绑定都没有」；再清一次仍应是 no-op
        assert!(!b.clear("sess", "editor"));
    }

    #[test]
    fn clear_on_unbound_plugin_is_a_noop() {
        let b = BindingTable::default();
        assert!(!b.clear("sess", "editor"), "没绑过就不该报告删掉了东西");

        b.set("sess", "editor", "tab-1");
        assert!(!b.clear("sess", "video"), "别的插件没绑过，也是 no-op");
        assert_eq!(b.get("sess", "editor").as_deref(), Some("tab-1"));
    }

    #[test]
    fn clear_does_not_touch_other_sessions() {
        let b = BindingTable::default();
        b.set("sess-a", "editor", "tab-1");
        b.set("sess-b", "editor", "tab-2");

        assert!(b.clear("sess-a", "editor"));
        assert_eq!(b.get("sess-b", "editor").as_deref(), Some("tab-2"));
    }

    #[test]
    fn clear_with_empty_session_is_a_noop() {
        let b = BindingTable::default();
        assert!(!b.clear("", "editor"));
    }

    /// 清掉绑定**不等于**插件不可用：只剩一个实例在线时 `resolve` 照样用它。
    /// 面板上的「自动」这一项靠的就是这个语义。
    #[test]
    fn cleared_binding_falls_back_to_automatic_resolution() {
        let b = BindingTable::default();
        let t = table(&[
            conn("editor", "tab-1", "a.ts"),
            conn("editor", "tab-2", "b.ts"),
        ]);
        b.set("sess", "editor", "tab-2");
        assert!(b.clear("sess", "editor"));

        // 两个都在线且没绑定 → 只能让用户选
        assert!(b.resolve("sess", "editor", &t).is_err());

        // 只剩一个 → 自动用它（resolve 会重新写回绑定）
        let t = table(&[conn("editor", "tab-1", "a.ts")]);
        assert_eq!(
            b.resolve("sess", "editor", &t).unwrap().instance_id(),
            "tab-1"
        );
    }
}
