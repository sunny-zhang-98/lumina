//! 从 `<data_dir>/sops/` 加载全部 SOP（v2 scene 化目录）。
//!
//! ```text
//! <sop>/
//!   sop.yaml
//!   scenes/*.yaml
//!   packs/tools/*.yaml
//!   packs/policies/*.yaml
//! ```
//!
//! 加载 = 扫目录 → 读 sop + scenes → 校验 → 解析包闭包 → 建索引。

use super::spec::{SceneSpec, SopSpec};
use super::validate;
use crate::pack::{self, PackIndex};
use indexmap::IndexMap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// 默认 SOP 根目录。
pub fn default_root() -> PathBuf {
    crate::config::sops_dir()
}

/// 一份已加载的 scene。
#[derive(Debug, Clone)]
pub struct LoadedScene {
    pub spec: SceneSpec,
    /// scene yaml 的绝对路径。
    pub path: PathBuf,
}

/// 一份已加载并通过校验的 SOP。
#[derive(Debug, Clone)]
pub struct LoadedSop {
    pub spec: SopSpec,
    pub root: PathBuf,
    /// scene 名 → 已加载 scene。
    pub scenes: HashMap<String, LoadedScene>,
    /// 按文件名排序后的 scene 名。
    pub scene_order: Vec<String>,
    /// 节点 id → 所属 scene 名。
    pub step_index: HashMap<Uuid, String>,
    /// 本 SOP 解析域内的包索引（私有 + 全局合并后）。
    pub packs: PackIndex,
}

impl LoadedSop {
    pub fn scene(&self, name: &str) -> Option<&LoadedScene> {
        self.scenes.get(name)
    }

    /// 入口 scene。加载期已校验存在。
    pub fn entry_scene(&self) -> &LoadedScene {
        self.scenes
            .get(&self.spec.entry_scene)
            .expect("entry_scene 已在加载期校验存在")
    }

    /// 按节点 id 反查所属 scene 名。
    pub fn scene_of_step(&self, step_id: Uuid) -> Option<&str> {
        self.step_index.get(&step_id).map(String::as_str)
    }

    /// 某个 scene 的入口节点。
    pub fn scene_entry(&self, scene_name: &str) -> Option<Uuid> {
        self.scenes.get(scene_name).map(|s| s.spec.entry)
    }
}

/// 单个 SOP 的加载失败。
#[derive(Debug)]
pub struct LoadFailure {
    pub name: String,
    pub path: PathBuf,
    pub errors: Vec<String>,
}

impl std::fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SOP `{}` ({}) 加载失败:", self.name, self.path.display())?;
        for e in &self.errors {
            write!(f, "\n  - {e}")?;
        }
        Ok(())
    }
}

/// 一次扫描里的一项。
#[derive(Debug)]
pub enum SopEntry {
    Ok(Box<LoadedSop>),
    Failed(LoadFailure),
}

impl SopEntry {
    pub fn name(&self) -> &str {
        match self {
            SopEntry::Ok(s) => &s.spec.name,
            SopEntry::Failed(f) => &f.name,
        }
    }

    pub fn loaded(&self) -> Option<&LoadedSop> {
        match self {
            SopEntry::Ok(s) => Some(s),
            SopEntry::Failed(_) => None,
        }
    }

    pub fn failure(&self) -> Option<&LoadFailure> {
        match self {
            SopEntry::Ok(_) => None,
            SopEntry::Failed(f) => Some(f),
        }
    }
}

pub type LoadReport = Vec<SopEntry>;

/// 扫根目录，加载所有 SOP。目录不存在不报错。
pub fn load_dir(root: &Path) -> LoadReport {
    let mut entries: LoadReport = Vec::new();

    let dir = match std::fs::read_dir(root) {
        Ok(it) => it,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                entries.push(SopEntry::Failed(LoadFailure {
                    name: root.display().to_string(),
                    path: root.to_path_buf(),
                    errors: vec![format!("无法读取 SOP 目录: {e}")],
                }));
            }
            return entries;
        }
    };

    let mut seen: HashMap<String, PathBuf> = HashMap::new();

    for entry in dir.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };

        let yaml = path.join("sop.yaml");
        if !yaml.is_file() {
            continue;
        }

        match load_one(&path, dir_name, &yaml) {
            Ok(sop) => {
                if let Some(prev) = seen.get(&sop.spec.name) {
                    entries.push(SopEntry::Failed(LoadFailure {
                        name: sop.spec.name.clone(),
                        path: path.clone(),
                        errors: vec![format!(
                            "SOP 名重复: `{}` (已由 {} 占用)",
                            sop.spec.name,
                            prev.display()
                        )],
                    }));
                    continue;
                }
                seen.insert(sop.spec.name.clone(), path.clone());
                entries.push(SopEntry::Ok(Box::new(sop)));
            }
            Err(errs) => entries.push(SopEntry::Failed(LoadFailure {
                name: dir_name.to_string(),
                path: path.clone(),
                errors: errs,
            })),
        }
    }

    entries.sort_by(|a, b| a.name().cmp(b.name()));
    entries
}

