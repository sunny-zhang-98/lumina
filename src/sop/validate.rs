//! SOP / 工具 / 策略 / 场景校验。
//!
//! 分层：
//! - `validate_sop`：只查 `sop.yaml` 自身；
//! - `validate_scene`：只查单个 scene 自身（节点、连线）；
//! - `validate_tool` / `validate_policy`：单个工具 / 策略自身；
//! - `validate_capability`：场景引用的工具、策略存在性 + 继承环；
//! - `validate_cross_scene`：跨 scene 的连线引用 + 自动环检测。

use super::spec::{
    PolicyKind, PolicySpec, SceneSpec, SopSpec, StepNode, StepType, ToolSpec,
};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn validate_sop(spec: &SopSpec, dir_name: &str) -> Vec<String> {
    let mut errs = Vec::new();

    if spec.api_version != 2 {
        errs.push(format!("不支持的 apiVersion: {}（只认 2）", spec.api_version));
    }
    if spec.name != dir_name {
        errs.push(format!(
            "目录名与 name 不符: 目录 `{dir_name}`，name `{}`",
            spec.name
        ));
    }
    if spec.prompt.layout.trim().is_empty() {
        errs.push("prompt.layout 为空".to_string());
    }
    if spec.entry_scene.trim().is_empty() {
        errs.push("entry_scene 为空".to_string());
    }
    if let Some(m) = &spec.default_model {
        if m.trim().is_empty() {
            errs.push("default_model 是空字符串（要嘛删掉，要嘛写个模型 id）".to_string());
        }
    }
    if spec.enable_invoke && !spec.meta_tools {
        errs.push("enable_invoke: true 需要同时开启 meta_tools".to_string());
    }
    if spec.enable_request && !spec.meta_tools {
        errs.push("enable_request: true 需要同时开启 meta_tools".to_string());
    }
    errs
}

/// 场景名规则：和变量名一样 `^[A-Za-z_][A-Za-z0-9_]*$`。
///
/// 场景名是文件名（`scenes/<name>.yaml`）、也是 yaml 里的 `name`、还是 URL 路径段，
/// 用一个「变量名」形状能同时躲开 `/`、空白、`..` 这些麻烦。
pub fn is_valid_scene_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn validate_scene(scene: &SceneSpec) -> Vec<String> {
    let mut errs = Vec::new();

    if scene.api_version != 2 {
        errs.push(format!(
            "scene `{}` 不支持的 apiVersion: {}（只认 2）",
            scene.name, scene.api_version
        ));
    }
    if scene.name.trim().is_empty() {
        errs.push("scene 的 name 为空".to_string());
    } else if !is_valid_scene_name(&scene.name) {
        errs.push(format!(
            "scene 的 name `{}` 非法：只能用字母、数字、下划线，且不能以数字开头",
            scene.name
        ));
    }
    for e in &scene.extends {
        if e.trim().is_empty() {
            errs.push(format!("scene `{}` 的 extends 里有空名字", scene.name));
        }
        if e == &scene.name {
            errs.push(format!("scene `{}` 不能继承自己", scene.name));
        }
    }

    for (i, r) in scene.resources.iter().enumerate() {
        if r.match_.is_empty() || r.match_.iter().any(|m| m.trim().is_empty()) {
            errs.push(format!(
                "scene `{}` 的资源规则 #{i} 缺少 match（glob 列表不能为空）",
                scene.name
            ));
        } else if r.match_.iter().all(|m| m.starts_with('!')) {
            errs.push(format!(
                "scene `{}` 的资源规则 #{i} 至少需要一个正向 glob",
                scene.name
            ));
        }
    }

    // 空场景合法（steps 为空、entry 是 nil）。

    let mut by_id: HashMap<Uuid, &StepNode> = HashMap::new();
    let mut seen: HashSet<Uuid> = HashSet::new();

    for step in &scene.steps {
        if !seen.insert(step.id) {
            errs.push(format!("scene `{}` 重复的节点 id: {}", scene.name, step.id));
            continue;
        }
        by_id.insert(step.id, step);

        match step.r#type {
            StepType::UserTalk => {}
            StepType::SendCommand => check_send_command(scene, step, &mut errs),
            StepType::ToolCall => check_tool_call(scene, step, &mut errs),
        }
    }

    // 空场景没有 entry 节点（steps 为空时 entry 是 nil，不校验）。
    if !scene.steps.is_empty() && !by_id.contains_key(&scene.entry) {
        errs.push(format!(
            "scene `{}` 的 entry 指向不存在的节点: {}",
            scene.name, scene.entry
        ));
    }

    for step in &scene.steps {
        for next in &step.next {
            if let Some(node) = next.node {
                if next.scene.is_none() && !by_id.contains_key(&node) {
                    errs.push(format!(
                        "scene `{}` 节点 {} 的连线指向不存在的本场景节点: {node}",
                        scene.name, step.id
                    ));
                }
            }
        }
    }

    errs
}

