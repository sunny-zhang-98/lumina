//! SOP（作业规程）—— 纯文件定义。
//!
//! 文件住 `<data_dir>/sops/<name>/`（v2 scene 化目录）。本模块负责：
//!
//! - **加载**：[`SopRegistry`] 扫目录、解析、校验、建内存索引；
//! - **写入**：`save_sop` / `save_scene` / pack 落盘并同步索引；
//! - **热加载**：[`watch`] 盯住目录，外部编辑器改了文件就把新内容推上来。
//!
//! 入口是 [`SopRegistry::load_from`]。

pub mod builtin;
pub mod load;
pub mod spec;
pub mod store;
pub mod validate;
pub mod watch;

#[allow(unused_imports)]
pub use load::{load_dir, LoadFailure, LoadReport, LoadedScene, LoadedSop, SopEntry};
#[allow(unused_imports)]
pub use spec::{Next, SceneSpec, SceneUses, SopSpec, StepNode, StepType, ToolGrant};
pub use store::StoreError;
pub use watch::SopChangedNotice;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// 全部已加载 SOP 的内存索引。
#[derive(Clone)]
pub struct SopRegistry {
    root: PathBuf,
    sop_by_name: Arc<RwLock<HashMap<String, Arc<LoadedSop>>>>,
    /// 写盘串行化：一个名字一把锁。全局包用 `__global__`。
    write_locks: Arc<RwLock<HashMap<String, Arc<std::sync::Mutex<()>>>>>,
}

impl SopRegistry {
    /// 从指定目录加载并建索引。
    pub fn load_from(root: impl Into<PathBuf>) -> (Self, LoadReport) {
        let root = root.into();
        let report = load_dir(&root);

        let mut by_name = HashMap::new();
        for entry in &report {
            if let Some(sop) = entry.loaded() {
                by_name.insert(sop.spec.name.clone(), Arc::new(sop.clone()));
            }
        }

        (
            Self {
                root,
                sop_by_name: Arc::new(RwLock::new(by_name)),
                write_locks: Arc::new(RwLock::new(HashMap::new())),
            },
            report,
        )
    }

    /// 根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 按名取。
    pub fn get(&self, name: &str) -> Option<Arc<LoadedSop>> {
        self.sop_by_name.read().ok()?.get(name).cloned()
    }

    /// 已加载的 SOP 名，按字母序。
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .sop_by_name
            .read()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// 当前 step 反查所属 scene。返回 (sop, scene_name)。
    pub fn locate_step(&self, step_id: Uuid) -> Option<(String, String)> {
        for (name, sop) in self.sop_by_name.read().ok()?.iter() {
            if let Some(scene) = sop.scene_of_step(step_id) {
                return Some((name.clone(), scene.to_string()));
            }
        }
        None
    }

    /// 重新扫一遍整个根目录，全量替换内存索引。
    pub fn reload(&self) -> LoadReport {
        let report = load_dir(&self.root);
        let mut by_name = HashMap::new();
        for entry in &report {
            if let Some(sop) = entry.loaded() {
                by_name.insert(sop.spec.name.clone(), Arc::new(sop.clone()));
            }
        }
        if let Ok(mut m) = self.sop_by_name.write() {
            *m = by_name;
        }
        report
    }

    pub(super) fn write_lock(&self, name: &str) -> Arc<std::sync::Mutex<()>> {
        let mut m = self.write_locks.write().unwrap_or_else(|e| e.into_inner());
        m.entry(name.to_string())
            .or_insert_with(|| Arc::new(std::sync::Mutex::new(())))
            .clone()
    }

