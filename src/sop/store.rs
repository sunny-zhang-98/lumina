//! SOP 的写入侧：sop / scene / tool / policy 的原子落盘。

use super::spec::{PolicySpec, SceneSpec, SopSpec, ToolSpec};
use super::{load, validate};
use indexmap::IndexMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum StoreError {
    Stale,
    NotFound(String),
    Invalid(Vec<String>),
    Other(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Stale => write!(f, "磁盘内容已被外部修改，请刷新后重试"),
            StoreError::NotFound(n) => write!(f, "不存在: {n}"),
            StoreError::Invalid(errs) => write!(f, "{}", errs.join("；")),
            StoreError::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

fn fingerprint<T: serde::Serialize>(v: &T) -> String {
    let text = serde_json::to_string(v).unwrap_or_default();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn write_atomic(path: &Path, text: &str) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| StoreError::Other(format!("建目录失败 {}: {e}", parent.display())))?;
    }
    let tmp = path.with_extension("yaml.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| StoreError::Other(format!("写临时文件失败: {e}")))?;
        f.write_all(text.as_bytes())
            .map_err(|e| StoreError::Other(format!("写临时文件失败: {e}")))?;
        f.sync_all()
            .map_err(|e| StoreError::Other(format!("刷盘失败: {e}")))?;
    }
    std::fs::rename(&tmp, path)
        .map_err(|e| StoreError::Other(format!("替换 {} 失败: {e}", path.display())))
}

fn read_spec(root: &Path, sop_name: &str) -> Result<SopSpec, StoreError> {
    let path = root.join(sop_name).join("sop.yaml");
    let text = std::fs::read_to_string(&path)
        .map_err(|_| StoreError::NotFound(sop_name.to_string()))?;
    serde_yaml::from_str(&text)
        .map_err(|e| StoreError::Other(format!("sop.yaml 解析失败: {e}")))
}

fn read_all_scenes(root: &Path, sop_name: &str) -> Result<IndexMap<String, SceneSpec>, StoreError> {
    load::read_yaml_dir(&root.join(sop_name).join("scenes")).map_err(StoreError::Invalid)
}

fn read_all_tools(root: &Path, sop_name: &str) -> Result<IndexMap<String, ToolSpec>, StoreError> {
    load::read_yaml_dir(&root.join(sop_name).join("tools")).map_err(StoreError::Invalid)
}

fn read_all_policies(
    root: &Path,
    sop_name: &str,
) -> Result<IndexMap<String, PolicySpec>, StoreError> {
    load::read_yaml_dir(&root.join(sop_name).join("policies")).map_err(StoreError::Invalid)
}

/// 全量校验：场景自身 + 能力引用 + 跨场景连线。
fn full_check(
    scenes: &IndexMap<String, SceneSpec>,
    tools: &IndexMap<String, ToolSpec>,
    policies: &IndexMap<String, PolicySpec>,
) -> Result<(), StoreError> {
    let mut errs = Vec::new();
    for scene in scenes.values() {
        errs.extend(validate::validate_scene(scene));
    }
    if errs.is_empty() {
        errs.extend(validate::validate_capability(
            scenes,
            &policies.keys().cloned().collect(),
        ));
    }
    if errs.is_empty() {
        errs.extend(validate::validate_cross_scene(scenes));
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(StoreError::Invalid(errs))
    }
}

// ── sop.yaml ──

pub fn fingerprint_sop(spec: &SopSpec) -> String {
    fingerprint(spec)
}

pub fn save_sop(
    root: &Path,
    spec: &SopSpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let dir = root.join(&spec.name);
    let yaml = dir.join("sop.yaml");

    if let Some(expected) = expect_hash {
        let cur = read_spec(root, &spec.name)?;
        if fingerprint_sop(&cur) != expected {
            return Err(StoreError::Stale);
        }
    }

    let mut errs = validate::validate_sop(spec, &spec.name);
    if errs.is_empty() {
        if let Ok(scenes) = read_all_scenes(root, &spec.name) {
            if !scenes.is_empty() {
                errs.extend(validate::validate_cross_scene(&scenes));
            }
        }
    }
    if !errs.is_empty() {
        return Err(StoreError::Invalid(errs));
    }

    let existed = yaml.is_file();
    std::fs::create_dir_all(&dir)
        .map_err(|e| StoreError::Other(format!("建目录失败: {e}")))?;
    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&yaml, &text)?;

    if existed {
        let _ = load::load_one_in(&dir, &spec.name, &yaml)
            .map_err(|errs| StoreError::Other(errs.join("; ")))?;
    } else {
        // 新建壳：scene 可能还没建，只验证 sop.yaml 本身能解析。
        let _ = serde_yaml::from_str::<SopSpec>(&text)
            .map_err(|e| StoreError::Other(format!("sop.yaml 解析失败: {e}")))?;
    }
    Ok(())
}

