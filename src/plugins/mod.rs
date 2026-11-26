//! 外部插件体系（自定义协议 v2）。
//!
//! 插件通过一条 **WebSocket 长连接**接入本系统：连上 → `hello` 报明身份 →
//! `register` 报备工具与状态。系统随后可以在**这条连接上**反向调用它的工具、
//! 取它的状态 —— 插件不必是可被访问的服务，只要能连出去。
//!
//! 对外文档：`plugin/protocol/plugin-protocol-v2.md`；机器可读契约：
//! `plugin/protocol/schema/v2/messages.json`。
//!
//! # 模块分工
//!
//! - [`protocol`]：协议类型与常量。定义在 **`plugin-protocol` crate** 里
//!   （`crates/plugin-protocol`），因为本地环境客户端要用同一份 —— 同一语言里
//!   抄第二份必然漂移。这里只是把那个 crate 再导出成 `plugins::protocol`，
//!   让既有路径 `crate::plugins::protocol::X` 继续成立
//! - [`connection`]：一条活连接的句柄（下行队列、待决请求、状态快照）
//! - [`manager`]：活跃连接表 + 实例注册表；连接进来/出去时的工具注册与摘除
//! - [`binding`]：会话 → 实例的**运行时**绑定；工具与状态都靠它确定目标实例
//! - [`probe`]：状态取值的共用规则（优先级、截断、分类）—— 注入与面板探测共用
//! - [`tool`]：把插件的工具适配成本系统的 [`crate::tools::Tool`]
//!
//! # 工具与状态
//!
//! 两者都是**类型级**的（按 `plugin_id` 注册，不按实例展开），区别在用途：
//! 工具是**动作** —— LLM 决定何时调用，结果进消息历史；状态是**观察** ——
//! 用户勾选要暴露哪些，值每轮注入请求上下文、不进历史。
//!
//! 之所以工具能不按实例展开，是因为「实例」是运行时概念，不进工具命名空间：
//! 同一个 `<plugin_id>.<tool_name>` 由会话绑定的那个实例执行。这条决定让
//! `ToolDef`、LLM 工具列表、角色白名单全都不必改。

pub mod binding;
pub mod connection;
pub mod manager;
pub mod probe;
pub mod tool;

/// 协议 crate 的再导出。**不要在这里重新实现协议类型** ——
/// 权威定义在 `crates/plugin-protocol/src/lib.rs`，改那边。
pub use plugin_protocol as protocol;

pub use manager::PluginManager;
