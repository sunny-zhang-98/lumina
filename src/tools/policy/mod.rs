//! 工具策略内置工具集（命名空间 `policy`）。
//!
//! 让 AI 自己写 Lua 策略、加用例、跑测试。
//!
//! **写哪儿**：角色被 SOP 取代之后，策略的定义（`SopSpec.policies`）、用法
//! （`modes.*.policies`）和用例（`PolicyDef.cases`）**全在会话绑定的 `sop.yaml` 里**，
//! 不在任何 DB 表里。所以每个写工具都先经
//! [`crate::tools::sopctx::SopTarget::resolve`] 从 `session_id` 定位到那份 SOP，
//! 再走 `SopRegistry::update` 落盘。
//!
//! 定位键也因此是**名字**（`policies` 的 key），不是 uuid —— yaml 里没有 id。

pub mod case;
pub mod crud;
pub mod test;
pub mod tools_query;

use crate::sop::SopRegistry;
use crate::tools::{Tool, ToolRegistry};
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::sync::Arc;

/// 策略工具共享的上下文。
#[derive(Clone)]
pub(crate) struct PolicyCtx {
    /// 读会话绑定用（`sessions.sop_name`）。
    pub sea_db: DatabaseConnection,
    /// 写入目标 SOP 的注册表。
    pub sops: SopRegistry,
    /// `policy.list_tools` 用它查当下注册了哪些工具。
    pub registry: ToolRegistry,
}

pub(crate) fn str_arg(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn opt_str_arg(input: &Value, key: &str) -> Option<String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

pub(crate) fn register_all(
    registry: &ToolRegistry,
    sea_db: &DatabaseConnection,
    sops: &SopRegistry,
) {
    let ctx = PolicyCtx {
        sea_db: sea_db.clone(),
        sops: sops.clone(),
        registry: registry.clone(),
    };
    let add = |t: Arc<dyn Tool>| {
        registry.register(t).expect("内置 policy 工具注册失败");
    };
    add(Arc::new(crud::ListPolicies(ctx.clone())));
    add(Arc::new(crud::CreatePolicy(ctx.clone())));
    add(Arc::new(crud::UpdatePolicy(ctx.clone())));
    add(Arc::new(crud::DeletePolicy(ctx.clone())));
    add(Arc::new(crud::BindPolicy(ctx.clone())));
    add(Arc::new(crud::UnbindPolicy(ctx.clone())));
    add(Arc::new(case::ListCases(ctx.clone())));
    add(Arc::new(case::AddCase(ctx.clone())));
    add(Arc::new(case::UpdateCase(ctx.clone())));
    add(Arc::new(case::DeleteCase(ctx.clone())));
    add(Arc::new(test::TestPolicy(ctx.clone())));
    add(Arc::new(tools_query::ListTools(ctx)));
}