/// 写侧使用：写完立刻验证「写进去的能被读回来」。
pub fn load_one_in(dir: &Path, dir_name: &str, yaml: &Path) -> Result<LoadedSop, Vec<String>> {
    load_one(dir, dir_name, yaml)
}

fn load_one(dir: &Path, dir_name: &str, yaml: &Path) -> Result<LoadedSop, Vec<String>> {
    let text = std::fs::read_to_string(yaml)
        .map_err(|e| vec![format!("读取 {} 失败: {e}", yaml.display())])?;

    let spec: SopSpec = serde_yaml::from_str(&text)
        .map_err(|e| vec![format!("sop.yaml 解析失败: {e}")])?;

    let mut errs = validate::validate_sop(&spec, dir_name);

    let mut scenes: IndexMap<String, LoadedScene> = IndexMap::new();

    let scenes_dir = dir.join("scenes");
    if scenes_dir.is_dir() {
        for entry in std::fs::read_dir(&scenes_dir)
            .map_err(|e| vec![format!("读 scenes 目录失败: {e}")])?
        {
            let path = entry.map_err(|e| vec![e.to_string()])?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("yaml") {
                continue;
            }
            let Some(name) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let scene_text = std::fs::read_to_string(&path)
                .map_err(|e| vec![format!("读取 {} 失败: {e}", path.display())])?;
            let scene: SceneSpec = serde_yaml::from_str(&scene_text)
                .map_err(|e| vec![format!("{} 解析失败: {e}", path.display())])?;

            if scenes.contains_key(&name) {
                return Err(vec![format!("scene 名重复: {name}")]);
            }
            errs.extend(validate::validate_scene(&scene));
            scenes.insert(
                name.clone(),
                LoadedScene {
                    spec: scene,
                    path,
                },
            );
        }
    }

    if !scenes.contains_key(&spec.entry_scene) {
        errs.push(format!(
            "entry_scene `{}` 不存在于 scenes/",
            spec.entry_scene
        ));
    }

    if errs.is_empty() {
        let scene_specs: IndexMap<String, SceneSpec> = scenes
            .iter()
            .map(|(name, s)| (name.clone(), s.spec.clone()))
            .collect();
        errs.extend(validate::validate_cross_scene(&spec, &scene_specs));
    }

    if !errs.is_empty() {
        return Err(errs);
    }

    let packs = resolve_packs(dir, &spec, &scenes)?;

    let mut scene_order: Vec<String> = scenes.keys().cloned().collect();
    scene_order.sort();

    let mut step_index: HashMap<Uuid, String> = HashMap::new();
    for (scene_name, loaded) in &scenes {
        for step in &loaded.spec.steps {
            step_index
                .entry(step.id)
                .or_insert_with(|| scene_name.clone());
        }
    }

    let scenes_map: HashMap<String, LoadedScene> = scenes.into_iter().collect();

    Ok(LoadedSop {
        spec,
        root: dir.to_path_buf(),
        scenes: scenes_map,
        scene_order,
        step_index,
        packs,
    })
}

