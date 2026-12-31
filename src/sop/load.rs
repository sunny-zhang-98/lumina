//! 从 `<data_dir>/sops/` 加载全部 SOP。
//!
//! ```text
//! <sop>/
//!   sop.yaml              # SOP 壳
//!   scenes/*.yaml         # 场景
//!   tools/*.yaml          # 工具（Lua）
//!   policies/*.yaml       # 策略（Lua）
//! ```
//!
//! 加载 = 扫目录 → 读 sop + scenes + tools + policies → 校验 → 建索引。

use super::scene;
use super::spec::{PolicySpec, SceneCapability, SceneSpec, SopSpec, ToolSpec};
use super::validate;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};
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
    /// 继承展开后的能力（工具 + 策略引用）。
    pub capability: SceneCapability,
}

/// 一份已加载并通过校验的 SOP。
#[derive(Debug, Clone)]
pub struct LoadedSop {
    pub spec: SopSpec,
    pub root: PathBuf,
    /// scene 名 → 已加载 scene。
    pub scenes: HashMap<String, LoadedScene>,
    /// 按名字排序后的 scene 名。
    pub scene_order: Vec<String>,
    /// 工具名 → 工具定义。
    pub tools: HashMap<String, ToolSpec>,
    /// 策略名 → 策略定义。
    pub policies: HashMap<String, PolicySpec>,
    /// 节点 id → 所属 scene 名。
    pub step_index: HashMap<Uuid, String>,
    /// 载入时发现的问题（不阻止加载，列表照样能看到这份 SOP）。
    pub errors: Vec<String>,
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

    /// 按节点 id 直接取节点本身（跨 scene 查）。
    pub fn step(&self, step_id: Uuid) -> Option<&super::spec::StepNode> {
        let scene = self.scene(self.scene_of_step(step_id)?)?;
        scene.spec.steps.iter().find(|s| s.id == step_id)
    }

    /// 按节点 id 取它所在的 `(scene 名, 节点)`。
    pub fn locate_step(&self, step_id: Uuid) -> Option<(String, &super::spec::StepNode)> {
        let scene_name = self.scene_of_step(step_id)?;
        let scene = self.scene(scene_name)?;
        let step = scene.spec.steps.iter().find(|s| s.id == step_id)?;
        Some((scene_name.to_string(), step))
    }

    /// 某个 scene 里的指定节点。
    pub fn step_in(&self, scene_name: &str, step_id: Uuid) -> Option<&super::spec::StepNode> {
        self.scene(scene_name)?
            .spec
            .steps
            .iter()
            .find(|s| s.id == step_id)
    }

    /// 节点标题，空的回退到 id 前 8 位。
    pub fn step_title(&self, step_id: Uuid) -> String {
        match self.step(step_id).map(|s| s.title.trim()).filter(|t| !t.is_empty()) {
            Some(t) => t.to_string(),
            None => step_id.to_string().chars().take(8).collect(),
        }
    }

    pub fn scenes_map(&self) -> HashMap<String, crate::sop::SceneSpec> {
        self.scenes
            .iter()
            .map(|(k, v)| (k.clone(), v.spec.clone()))
            .collect()
    }

    /// 某个 scene 的入口节点。
    pub fn scene_entry(&self, scene_name: &str) -> Option<Uuid> {
        self.scenes.get(scene_name).map(|s| s.spec.entry)
    }

    /// 工具名列表（有序）。
    pub fn tool_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.tools.keys().cloned().collect();
        v.sort();
        v
    }

    /// 策略名列表（有序）。
    pub fn policy_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.policies.keys().cloned().collect();
        v.sort();
        v
    }
}

/// 单个 SOP 的加载失败（解析不了 `sop.yaml`，连名字都拿不到）。
#[derive(Debug)]
pub struct LoadFailure {
    pub name: String,
    pub path: PathBuf,
    pub errors: Vec<String>,
}

impl std::fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SOP `{}` ({}) 解析失败:", self.name, self.path.display())?;
        for e in &self.errors {
            write!(f, "\n  - {e}")?;
        }
        Ok(())
    }
}

/// 一次扫描里的一项。
///
/// `Ok` = 读出来了（可能带着 [`LoadedSop::errors`]，不影响列出来）；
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
                // 重名不丢条目，只记错误：查询只负责「列出来」。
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