fn check_send_command(scene: &SceneSpec, step: &StepNode, errs: &mut Vec<String>) {
    let content = step
        .config
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if content.trim().is_empty() {
        errs.push(format!(
            "scene `{}` 的 send_command 节点 {} 缺 content",
            scene.name, step.id
        ));
    }
    if let Some(v) = step.config.get("max_loops") {
        match v.as_u64() {
            Some(0) | None => errs.push(format!(
                "scene `{}` 的 send_command 节点 {} 的 max_loops 必须是正整数",
                scene.name, step.id
            )),
            _ => {}
        }
    }
    for key in ["keep_turn", "attach_input"] {
        if let Some(v) = step.config.get(key) {
            if !v.is_boolean() {
                errs.push(format!(
                    "scene `{}` 的 send_command 节点 {} 的 {key} 必须是 true / false",
                    scene.name, step.id
                ));
            }
        }
    }
    if let Some(v) = step.config.get("input_hint") {
        match v.as_str() {
            None => errs.push(format!(
                "scene `{}` 的 send_command 节点 {} 的 input_hint 必须是字符串",
                scene.name, step.id
            )),
            Some(s) if s.trim().is_empty() => errs.push(format!(
                "scene `{}` 的 send_command 节点 {} 的 input_hint 是空串",
                scene.name, step.id
            )),
            Some(_) => {}
        }
    }
}

fn check_tool_call(scene: &SceneSpec, step: &StepNode, errs: &mut Vec<String>) {
    let tool = step
        .config
        .get("tool")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if tool.trim().is_empty() {
        errs.push(format!(
            "scene `{}` 的 tool_call 节点 {} 缺 tool",
            scene.name, step.id
        ));
    }
    match step.config.get("params") {
        None | Some(serde_json::Value::Null) => {}
        Some(serde_json::Value::Object(_)) => {}
        Some(_) => errs.push(format!(
            "scene `{}` 的 tool_call 节点 {} 的 params 必须是对象",
            scene.name, step.id
        )),
    }
}

pub fn validate_tool(tool: &ToolSpec) -> Vec<String> {
    let mut errs = Vec::new();
    if tool.api_version != 2 {
        errs.push(format!(
            "工具 `{}` 不支持的 apiVersion: {}（只认 2）",
            tool.name, tool.api_version
        ));
    }
    if tool.name.trim().is_empty() {
        errs.push("工具的 name 为空".to_string());
    }
    if tool.script.trim().is_empty() {
        errs.push(format!("工具 `{}` 的 script 为空", tool.name));
    }
    check_tool_resources(&tool.name, &tool.parameters, &tool.resources, &mut errs);
    errs
}

/// 校验工具声明的资源字段：`param` 必须在 `parameters.properties` 里可达。
fn check_tool_resources(
    tool_name: &str,
    parameters: &serde_json::Value,
    decls: &[crate::sop::spec::ResourceDecl],
    errs: &mut Vec<String>,
) {
    for d in decls {
        if d.param.trim().is_empty() {
            errs.push(format!("工具 `{tool_name}` 有一条资源声明的 param 为空"));
            continue;
        }
        // 支持 a.b 嵌套：逐层沿 properties 下钻
        let mut cur = parameters;
        let mut ok = true;
        for seg in d.param.split('.') {
            match cur.get("properties").and_then(|p| p.get(seg)) {
                Some(v) => cur = v,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            errs.push(format!(
                "工具 `{tool_name}` 的资源参数 `{}` 不在 parameters.properties 里",
                d.param
            ));
        }
    }
}

pub fn validate_policy(policy: &PolicySpec) -> Vec<String> {
    let mut errs = Vec::new();
    if policy.api_version != 2 {
        errs.push(format!(
            "策略 `{}` 不支持的 apiVersion: {}（只认 2）",
            policy.name, policy.api_version
        ));
    }
    if policy.name.trim().is_empty() {
        errs.push("策略的 name 为空".to_string());
    }
    if policy.tool.trim().is_empty() {
        errs.push(format!("策略 `{}` 缺 tool", policy.name));
    }
    if policy.script.trim().is_empty() {
        errs.push(format!("策略 `{}` 的 script 为空", policy.name));
    }
    for (i, case) in policy.cases.iter().enumerate() {
        let ok = match policy.kind {
            PolicyKind::Danger => matches!(case.expect.as_str(), "safe" | "risky"),
            PolicyKind::Blacklist | PolicyKind::Whitelist => {
                matches!(case.expect.as_str(), "pass" | "ask" | "deny")
            }
        };
        if !ok {
            let expect_ok = if policy.kind == PolicyKind::Danger {
                "safe / risky"
            } else {
                "pass / ask / deny"
            };
            errs.push(format!(
                "策略 `{}` 第 {} 条用例 expect 非法: `{}`（{} 只认 {expect_ok}）",
                policy.name,
                i + 1,
                case.expect,
                kind_name(policy.kind),
            ));
        }
    }
    errs
}

fn kind_name(kind: PolicyKind) -> &'static str {
    match kind {
        PolicyKind::Danger => "danger",
        PolicyKind::Blacklist => "blacklist",
        PolicyKind::Whitelist => "whitelist",
    }
}

