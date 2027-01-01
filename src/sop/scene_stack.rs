//! 场景栈能力合并：把多个场景（栈，底 → 顶）的能力叠成一份。
//!
//! 语义等同一次隐式的 `extends`：栈底先，栈顶后；同名工具上层覆盖下层，
//! 策略按工具追加成链（不去重）。

use crate::sop::spec::{SceneCapability, SceneSpec, ToolGrant};
use indexmap::IndexMap;
use std::collections::HashMap;

/// 把栈上每个场景（底 → 顶）各自展开后叠起来。
///
/// - `scenes` 里不存在的场景名跳过（调用方应已校验）
/// - 同名工具：上层 `ToolGrant` 整份覆盖下层
/// - 策略：按工具追加，`whitelist` / `blacklist` 链各自保序
pub fn merge_scene_stack(
    stack: &[String],
    scenes: &HashMap<String, SceneSpec>,
) -> SceneCapability {
    let mut out = SceneCapability::default();
    for name in stack {
        if !scenes.contains_key(name) {
            continue;
        }
        let cap = super::scene::resolve_scene(name, scenes);
        for (tool, grant) in cap.tools {
            out.tools.insert(tool, grant);
        }
        for p in cap.policies {
            if !out.policies.contains(&p) {
                out.policies.push(p);
            }
        }
        // 资源规则：栈顶在前、栈底在后（顺序优先 → 栈顶先命中）
        let mine = cap.resources;
        out.resources.splice(0..0, mine);
        // 默认档位：栈底先、栈顶后，上层覆盖
        if cap.resource_default.is_some() {
            out.resource_default = cap.resource_default;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;
    use uuid::Uuid;

    fn grant(auto_run: bool, policies: &[&str]) -> ToolGrant {
        ToolGrant {
            auto_run,
            policies: policies.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn scene(name: &str, extends: &[&str], tools: Vec<(&str, ToolGrant)>) -> SceneSpec {
        SceneSpec {
            api_version: 1,
            name: name.to_string(),
            title: None,
            persona: None,
            extends: extends.iter().map(|s| s.to_string()).collect(),
            remove: vec![],
            tools: tools
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect::<IndexMap<_, _>>(),
            policies: vec![],
            resources: vec![],
            resource_default: None,
            entry: Uuid::nil(),
            steps: vec![],
            inherit_only: false,
        }
    }

    #[test]
    fn stack_merges_bottom_to_top() {
        let mut scenes = HashMap::new();
        scenes.insert(
            "a".to_string(),
            scene(
                "a",
                &[],
                vec![("t1", grant(false, &[])), ("t2", grant(false, &[]))],
            ),
        );
        scenes.insert("b".to_string(), scene("b", &[], vec![("t2", grant(true, &[]))]));
        scenes.insert("c".to_string(), scene("c", &[], vec![("t3", grant(true, &[]))]));

        let cap = merge_scene_stack(
            &["a".to_string(), "b".to_string(), "c".to_string()],
            &scenes,
        );

        assert_eq!(cap.tools.len(), 3);
        assert_eq!(cap.tools["t1"].auto_run, false);
        // 上层覆盖
        assert_eq!(cap.tools["t2"].auto_run, true);
        assert_eq!(cap.tools["t3"].auto_run, true);
    }

    /// `resource_default` 栈底先、栈顶后，上层覆盖；没配就是 `None`。
    #[test]
    fn stack_resource_default_top_wins() {
        use crate::sop::spec::ResourceMode;

        let mut scenes = HashMap::new();
        let mut a = scene("a", &[], vec![]);
        a.resource_default = Some(ResourceMode::Allow);
        let mut b = scene("b", &[], vec![]);
        b.resource_default = Some(ResourceMode::Ask);
        let c = scene("c", &[], vec![]); // 不配 → 不覆盖
        scenes.insert("a".to_string(), a);
        scenes.insert("b".to_string(), b);
        scenes.insert("c".to_string(), c);

        let cap = merge_scene_stack(
            &["a".to_string(), "b".to_string(), "c".to_string()],
            &scenes,
        );
        assert_eq!(cap.resource_default, Some(ResourceMode::Ask));
    }
}