// ── scene ──

pub fn fingerprint_scene(spec: &SceneSpec) -> String {
    fingerprint(spec)
}

pub fn save_scene(
    root: &Path,
    sop_name: &str,
    spec: &SceneSpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let yaml = root
        .join(sop_name)
        .join("scenes")
        .join(format!("{}.yaml", spec.name));

    let mut scenes = read_all_scenes(root, sop_name)?;

    if let Some(expected) = expect_hash {
        match scenes.get(&spec.name) {
            Some(cur) if fingerprint_scene(cur) != expected => return Err(StoreError::Stale),
            None if !expected.is_empty() => return Err(StoreError::Stale),
            _ => {}
        }
    }

    scenes.insert(spec.name.clone(), spec.clone());
    let tools = read_all_tools(root, sop_name)?;
    let policies = read_all_policies(root, sop_name)?;
    full_check(&scenes, &tools, &policies)?;

    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&yaml, &text)
}

/// 重命名 scene：改文件名，并同步所有引用（`entry_scene` / `extends` / `next.scene`）。
pub fn rename_scene(
    root: &Path,
    sop_name: &str,
    old: &str,
    new: &str,
) -> Result<(), StoreError> {
    if !validate::is_valid_scene_name(new) {
        return Err(StoreError::Invalid(vec![
            "场景名非法：只能用字母、数字、下划线，且不能以数字开头".to_string(),
        ]));
    }
    if old == new {
        return Ok(());
    }

    let mut sop = read_spec(root, sop_name)?;
    let mut scenes = read_all_scenes(root, sop_name)?;

    if !scenes.contains_key(old) {
        return Err(StoreError::NotFound(format!(
            "scene `{old}` 不存在于 SOP `{sop_name}`"
        )));
    }
    if scenes.contains_key(new) {
        return Err(StoreError::Invalid(vec![format!("场景 `{new}` 已存在")]));
    }

    // 按原位替换，保持场景顺序。
    let mut renamed = scenes
        .shift_remove(old)
        .ok_or_else(|| StoreError::NotFound(format!("scene `{old}` 不存在于 SOP `{sop_name}`")))?;
    renamed.name = new.to_string();
    scenes.insert(new.to_string(), renamed);

    if sop.entry_scene == old {
        sop.entry_scene = new.to_string();
    }

    let mut dirty: Vec<String> = vec![new.to_string()];
    for (name, scene) in scenes.iter_mut() {
        let mut changed = false;
        for e in scene.extends.iter_mut() {
            if e == old {
                *e = new.to_string();
                changed = true;
            }
        }
        for step in scene.steps.iter_mut() {
            for n in step.next.iter_mut() {
                if n.scene.as_deref() == Some(old) {
                    n.scene = Some(new.to_string());
                    changed = true;
                }
            }
        }
        if changed && name != new {
            dirty.push(name.clone());
        }
    }

    let tools = read_all_tools(root, sop_name)?;
    let policies = read_all_policies(root, sop_name)?;
    full_check(&scenes, &tools, &policies)?;

    let scenes_dir = root.join(sop_name).join("scenes");

    // 先写新文件，再写改动过的其他 scene，再写 sop.yaml，最后删旧文件。
    for name in &dirty {
        if let Some(scene) = scenes.get(name) {
            let text = serde_yaml::to_string(scene)
                .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
            write_atomic(&scenes_dir.join(format!("{name}.yaml")), &text)?;
        }
    }
    let sop_text = serde_yaml::to_string(&sop)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&root.join(sop_name).join("sop.yaml"), &sop_text)?;

    // 只有 touched scenes 需要重写；未改动的旧文件保持原样。
    std::fs::remove_file(scenes_dir.join(format!("{old}.yaml")))
        .map_err(|e| StoreError::Other(format!("删旧文件失败: {e}")))?;
    Ok(())
}