/// 场景能力校验：被引用的策略必须在本 SOP 里存在；继承不得成环。
///
/// 工具名**不校验** —— `scene.tools` 的键是系统 / 插件工具的全局名（`fs.glob`
/// `exp.search`…），不是本 SOP `tools/` 目录下的名字。无效的工具名在执行期
/// 由工具注册表兜底（查不到就报「工具不存在」），不需要在文件校验里拦。
pub fn validate_capability(
    scenes: &indexmap::IndexMap<String, SceneSpec>,
    policy_names: &HashSet<String>,
) -> Vec<String> {
    let mut errs = Vec::new();

    for (name, scene) in scenes {
        for p in &scene.policies {
            if !policy_names.contains(p) {
                errs.push(format!("scene `{name}` 引用了不存在的策略: `{p}`"));
            }
        }
        for parent in &scene.extends {
            if !scenes.contains_key(parent) {
                errs.push(format!("scene `{name}` 继承了不存在的场景: `{parent}`"));
            }
        }
    }

    if errs.is_empty() {
        for name in scenes.keys() {
            if let Some(cycle) = super::scene::extends_cycle(name, scenes) {
                errs.push(format!("场景继承存在环: {}", cycle.join(" → ")));
                break;
            }
        }
    }

    errs
}

/// 跨 scene 校验：连线引用的 scene / node 存在性 + 自动环检测。
pub fn validate_cross_scene(scenes: &indexmap::IndexMap<String, SceneSpec>) -> Vec<String> {
    let mut errs = Vec::new();

    let entry_by_scene: HashMap<&str, Uuid> = scenes
        .iter()
        .map(|(name, s)| (name.as_str(), s.entry))
        .collect();
    let nodes_by_scene: HashMap<&str, HashSet<Uuid>> = scenes
        .iter()
        .map(|(name, s)| {
            (
                name.as_str(),
                s.steps.iter().map(|n| n.id).collect::<HashSet<_>>(),
            )
        })
        .collect();

    for (scene_name, scene) in scenes {
        for step in &scene.steps {
            for next in &step.next {
                let target_scene = next.scene.as_deref().unwrap_or(scene_name);
                if !scenes.contains_key(target_scene) {
                    errs.push(format!(
                        "scene `{scene_name}` 节点 {} 的连线指向不存在的 scene: `{target_scene}`",
                        step.id
                    ));
                    continue;
                }
                if let Some(node) = next.node {
                    let Some(ids) = nodes_by_scene.get(target_scene) else { continue };
                    if !ids.contains(&node) {
                        errs.push(format!(
                            "scene `{scene_name}` 节点 {} 的连线指向 scene `{target_scene}` 里不存在的节点: {node}",
                            step.id
                        ));
                    }
                }
            }
        }
    }

    if errs.is_empty() {
        check_cross_cycle(scenes, &entry_by_scene, &mut errs);
    }

    errs
}