/// 读某个目录下的 `*.yaml`，按文件名（不含扩展名）收集。
pub(crate) fn read_yaml_dir<T: serde::de::DeserializeOwned>(
    dir: &Path,
) -> Result<IndexMap<String, T>, Vec<String>> {
    let mut out = IndexMap::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let entries = std::fs::read_dir(dir)
        .map_err(|e| vec![format!("读 {} 失败: {e}", dir.display())])?;
    for entry in entries {
        let path = entry.map_err(|e| vec![e.to_string()])?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("yaml") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        let text = std::fs::read_to_string(&path)
            .map_err(|e| vec![format!("读取 {} 失败: {e}", path.display())])?;
        let spec: T = serde_yaml::from_str(&text)
            .map_err(|e| vec![format!("{} 解析失败: {e}", path.display())])?;
        out.insert(name, spec);
    }
    Ok(out)
}

fn load_one(dir: &Path, dir_name: &str, yaml: &Path) -> Result<LoadedSop, Vec<String>> {
    let text = std::fs::read_to_string(yaml)
        .map_err(|e| vec![format!("读取 {} 失败: {e}", yaml.display())])?;

    let spec: SopSpec = serde_yaml::from_str(&text)
        .map_err(|e| vec![format!("sop.yaml 解析失败: {e}")])?;

    let mut errs = validate::validate_sop(&spec, dir_name);

    // scenes
    let scene_specs = read_yaml_dir::<SceneSpec>(&dir.join("scenes")).unwrap_or_else(|mut e| {
        errs.append(&mut e);
        IndexMap::new()
    });
    for (name, s) in &scene_specs {
        if !s.name.is_empty() && s.name != *name {
            errs.push(format!(
                "scene 文件名 `{name}` 与 name `{}` 不符",
                s.name
            ));
        }
        errs.extend(validate::validate_scene(s));
    }

    // tools
    let tool_specs = read_yaml_dir::<ToolSpec>(&dir.join("tools")).unwrap_or_else(|mut e| {
        errs.append(&mut e);
        IndexMap::new()
    });
    for (name, t) in &tool_specs {
        if !t.name.is_empty() && t.name != *name {
            errs.push(format!("工具文件名 `{name}` 与 name `{}` 不符", t.name));
        }
        errs.extend(validate::validate_tool(t));
    }

    // policies
    let policy_specs = read_yaml_dir::<PolicySpec>(&dir.join("policies")).unwrap_or_else(|mut e| {
        errs.append(&mut e);
        IndexMap::new()
    });
    for (name, p) in &policy_specs {
        if !p.name.is_empty() && p.name != *name {
            errs.push(format!("策略文件名 `{name}` 与 name `{}` 不符", p.name));
        }
        errs.extend(validate::validate_policy(p));
    }

    if !scene_specs.contains_key(&spec.entry_scene) {
        errs.push(format!(
            "entry_scene `{}` 不存在于 scenes/",
            spec.entry_scene
        ));
    }

    errs.extend(validate::validate_capability(
        &scene_specs,
        &policy_specs.keys().cloned().collect::<HashSet<_>>(),
    ));
    errs.extend(validate::validate_cross_scene(&spec, &scene_specs));

    // 场景继承展开
    let scene_map: HashMap<String, SceneSpec> = scene_specs
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut scenes: HashMap<String, LoadedScene> = HashMap::new();
    let mut scene_order: Vec<String> = scene_specs.keys().cloned().collect();
    scene_order.sort();

    for (name, s) in scene_specs {
        let capability = scene::resolve_scene(&name, &scene_map);
        let path = dir.join("scenes").join(format!("{name}.yaml"));
        scenes.insert(name, LoadedScene { spec: s, path, capability });
    }

    let mut step_index: HashMap<Uuid, String> = HashMap::new();
    for (scene_name, loaded) in &scenes {
        for step in &loaded.spec.steps {
            step_index
                .entry(step.id)
                .or_insert_with(|| scene_name.clone());
        }
    }

    Ok(LoadedSop {
        spec,
        root: dir.to_path_buf(),
        scenes,
        scene_order,
        tools: tool_specs.into_iter().collect(),
        policies: policy_specs.into_iter().collect(),
        step_index,
        errors: errs,
    })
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
"#,
        );
        write(
            &root,
            "demo/scenes/start.yaml",
            r#"apiVersion: 2
name: start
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