pub fn remove_scene(root: &Path, sop_name: &str, scene_name: &str) -> Result<(), StoreError> {
    let sop = read_spec(root, sop_name)?;
    let mut scenes = read_all_scenes(root, sop_name)?;
    if !scenes.contains_key(scene_name) {
        return Err(StoreError::NotFound(format!(
            "scene `{scene_name}` 不存在于 SOP `{sop_name}`"
        )));
    }
    if sop.entry_scene == scene_name {
        return Err(StoreError::Invalid(vec![
            "不能删除入口 scene（entry_scene）".to_string()
        ]));
    }
    scenes.shift_remove(scene_name);

    // 只做一件事：清掉其他 scene 里指向它的 next 引用；不做任何校验。
    let scenes_dir = root.join(sop_name).join("scenes");
    for (name, scene) in scenes.iter_mut() {
        let mut changed = false;
        for step in scene.steps.iter_mut() {
            let before = step.next.len();
            step.next.retain(|n| n.scene.as_deref() != Some(scene_name));
            if step.next.len() != before {
                changed = true;
            }
        }
        if changed {
            let text = serde_yaml::to_string(scene)
                .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
            write_atomic(&scenes_dir.join(format!("{name}.yaml")), &text)?;
        }
    }

    let yaml = scenes_dir.join(format!("{scene_name}.yaml"));
    std::fs::remove_file(&yaml).map_err(|e| StoreError::Other(format!("删文件失败: {e}")))
}

// ── tool / policy ──

fn write_item<T: serde::Serialize>(
    path: &Path,
    name: &str,
    spec: &T,
    expect_hash: Option<&str>,
    validate: fn(&T) -> Vec<String>,
) -> Result<(), StoreError> {
    let exists = path.is_file();
    if exists {
        if let Some(expected) = expect_hash {
            let text = std::fs::read_to_string(path)
                .map_err(|e| StoreError::Other(format!("读文件失败: {e}")))?;
            if fingerprint(&text) != expected {
                return Err(StoreError::Stale);
            }
        }
    }

    if name.trim().is_empty() {
        return Err(StoreError::Invalid(vec!["名字（name）为空".to_string()]));
    }
    // 工具 / 策略没有「空壳」这回事：空脚本就是坏数据，新建也要拦。
    let errs = validate(spec);
    if !errs.is_empty() {
        return Err(StoreError::Invalid(errs));
    }

    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(path, &text)
}

fn item_path(root: &Path, sop_name: &str, kind: &str, name: &str) -> PathBuf {
    root.join(sop_name)
        .join(kind)
        .join(format!("{name}.yaml"))
}

pub fn save_tool(
    root: &Path,
    sop_name: &str,
    spec: &ToolSpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let path = item_path(root, sop_name, "tools", &spec.name);
    write_item(&path, &spec.name, spec, expect_hash, validate::validate_tool)
}

pub fn save_policy(
    root: &Path,
    sop_name: &str,
    spec: &PolicySpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let path = item_path(root, sop_name, "policies", &spec.name);
    write_item(&path, &spec.name, spec, expect_hash, validate::validate_policy)
}

pub fn remove_item(root: &Path, sop_name: &str, kind: &str, name: &str) -> Result<(), StoreError> {
    let path = item_path(root, sop_name, kind, name);
    if !path.is_file() {
        return Err(StoreError::NotFound(name.to_string()));
    }
    std::fs::remove_file(&path).map_err(|e| StoreError::Other(format!("删文件失败: {e}")))
}

/// 删掉一份 SOP 的整个目录。
pub fn remove(root: &Path, name: &str) -> Result<(), StoreError> {
    let dir = root.join(name);
    if !dir.is_dir() {
        return Err(StoreError::NotFound(name.to_string()));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| StoreError::Other(format!("删目录失败: {e}")))
}

#[cfg(test)]
mod tests;