/// 环检测：状态 = `(scene, node)`，从所有非 user_talk 节点出发 DFS。
fn check_cross_cycle(
    scenes: &indexmap::IndexMap<String, SceneSpec>,
    entry_by_scene: &HashMap<&str, Uuid>,
    errs: &mut Vec<String>,
) {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        White,
        Gray,
        Black,
    }

    let mut marks: HashMap<(String, Uuid), Mark> = HashMap::new();
    for (name, scene) in scenes {
        for step in &scene.steps {
            marks.insert((name.clone(), step.id), Mark::White);
        }
    }

    fn next_targets(
        scene_name: &str,
        step: &StepNode,
        entry_by_scene: &HashMap<&str, Uuid>,
    ) -> Vec<(String, Uuid)> {
        step.next
            .iter()
            .filter_map(|n| {
                let s = n.scene.as_deref().unwrap_or(scene_name);
                let node = match n.node {
                    Some(id) => id,
                    None => *entry_by_scene.get(s)?,
                };
                Some((s.to_string(), node))
            })
            .collect()
    }

    fn dfs(
        scene_name: &str,
        id: Uuid,
        scenes: &indexmap::IndexMap<String, SceneSpec>,
        entry_by_scene: &HashMap<&str, Uuid>,
        marks: &mut HashMap<(String, Uuid), Mark>,
        path: &mut Vec<(String, Uuid)>,
    ) -> Option<Vec<(String, Uuid)>> {
        let key = (scene_name.to_string(), id);
        marks.insert(key.clone(), Mark::Gray);
        path.push(key.clone());

        let Some(scene) = scenes.get(scene_name) else {
            path.pop();
            marks.insert(key, Mark::Black);
            return None;
        };
        let Some(step) = scene.steps.iter().find(|n| n.id == id) else {
            path.pop();
            marks.insert(key, Mark::Black);
            return None;
        };

        // user_talk 是安全停点
        if step.r#type == StepType::UserTalk {
            path.pop();
            marks.insert(key, Mark::Black);
            return None;
        }

        for (s, nid) in next_targets(scene_name, step, entry_by_scene) {
            let tkey = (s.clone(), nid);
            match marks.get(&tkey).copied().unwrap_or(Mark::Black) {
                Mark::Gray => {
                    let start = path.iter().position(|x| *x == tkey).unwrap_or(0);
                    let mut cycle = path[start..].to_vec();
                    cycle.push(tkey);
                    return Some(cycle);
                }
                Mark::White => {
                    if let Some(c) = dfs(&s, nid, scenes, entry_by_scene, marks, path) {
                        return Some(c);
                    }
                }
                Mark::Black => {}
            }
        }

        path.pop();
        marks.insert(key, Mark::Black);
        None
    }

    for (name, scene) in scenes {
        for step in &scene.steps {
            if step.r#type == StepType::UserTalk {
                continue;
            }
            let key = (name.clone(), step.id);
            if marks.get(&key).copied() != Some(Mark::White) {
                continue;
            }
            let mut path = Vec::new();
            if let Some(cycle) = dfs(name, step.id, scenes, entry_by_scene, &mut marks, &mut path) {
                let shown: Vec<String> = cycle
                    .iter()
                    .map(|(s, n)| format!("{}:{}", s, short(n)))
                    .collect();
                errs.push(format!("节点存在环: {}", shown.join(" → ")));
                return;
            }
        }
    }
}

fn short(id: &Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sop::spec::{ResourceAccess, ResourceMode, ResourceRule};

    fn scene_with(resources: Vec<ResourceRule>) -> SceneSpec {
        SceneSpec {
            api_version: 2,
            name: "s".to_string(),
            title: None,
            persona: None,
            extends: vec![],
            inherit_only: false,
            remove: vec![],
            tools: Default::default(),
            policies: vec![],
            resources,
            resource_default: None,
            entry: Uuid::nil(),
            steps: vec![],
        }
    }

    fn rule(matches: Vec<&str>) -> ResourceRule {
        ResourceRule {
            match_: matches.into_iter().map(str::to_string).collect(),
            access: vec![ResourceAccess::Update],
            mode: ResourceMode::Allow,
            reason: String::new(),
        }
    }

    /// 全靠排除 glob 的规则永不命中，在校验期就拦下来。
    #[test]
    fn negated_only_match_is_rejected() {
        let errs = validate_scene(&scene_with(vec![rule(vec!["!doc/**"])]));
        assert!(
            errs.iter().any(|e| e.contains("至少需要一个正向 glob")),
            "应当报错，实际: {errs:?}"
        );
    }

    /// 正向 + 排除混着写是合法的。
    #[test]
    fn positive_plus_negated_is_fine() {
        let errs = validate_scene(&scene_with(vec![rule(vec!["doc/**", "!doc/secret/**"])]));
        assert!(errs.is_empty(), "不该报错: {errs:?}");
    }

    /// 场景名 = 变量名形状：字母/下划线开头，其后字母数字下划线。
    #[test]
    fn scene_name_must_be_identifier() {
        assert!(is_valid_scene_name("start"));
        assert!(is_valid_scene_name("_tmp2"));
        assert!(is_valid_scene_name("scene_A"));
        for bad in ["", "1abc", "a-b", "a.b", "a b", "中文", "a/b"] {
            assert!(!is_valid_scene_name(bad), "`{bad}` 不该合法");
        }

        let mut s = scene_with(vec![]);
        s.name = "1bad".to_string();
        let errs = validate_scene(&s);
        assert!(
            errs.iter().any(|e| e.contains("非法")),
            "应当报错，实际: {errs:?}"
        );
    }
}
