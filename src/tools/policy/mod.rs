//! 工具策略内置工具集（命名空间 `policy`）。
//!
//! 让 AI 自己写 Lua 策略、加用例、跑测试。作用于主系统自己的数据，
//! 所以是内置工具，不下发到客户端。

pub mod case;
pub mod crud;
pub mod test;
pub mod tools_query;

use crate::tools::{Tool, ToolRegistry};
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

/// 策略工具共享的上下文（策略域已全走 SeaORM）。
#[derive(Clone)]
pub(crate) struct PolicyCtx {
    pub sea_db: DatabaseConnection,
}

fn str_arg(input: &Value, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn uuid_arg(input: &Value, key: &str) -> Result<Uuid, String> {
    let s = str_arg(input, key);
    Uuid::parse_str(&s).map_err(|_| format!("参数 `{key}` 不是合法 UUID：{s}"))
}

pub(crate) fn register_all(registry: &ToolRegistry, sea_db: &DatabaseConnection) {
    let ctx = PolicyCtx { sea_db: sea_db.clone() };
    let mut add = |t: Arc<dyn Tool>| {
        registry.register(t).expect("内置 policy 工具注册失败");
    };
    add(Arc::new(crud::ListPolicies(ctx.clone())));
    add(Arc::new(crud::CreatePolicy(ctx.clone())));
    add(Arc::new(crud::UpdatePolicy(ctx.clone())));
    add(Arc::new(crud::DeletePolicy(ctx.clone())));
    add(Arc::new(case::ListCases(ctx.clone())));
    add(Arc::new(case::AddCase(ctx.clone())));
    add(Arc::new(case::UpdateCase(ctx.clone())));
    add(Arc::new(case::DeleteCase(ctx.clone())));
    add(Arc::new(test::TestPolicy(ctx.clone())));
    add(Arc::new(tools_query::ListTools {
        registry: registry.clone(),
        ctx: ctx.clone(),
    }));
}