    pub fn save_sop(&self, spec: &SopSpec, expect_hash: Option<&str>) -> Result<(), StoreError> {
        let lock = self.write_lock(&spec.name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_sop(&self.root, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn save_scene(
        &self,
        sop_name: &str,
        spec: &SceneSpec,
        expect_hash: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_scene(&self.root, sop_name, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn remove_scene(&self, sop_name: &str, scene_name: &str) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::remove_scene(&self.root, sop_name, scene_name)?;
        self.reload();
        Ok(())
    }

    pub fn save_tool_pack(
        &self,
        sop_name: Option<&str>,
        spec: &crate::pack::spec::ToolPackSpec,
        expect_hash: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name.unwrap_or("__global__"));
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_tool_pack(&self.root, sop_name, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn save_policy_pack(
        &self,
        sop_name: Option<&str>,
        spec: &crate::pack::spec::PolicyPackSpec,
        expect_hash: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name.unwrap_or("__global__"));
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_policy_pack(&self.root, sop_name, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn remove_pack(
        &self,
        sop_name: Option<&str>,
        kind: &str,
        name: &str,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name.unwrap_or("__global__"));
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::remove_pack(&self.root, sop_name, kind, name)?;
        self.reload();
        Ok(())
    }

    /// 删一份 SOP：删目录 + 摘掉内存索引。
    pub fn remove(&self, name: &str) -> Result<(), StoreError> {
        let lock = self.write_lock(name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::remove(&self.root, name)?;
        if let Ok(mut m) = self.sop_by_name.write() {
            m.remove(name);
        }
        Ok(())
    }

    pub fn fingerprint_scene(&self, sop_name: &str, scene_name: &str) -> Option<String> {
        let sop = self.get(sop_name)?;
        let scene = sop.scene(scene_name)?;
        Some(store::fingerprint_scene(&scene.spec))
    }

    pub fn fingerprint_sop(&self, sop_name: &str) -> Option<String> {
        self.get(sop_name).map(|s| store::fingerprint_sop(&s.spec))
    }

    /// 从内存索引里摘掉一份 SOP（磁盘文件已没了）。
    pub fn forget(&self, name: &str) {
        if let Ok(mut m) = self.sop_by_name.write() {
            m.remove(name);
        }
    }

    /// 往索引里塞一份已加载的 SOP（同名覆盖）。给 watch 用。
    pub(super) fn insert_loaded(&self, sop: LoadedSop) {
        let name = sop.spec.name.clone();
        if let Ok(mut m) = self.sop_by_name.write() {
            m.insert(name, Arc::new(sop));
        }
    }

    /// 某份 SOP 当前的内容指纹，用于 watch 判断回声。
    pub fn fingerprint_of(&self, name: &str) -> Option<String> {
        self.get(name).map(|s| store::fingerprint_sop(&s.spec))
    }
}

impl std::fmt::Debug for SopRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SopRegistry")
            .field("root", &self.root)
            .field("sops", &self.names())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_sop(root: &Path, name: &str, yaml: &str) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sop.yaml"), yaml).unwrap();
    }

    const SOP: &str = r#"
apiVersion: 2
name: alpha
prompt:
  layout: 你是助手
entry_scene: start
"#;

    #[test]
    fn missing_root_yields_empty_registry() {
        let (reg, report) = SopRegistry::load_from("/no/such/dir/lumina-v2");
        assert!(reg.names().is_empty());
        assert!(report.is_empty());
    }

    #[test]
    fn loads_and_indexes() {
        let root = std::env::temp_dir().join("lumina-reg-v2");
        let _ = std::fs::remove_dir_all(&root);
        write_sop(&root, "alpha", SOP);
        std::fs::create_dir_all(root.join("alpha").join("scenes")).unwrap();
        std::fs::write(
            root.join("alpha").join("scenes").join("start.yaml"),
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
        )
        .unwrap();

        let (reg, report) = SopRegistry::load_from(&root);
        let failed: Vec<_> = report.iter().filter_map(|e| e.failure()).collect();
        assert!(failed.is_empty(), "{:?}", failed);
        assert_eq!(reg.names(), vec!["alpha".to_string()]);
        assert_eq!(
            reg.locate_step(Uuid::from_u128(1)),
            Some(("alpha".to_string(), "start".to_string()))
        );
    }
}
