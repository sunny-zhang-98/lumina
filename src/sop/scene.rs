//! 场景继承展开：把 `extends` / `remove` 展开成一份最终能力。
//!
//! 场景就是包：一个场景继承另一个场景的工具引用和策略引用。
//! 顺序：先展开所有父场景（按 `extends` 声明顺序，后覆盖先），
//! 再应用自身 `remove`，最后用自身的 `tools` / `policies` 覆盖。

use super::spec::{SceneCapability, SceneSpec};
use indexmap::IndexMap;
use std::collections::HashMap;

/// 展开某场景的能力（工具引用 + 策略引用）。
pub fn resolve_scene(name: &str, scenes: &HashMap<String, SceneSpec>) -> SceneCapability {
    let mut cap = SceneCapability::default();
    let mut visiting = Vec::new();
    resolve_rec(name, scenes, &mut cap, &mut visiting);
    cap
}

fn resolve_rec(
    name: &str,
    scenes: &HashMap<String, SceneSpec>,
    out: &mut SceneCapability,
    visiting: &mut Vec<String>,
) {
    if visiting.iter().any(|v| v == name) {
        return;
    }
    let Some(scene) = scenes.get(name) else {
        return;
    };

    visiting.push(name.to_string());
    for parent in &scene.extends {
        resolve_rec(parent, scenes, out, visiting);
    }
    visiting.pop();

    for r in &scene.remove {
        out.tools.shift_remove(r);
        out.policies.retain(|p| p != r);
    }
    for (tool, grant) in &scene.tools {
        out.tools.insert(tool.clone(), grant.clone());
    }
    for p in &scene.policies {
        if !out.policies.contains(p) {
            out.policies.push(p.clone());
        }
    }
    // 资源规则：叠加，子在前、父在后（不覆盖、不去重）
    // 顺序优先：排前面的先命中。子场景写在前面 = 子先于父。
    let mine = scene.resources.clone();
    out.resources.splice(0..0, mine);
    // 默认档位：上层覆盖下层
    if scene.resource_default.is_some() {
        out.resource_default = scene.resource_default;
    }
}

/// 检查从 `name` 出发的继承是否成环；返回环路径（首尾同名）。
pub fn extends_cycle(name: &str, scenes: &IndexMap<String, SceneSpec>) -> Option<Vec<String>> {
    fn dfs(
        cur: &str,
        scenes: &IndexMap<String, SceneSpec>,
        visiting: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if visiting.iter().any(|v| v == cur) {
            let start = visiting.iter().position(|v| v == cur).unwrap_or(0);
            let mut cycle = visiting[start..].to_vec();
            cycle.push(cur.to_string());
            return Some(cycle);
        }
        let scene = scenes.get(cur)?;
        visiting.push(cur.to_string());
        for parent in &scene.extends {
            if let Some(c) = dfs(parent, scenes, visiting) {
                return Some(c);
            }
        }
        visiting.pop();
        None
    }
    let mut visiting = Vec::new();
    dfs(name, scenes, &mut visiting)
}