/// 包解析：私有 `packs/` + 全局 `<data_dir>/packs/` 合并，同名私有覆盖全局。
fn resolve_packs(
    dir: &Path,
    spec: &SopSpec,
    scenes: &IndexMap<String, LoadedScene>,
) -> Result<PackIndex, Vec<String>> {
    let mut errs = Vec::new();
    let mut tool_specs: HashMap<String, crate::pack::spec::ToolPackSpec> = HashMap::new();
    let mut policy_specs: HashMap<String, crate::pack::spec::PolicyPackSpec> = HashMap::new();

    let global_dir = crate::config::data_dir().join("packs");
    let private_dir = dir.join("packs");
    // 先全局后私有，让私有 insert 覆盖全局。
    load_pack_dir(&global_dir, &mut tool_specs, &mut policy_specs, &mut errs);
    load_pack_dir(&private_dir, &mut tool_specs, &mut policy_specs, &mut errs);

    // 收集本 SOP 引用到的包。
    let mut tool_names = spec.requires.tools.clone();
    let mut policy_names = spec.requires.policies.clone();
    for scene in scenes.values() {
        tool_names.extend(scene.spec.uses.tools.iter().cloned());
        policy_names.extend(scene.spec.uses.policies.iter().cloned());
        for grant in scene.spec.tools.values() {
            for pref in &grant.policies {
                if let Some((pack, _)) = pref.split_once('/') {
                    policy_names.push(pack.to_string());
                }
            }
        }
    }

    let mut index = PackIndex::default();
    let mut seen_tools = std::collections::HashSet::new();
    let mut seen_policies = std::collections::HashSet::new();

    for name in tool_names {
        if !seen_tools.insert(name.clone()) {
            continue;
        }
        let Some(raw) = tool_specs.get(&name) else {
            errs.push(format!("引用的工具包不存在: `{name}`"));
            continue;
        };
        let verrs = pack::validate::validate_tool_pack(raw);
        if !verrs.is_empty() {
            errs.extend(verrs);
            continue;
        }
        match pack::resolve_tool_pack_from_map(&name, &tool_specs) {
            Ok(resolved) => {
                index.tools.insert(name.clone(), resolved);
            }
            Err(e) => errs.push(e.to_string()),
        }
    }

    for name in policy_names {
        if !seen_policies.insert(name.clone()) {
            continue;
        }
        let Some(raw) = policy_specs.get(&name) else {
            errs.push(format!("引用的策略包不存在: `{name}`"));
            continue;
        };
        let verrs = pack::validate::validate_policy_pack(raw);
        if !verrs.is_empty() {
            errs.extend(verrs);
            continue;
        }
        match pack::resolve_policy_pack_from_map(&name, &policy_specs) {
            Ok(resolved) => {
                index.policies.insert(name.clone(), resolved);
            }
            Err(e) => errs.push(e.to_string()),
        }
    }

    if !errs.is_empty() {
        return Err(errs);
    }
    Ok(index)
}

fn load_pack_dir(
    dir: &Path,
    tools: &mut HashMap<String, crate::pack::spec::ToolPackSpec>,
    policies: &mut HashMap<String, crate::pack::spec::PolicyPackSpec>,
    errs: &mut Vec<String>,
) {
    for kind in ["tools", "policies"] {
        let kind_dir = dir.join(kind);
        if !kind_dir.is_dir() {
            continue;
        }
        let entries = match std::fs::read_dir(&kind_dir) {
            Ok(it) => it,
            Err(e) => {
                errs.push(format!("读取包目录失败 {}: {e}", kind_dir.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("yaml") {
                continue;
            }
            let Some(name) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if kind == "tools" {
                match pack::load::load_tool_pack(&path) {
                    Ok(spec) => {
                        tools.insert(name, spec);
                    }
                    Err(e) => errs.push(format!("{} 加载失败: {e}", path.display())),
                }
            } else {
                match pack::load::load_policy_pack(&path) {
                    Ok(spec) => {
                        policies.insert(name, spec);
                    }
                    Err(e) => errs.push(format!("{} 加载失败: {e}", path.display())),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
    }

    #[test]
    fn loads_minimal_sop() {
        let root = std::env::temp_dir().join(format!("lumina-load-{}", Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root,
            "demo/sop.yaml",
            r#"apiVersion: 2
name: demo
prompt:
  layout: 你是助手
entry_scene: start
requires:
  tools: []
  policies: []
"#,
        );
        write(
            &root,
            "demo/scenes/start.yaml",
            r#"apiVersion: 2
name: start
uses:
  tools: []
  policies: []
tools: {}
entry: 00000000-0000-0000-0000-000000000001
steps:
  - id: 00000000-0000-0000-0000-000000000001
    type: user_talk
    title: 开始
    next: []
"#,
        );

        let report = load_dir(&root);
        let failed: Vec<_> = report.iter().filter_map(|e| e.failure()).collect();
        assert!(failed.is_empty(), "{:?}", failed);
        let sop = report.iter().find_map(|e| e.loaded()).expect("应当加载 demo");
        assert_eq!(sop.scene_order, vec!["start".to_string()]);
        assert!(sop.scene_of_step(Uuid::from_u128(1)) == Some("start"));
    }

    #[test]
    fn missing_entry_scene_is_rejected() {
        let root = std::env::temp_dir().join(format!("lumina-load-bad-{}", Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root,
            "demo/sop.yaml",
            r#"apiVersion: 2
name: demo
prompt:
  layout: hi
entry_scene: nope
"#,
        );
        let report = load_dir(&root);
        assert!(
            report.iter().all(|e| e.loaded().is_none()),
            "entry_scene 不存在应当失败"
        );
    }
}
