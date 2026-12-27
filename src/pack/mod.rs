//! 包系统：加载、继承展开、索引。
//!
//! 一个「解析域」= 岗位私有包 + 全局库，合并后按名字查包。
//! 同名时私有包覆盖全局包。

pub mod load;
pub mod spec;
pub mod validate;

use indexmap::IndexMap;
use spec::{PolicyDef, PolicyPackSpec, ToolDef, ToolPackSpec};
use std::collections::HashMap;

/// 继承展开后的工具包。
#[derive(Debug, Clone)]
pub struct ResolvedToolPack {
    pub name: String,
    pub tools: IndexMap<String, ToolDef>,
}

/// 继承展开后的策略包。
#[derive(Debug, Clone)]
pub struct ResolvedPolicyPack {
    pub name: String,
    pub policies: IndexMap<String, PolicyDef>,
}

/// 一个解析域内所有已加载、已展开的包。
#[derive(Debug, Clone, Default)]
pub struct PackIndex {
    pub tools: IndexMap<String, ResolvedToolPack>,
    pub policies: IndexMap<String, ResolvedPolicyPack>,
}

impl PackIndex {
    pub fn get_tool_pack(&self, name: &str) -> Option<&ResolvedToolPack> {
        self.tools.get(name)
    }

    pub fn get_policy_pack(&self, name: &str) -> Option<&ResolvedPolicyPack> {
        self.policies.get(name)
    }
}

/// 继承解析错误。
#[derive(Debug)]
pub enum PackResolveError {
    NotFound(String),
    Cycle(Vec<String>),
}

impl std::fmt::Display for PackResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackResolveError::NotFound(n) => write!(f, "找不到包: {n}"),
            PackResolveError::Cycle(path) => write!(f, "包继承存在环: {}", path.join(" → ")),
        }
    }
}

/// 解析一个工具包的继承闭包。
///
/// 顺序：先展开所有父包（按 `extends` 声明顺序，后覆盖先），
/// 再应用自身 `remove`（删除继承来的工具），最后用自身 `tools` 覆盖。
pub fn resolve_tool_pack_from_map(
    name: &str,
    sources: &HashMap<String, ToolPackSpec>,
) -> Result<ResolvedToolPack, PackResolveError> {
    let mut tools = IndexMap::new();
    let mut visiting = Vec::new();
    resolve_tool_rec(name, sources, &mut tools, &mut visiting)?;
    Ok(ResolvedToolPack {
        name: name.to_string(),
        tools,
    })
}

fn resolve_tool_rec(
    name: &str,
    sources: &HashMap<String, ToolPackSpec>,
    out: &mut IndexMap<String, ToolDef>,
    visiting: &mut Vec<String>,
) -> Result<(), PackResolveError> {
    if visiting.iter().any(|v| v == name) {
        let mut cycle = visiting.clone();
        cycle.push(name.to_string());
        return Err(PackResolveError::Cycle(cycle));
    }
    let Some(pack) = sources.get(name) else {
        return Err(PackResolveError::NotFound(name.to_string()));
    };

    visiting.push(name.to_string());
    for parent in &pack.extends {
        resolve_tool_rec(parent, sources, out, visiting)?;
    }
    visiting.pop();

    for r in &pack.remove {
        out.shift_remove(r);
    }
    for (k, v) in &pack.tools {
        out.insert(k.clone(), v.clone());
    }
    Ok(())
}

/// 解析一个策略包的继承闭包。规则同工具包。
pub fn resolve_policy_pack_from_map(
    name: &str,
    sources: &HashMap<String, PolicyPackSpec>,
) -> Result<ResolvedPolicyPack, PackResolveError> {
    let mut policies = IndexMap::new();
    let mut visiting = Vec::new();
    resolve_policy_rec(name, sources, &mut policies, &mut visiting)?;
    Ok(ResolvedPolicyPack {
        name: name.to_string(),
        policies,
    })
}

fn resolve_policy_rec(
    name: &str,
    sources: &HashMap<String, PolicyPackSpec>,
    out: &mut IndexMap<String, PolicyDef>,
    visiting: &mut Vec<String>,
) -> Result<(), PackResolveError> {
    if visiting.iter().any(|v| v == name) {
        let mut cycle = visiting.clone();
        cycle.push(name.to_string());
        return Err(PackResolveError::Cycle(cycle));
    }
    let Some(pack) = sources.get(name) else {
        return Err(PackResolveError::NotFound(name.to_string()));
    };

    visiting.push(name.to_string());
    for parent in &pack.extends {
        resolve_policy_rec(parent, sources, out, visiting)?;
    }
    visiting.pop();

    for r in &pack.remove {
        out.shift_remove(r);
    }
    for (k, v) in &pack.policies {
        out.insert(k.clone(), v.clone());
    }
    Ok(())
}
