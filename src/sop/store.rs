//! SOP 的写入侧：scene / sop / pack 的原子落盘。

use super::spec::{SceneSpec, SopSpec};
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
    let mut out = IndexMap::new();
    let dir = root.join(sop_name).join("scenes");
    if !dir.is_dir() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(&dir)
        .map_err(|e| StoreError::Other(format!("读 scenes 目录失败: {e}")))?
    {
        let path = entry.map_err(|e| StoreError::Other(e.to_string()))?.path();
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
        let text = std::fs::read_to_string(&path)
            .map_err(|e| StoreError::Other(format!("读 {} 失败: {e}", path.display())))?;
        let spec: SceneSpec = serde_yaml::from_str(&text)
            .map_err(|e| StoreError::Other(format!("{} 解析失败: {e}", path.display())))?;
        out.insert(name, spec);
    }
    Ok(out)
}

fn full_check(sop: &SopSpec, scenes: &IndexMap<String, SceneSpec>) -> Result<(), StoreError> {
    let mut errs = Vec::new();
    for scene in scenes.values() {
        errs.extend(validate::validate_scene(scene));
    }
    if errs.is_empty() {
        errs.extend(validate::validate_cross_scene(sop, scenes));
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
                errs.extend(validate::validate_cross_scene(spec, &scenes));
            }
        }
    }
    if !errs.is_empty() {
        return Err(StoreError::Invalid(errs));
    }

    std::fs::create_dir_all(&dir)
        .map_err(|e| StoreError::Other(format!("建目录失败: {e}")))?;
    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&yaml, &text)?;

    // 写完立刻按加载规则重新解析，保证「写进去的能被读回来」。
    let _ = load::load_one_in(&dir, &spec.name, &yaml)
        .map_err(|errs| StoreError::Other(errs.join("; ")))?;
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
    let yaml = root.join(sop_name).join("scenes").join(format!("{}.yaml", spec.name));

    let sop = read_spec(root, sop_name)?;
    if let Some(expected) = expect_hash {
        let scenes = read_all_scenes(root, sop_name)?;
        if let Some(cur) = scenes.get(&spec.name) {
            if fingerprint_scene(cur) != expected {
                return Err(StoreError::Stale);
            }
        } else if !expected.is_empty() {
            return Err(StoreError::Stale);
        }
    }

    let mut scenes = read_all_scenes(root, sop_name)?;
    scenes.insert(spec.name.clone(), spec.clone());
    full_check(&sop, &scenes)?;

    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&yaml, &text)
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
    full_check(&sop, &scenes)?;

    let yaml = root.join(sop_name).join("scenes").join(format!("{scene_name}.yaml"));
    std::fs::remove_file(&yaml)
        .map_err(|e| StoreError::Other(format!("删文件失败: {e}")))
}

// ── pack ──

fn pack_path(root: &Path, sop_name: Option<&str>, kind: &str, name: &str) -> PathBuf {
    match sop_name {
        Some(sop) => root.join(sop).join("packs").join(kind).join(format!("{name}.yaml")),
        None => crate::config::data_dir()
            .join("packs")
            .join(kind)
            .join(format!("{name}.yaml")),
    }
}

pub fn fingerprint_pack<T: serde::Serialize>(spec: &T) -> String {
    fingerprint(spec)
}

pub fn save_tool_pack(
    root: &Path,
    sop_name: Option<&str>,
    spec: &crate::pack::spec::ToolPackSpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let path = pack_path(root, sop_name, "tools", &spec.name);

    if let Some(expected) = expect_hash {
        let text = std::fs::read_to_string(&path)
            .map_err(|_| StoreError::NotFound(spec.name.clone()))?;
        let cur: crate::pack::spec::ToolPackSpec = serde_yaml::from_str(&text)
            .map_err(|e| StoreError::Other(format!("磁盘上的包无法解析: {e}")))?;
        if fingerprint_pack(&cur) != expected {
            return Err(StoreError::Stale);
        }
    }

    let errs = crate::pack::validate::validate_tool_pack(spec);
    if !errs.is_empty() {
        return Err(StoreError::Invalid(errs));
    }
    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&path, &text)
}

pub fn save_policy_pack(
    root: &Path,
    sop_name: Option<&str>,
    spec: &crate::pack::spec::PolicyPackSpec,
    expect_hash: Option<&str>,
) -> Result<(), StoreError> {
    let path = pack_path(root, sop_name, "policies", &spec.name);

    if let Some(expected) = expect_hash {
        let text = std::fs::read_to_string(&path)
            .map_err(|_| StoreError::NotFound(spec.name.clone()))?;
        let cur: crate::pack::spec::PolicyPackSpec = serde_yaml::from_str(&text)
            .map_err(|e| StoreError::Other(format!("磁盘上的包无法解析: {e}")))?;
        if fingerprint_pack(&cur) != expected {
            return Err(StoreError::Stale);
        }
    }

    let errs = crate::pack::validate::validate_policy_pack(spec);
    if !errs.is_empty() {
        return Err(StoreError::Invalid(errs));
    }
    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;
    write_atomic(&path, &text)
}

pub fn remove_pack(
    root: &Path,
    sop_name: Option<&str>,
    kind: &str,
    name: &str,
) -> Result<(), StoreError> {
    let path = pack_path(root, sop_name, kind, name);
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
