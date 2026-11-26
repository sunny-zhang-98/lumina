//! Lua 组合工具（软工具）：把既有工具用一段 Lua 编排成新工具。
//!
//! 注意与 `crate::tools::lua`（策略脚本执行层）区分。

pub mod crud;
pub mod tool;

use crate::repositories::lua_tool::Model;
use crate::tools::ToolRegistry;
use std::sync::Arc;
use tool::LuaTool;

/// 组合工具固定命名空间的后缀：校验并拿到完整内部名。
///
/// DB 只存 local 名，前缀统一在这里加 —— 用户不需要、也不应该自己写 `lua.`。
pub fn full_name(local: &str) -> Result<String, String> {
    let local = local.trim();
    if local.is_empty() {
        return Err("工具名不能为空".into());
    }
    if local.contains('.') {
        return Err(format!("`{local}` 不应带命名空间，只填 `lua.` 后面那部分"));
    }
    if !crate::tools::is_valid_local_name(local) {
        return Err(format!("`{local}` 非法：只能含字母、数字、下划线、连字符"));
    }
    Ok(format!("{}.{}", tool::NAMESPACE, local))
}

/// 把一行 DB 记录注册进 registry（同名幂等覆盖）。先摘旧的，保证 `def` 是新的。
pub fn register_row(
    registry: &ToolRegistry,
    row: &Model,
    db: &sea_orm::DatabaseConnection,
) -> Result<(), crate::tools::RegisterError> {
    let full = full_name(&row.name).map_err(crate::tools::RegisterError::InvalidName)?;
    registry.unregister(&full);
    registry.register(Arc::new(LuaTool::from_model(row, db.clone(), registry.clone())))
}

/// 从 registry 摘掉某个组合工具。参数是 DB 里的 local 名，前缀在这里统一加。
pub fn unregister_row(registry: &ToolRegistry, local_name: &str) {
    if let Ok(full) = full_name(local_name) {
        registry.unregister(&full);
    }
}

/// 注册 4 个 `luamgr.*` 管理工具，再把给定的表行注册成组合工具。
///
/// 已有的行由调用方先查好传进来 —— `create_registry` 是同步的，这里不 await。
pub fn register_all(
    registry: &ToolRegistry,
    db: &sea_orm::DatabaseConnection,
    rows: &[Model],
) {
    let ctx = crud::MgrCtx { db: db.clone(), registry: registry.clone() };
    let crud_tools: Vec<Arc<dyn crate::tools::Tool>> = vec![
        Arc::new(crud::Add(ctx.clone())),
        Arc::new(crud::List(ctx.clone())),
        Arc::new(crud::Update(ctx.clone())),
        Arc::new(crud::Delete(ctx.clone())),
    ];
    for tool in crud_tools {
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册组合工具管理工具失败：{e}");
        }
    }

    for row in rows {
        if let Err(e) = register_row(registry, row, db) {
            eprintln!("⚠️ 注册组合工具 `{}` 失败：{e}", row.name);
        }
    }
}
