//! SOP / scene 校验（apiVersion: 2）。
//!
//! 分三层：
//! - `validate_sop`：只查 `sop.yaml` 自身；
//! - `validate_scene`：只查单个 `scene.yaml` 自身；
//! - `validate_cross_scene`：查跨 scene 的引用（入口、连线、环）。

use super::spec::{SceneSpec, SopSpec, StepType};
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
    }
    if scene.steps.is_empty() {
        errs.push(format!("scene `{}` 的 steps 为空", scene.name));
    }

    let mut by_id: HashMap<Uuid, &super::spec::StepNode> = HashMap::new();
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

    if !by_id.contains_key(&scene.entry) {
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

fn check_send_command(scene: &SceneSpec, step: &super::spec::StepNode, errs: &mut Vec<String>) {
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

fn check_tool_call(scene: &SceneSpec, step: &super::spec::StepNode, errs: &mut Vec<String>) {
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
    } else if !tool.trim().contains('.') {
        errs.push(format!(
            "scene `{}` 的 tool_call 节点 {} 的工具名不合法: `{tool}`（内部名用点分隔）",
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

/// 跨 scene 校验：连线引用的 scene / node 存在性 + 自动环检测。
pub fn validate_cross_scene(
    sop: &SopSpec,
    scenes: &indexmap::IndexMap<String, SceneSpec>,
) -> Vec<String> {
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
        step: &super::spec::StepNode,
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
