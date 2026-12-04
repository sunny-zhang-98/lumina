//! Lua 组合工具（软工具）：把既有工具用一段 Lua 编排成新工具。
//!
//! 脚本住在**会话所绑定 SOP** 的 `sop.yaml` 的 `scripts` 表里，key 就是工具名
//! （注册为 `lua.<key>`）。不再有 `lua_tools` 表。
//!
//! 注意与 `crate::tools::lua`（策略脚本执行层）区分。

pub mod crud;
pub mod tool;

use crate::sop::{SopRegistry, SopSpec};
use crate::tools::ToolRegistry;
use std::sync::Arc;
use tool::LuaTool;

/// 组合工具固定命名空间的后缀：校验并拿到完整内部名。
///
/// `scripts` 的 key 只存 local 名，前缀统一在这里加 —— 用户不需要自己写 `lua.`。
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

/// 把一份 SOP 里 `scripts` 的某一条注册进 registry（同名幂等覆盖）。
pub fn register_script(
    registry: &ToolRegistry,
    sops: &SopRegistry,
    sop_name: &str,
    key: &str,
    raw: &serde_json::Value,
) -> Result<(), crate::tools::RegisterError> {
    let full = full_name(key).map_err(crate::tools::RegisterError::InvalidName)?;
    let def = tool::ScriptDef::parse(raw).map_err(crate::tools::RegisterError::InvalidName)?;
    registry.unregister(&full);
    registry.register(Arc::new(LuaTool::from_script(
        sop_name,
        key,
        &def,
        sops.clone(),
        registry.clone(),
    )))
}

/// 把**全部** SOP 的 `scripts` 注册进 registry。
///
/// 启动时调一次；之后每次写 SOP 由 `crud` 单独刷新那一条。
pub fn register_all_scripts(registry: &ToolRegistry, sops: &SopRegistry) {
    for name in sops.names() {
        let Some(sop) = sops.get(&name) else { continue };
        for (key, raw) in &sop.spec.scripts {
            if let Err(e) = register_script(registry, sops, &name, key, raw) {
                eprintln!("⚠️ 注册组合工具 `lua.{key}` 失败：{e}");
            }
        }
    }
}

/// 注册 4 个 `luamgr.*` 管理工具。
pub fn register_all(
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

/// 让 registry 里这份 SOP 的 `lua.*` 与 `spec.scripts` **完全对齐**。
///
/// 不只是「注册新的」——还要把 `scripts` 里已经没有的摘掉。只加不减的话，
/// 删脚本 / 改名之后旧工具会留在 registry 里，模型仍看得见、点了才报
/// 「SOP 里已没有脚本」。写 SOP 之后一律调这个，调用方不必自己配 `unregister`。
pub fn sync_spec(registry: &ToolRegistry, sops: &SopRegistry, spec: &SopSpec) {
    // 先减：这份 SOP 名下、但 `scripts` 里已经没有的工具。
    for name in registry.all_names() {
        let Some(tool) = registry.get(&name) else {
            continue;
        };
        let Some(lua) = tool.as_lua() else { continue };
        if lua.sop_name() == spec.name && !spec.scripts.contains_key(lua.key()) {
            registry.unregister(&name);
        }
    }
    // 再加：按当前内容逐个注册（同名幂等覆盖）。
    for (key, raw) in &spec.scripts {
        if let Err(e) = register_script(registry, sops, &spec.name, key, raw) {
            eprintln!("⚠️ 同步组合工具 `lua.{key}` 失败：{e}");
        }
    }
}
