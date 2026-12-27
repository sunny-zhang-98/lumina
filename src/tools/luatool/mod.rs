//! Lua 组合工具（软工具）：把既有工具用一段 Lua 编排成新工具。
//!
//! 脚本住在本 SOP 的 `tools/<name>.yaml` 里，注册为 `lua.<name>`。
//!
//! 注意与 `crate::tools::lua`（策略脚本执行层）区分。

pub mod crud;
pub mod tool;

use crate::sop::{LoadedSop, ToolSpec, SopRegistry};
use crate::tools::ToolRegistry;
use std::sync::Arc;
use tool::LuaTool;

/// 组合工具固定命名空间的后缀：校验并拿到完整内部名。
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

/// 把一份 SOP 的某个工具注册进 registry（同名幂等覆盖）。
pub fn register_tool(
    registry: &ToolRegistry,
    sops: &SopRegistry,
    sop_name: &str,
    name: &str,
    def: &ToolSpec,
) -> Result<(), crate::tools::RegisterError> {
    let full = full_name(name).map_err(crate::tools::RegisterError::InvalidName)?;
    registry.unregister(&full);
    registry.register(Arc::new(LuaTool::from_spec(
        sop_name,
        name,
        def,
        sops.clone(),
        registry.clone(),
    )))
}

/// 把**全部** SOP 的工具注册进 registry。启动时调一次。
pub fn register_all(registry: &ToolRegistry, sops: &SopRegistry) {
    for name in sops.names() {
        let Some(sop) = sops.get(&name) else { continue };
        sync_sop(registry, sops, &sop);
    }
}

/// 让 registry 里这份 SOP 的 `lua.*` 与 `tools/` **完全对齐**。
pub fn sync_sop(registry: &ToolRegistry, sops: &SopRegistry, sop: &LoadedSop) {
    // 先减
    for name in registry.all_names() {
        let Some(tool) = registry.get(&name) else { continue };
        let Some(lua) = tool.as_lua() else { continue };
        if lua.sop_name() == sop.spec.name && !sop.tools.contains_key(lua.key()) {
            registry.unregister(&name);
        }
    }
    // 再加
    for (key, def) in &sop.tools {
        if let Err(e) = register_tool(registry, sops, &sop.spec.name, key, def) {
            eprintln!("⚠️ 同步工具 `lua.{key}` 失败：{e}");
        }
    }
}

/// 注册 4 个 `luamgr.*` 管理工具。
pub fn register_all_crud(
    registry: &ToolRegistry,
    sops: &SopRegistry,
    sea_db: &sea_orm::DatabaseConnection,
) {
    let ctx = crud::MgrCtx {
        sea_db: sea_db.clone(),
        sops: sops.clone(),
        registry: registry.clone(),
    };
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
}
