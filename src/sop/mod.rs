//! SOP（作业规程）—— 纯文件定义。
//!
//! 文件住 `<data_dir>/sops/<name>/`（scene 化目录）。本模块负责：
//!
//! - **加载**：[`SopRegistry`] 扫目录、解析、校验、建内存索引；
//! - **写入**：`save_sop` / `save_scene` / pack 落盘并同步索引；
//! - **热加载**：[`watch`] 盯住目录，外部编辑器改了文件就把新内容推上来。
//!
//! 入口是 [`SopRegistry::load_from`]。

pub mod builtin;
pub mod load;
pub mod scene;
pub mod scene_stack;
pub mod spec;
pub mod store;
pub mod validate;
pub mod watch;

#[allow(unused_imports)]
pub use load::{load_dir, LoadFailure, LoadReport, LoadedScene, LoadedSop, SopEntry};
#[allow(unused_imports)]
pub use spec::{
    CaseDef, Next, PolicyKind, PolicySpec, SceneCapability, SceneSpec, SopSpec, StepNode,
    StepType, ToolGrant, ToolSpec,
};
pub use store::StoreError;
pub use DeleteMode as SopDeleteMode;
pub use watch::SopChangedNotice;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// 删节点的方式。见 [`SopRegistry::delete_step`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    /// 只删自己，前驱接到它的后继上。
    SelfOnly,
    /// 连同下游子图一起删。
    Cascade,
}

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

    /// 改一个节点：`id` 定位到所属 scene，只替换那一项的
    /// `type` / `title` / `config` / `next`，其余（`position`、同场景其他节点、
    /// scene 的其它字段）原样保留。
    ///
    /// 整个过程在同一把写锁里：读 scene → 改 → 写回 → reload。
    /// 找不到节点或 scene 都返回 [`StoreError::NotFound`]。
    pub fn patch_step(
        &self,
        sop_name: &str,
        step_id: Uuid,
        node: StepNode,
        replace_next: bool,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        let scene_name = sop
            .scene_of_step(step_id)
            .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {step_id}")))?
            .to_string();

        let mut spec = sop
            .scene(&scene_name)
            .ok_or_else(|| StoreError::NotFound(format!("scene 不存在: {scene_name}")))?
            .spec
            .clone();

        let idx = spec
            .steps
            .iter()
            .position(|s| s.id == step_id)
            .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {step_id}")))?;

        // 只换内容字段，`id` / `position` 保留原样（位置是画布坐标，不属于编辑表单）。
        let cur = &mut spec.steps[idx];
        cur.r#type = node.r#type;
        cur.title = node.title;
        cur.config = node.config;
        if replace_next {
            cur.next = node.next;
        }

        store::save_scene(&self.root, sop_name, &spec, None)?;
        self.reload();
        Ok(())
    }

    /// 删一个节点。`mode` 决定删除方式：
    ///
    /// - [`DeleteMode::SelfOnly`]：只删自己，前驱接到它的后继上。
    ///   `user_talk` 且本场景出口多于一个时不允许（分支会断），返回 `Invalid`。
    /// - [`DeleteMode::Cascade`]：连同下游子图一起删。
    ///
    /// 两者都只在本 scene 内展开：沿 `next` 中 `scene == None` 的 `node` 走（跨
    /// scene 的连线指向的是目标 scene 的 entry，`node == None`，不跟随、不删）。
    /// 删完把剩余节点里指向死节点的 `next` 一起清掉；死节点是 `spec.entry` 时，
    /// entry 改成后继（SelfOnly）或剩余的第一个节点（Cascade）；空场景 = `Uuid::nil()`。
    ///
    /// 整个过程在同一把写锁里：读 scene → 改 → 写回 → reload。
    pub fn delete_step(
        &self,
        sop_name: &str,
        step_id: Uuid,
        mode: DeleteMode,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        let scene_name = sop
            .scene_of_step(step_id)
            .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {step_id}")))?
            .to_string();

        let mut spec = sop
            .scene(&scene_name)
            .ok_or_else(|| StoreError::NotFound(format!("scene 不存在: {scene_name}")))?
            .spec
            .clone();

        let Some(target) = spec.steps.iter().find(|s| s.id == step_id).cloned() else {
            return Err(StoreError::NotFound(format!("节点不存在: {step_id}")));
        };

        // 死的节点集合：SelfOnly 只有自己，Cascade 是下游子图。
        let mut dead: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
        dead.insert(step_id);
        if mode == DeleteMode::Cascade {
            // 可达集：从 step_id 出发，沿「本场景内」的连线走。
            let mut todo: Vec<Uuid> = vec![step_id];
            while let Some(cur) = todo.pop() {
                let Some(step) = spec.steps.iter().find(|s| s.id == cur) else {
                    continue;
                };
                for next in &step.next {
                    // 跨 scene 的连线（scene 有值）不跟随；node 省略 = 目标 entry，也不跟随。
                    if next.scene.is_some() {
                        continue;
                    }
                    if let Some(node) = next.node {
                        if dead.insert(node) {
                            todo.push(node);
                        }
                    }
                }
            }
        }

        // SelfOnly：自己这条「本场景出口」要接到前驱上。
        let succ: Option<Uuid> = {
            let local: Vec<Uuid> = target
                .next
                .iter()
                .filter(|n| n.scene.is_none())
                .filter_map(|n| n.node)
                .collect();
            if mode == DeleteMode::SelfOnly && target.r#type == StepType::UserTalk && local.len() > 1
            {
                return Err(StoreError::Invalid(vec![format!(
                    "用户对话节点有 {} 个分支，不能只删自己",
                    local.len()
                )]));
            }
            local.first().copied()
        };

        spec.steps.retain(|s| !dead.contains(&s.id));

        // 清掉剩余节点里指向死节点的本场景连线；SelfOnly 时在原位置补上后继。
        for step in &mut spec.steps {
            let mut kept = Vec::with_capacity(step.next.len());
            for n in std::mem::take(&mut step.next) {
                let kills = n.scene.is_none() && n.node.is_some_and(|id| dead.contains(&id));
                if !kills {
                    kept.push(n);
                } else if mode == DeleteMode::SelfOnly {
                    if let Some(s) = succ {
                        if !kept.iter().any(|k| k.scene.is_none() && k.node == Some(s)) {
                            kept.push(Next {
                                scene: None,
                                node: Some(s),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            step.next = kept;
        }

        if dead.contains(&spec.entry) {
            spec.entry = succ
                .filter(|s| spec.steps.iter().any(|x| x.id == *s))
                .or_else(|| spec.steps.first().map(|s| s.id))
                .unwrap_or_default();
        }

        store::save_scene(&self.root, sop_name, &spec, None)?;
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

    /// 在一个写锁里完成「读 scene → 追加 `after` 的一个新出口 → 写回」。
    ///
    /// 返回新节点的 id。`next` 是分支列表：`after.next` 追加新节点，
    /// 新节点 `next` 为空，不改 `after` 原有出口的顺序。
    ///
    /// `after = None` = 空场景里插入第一个节点：新节点成为 `entry`。
    pub fn apply_after(
        &self,
        sop_name: &str,
        scene_name: Option<&str>,
        after: Option<Uuid>,
        node: StepNode,
    ) -> Result<Uuid, StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        let scene_name = match after {
            Some(a) => sop
                .scene_of_step(a)
                .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {a}")))?
                .to_string(),
            None => scene_name
                .ok_or_else(|| StoreError::NotFound("空场景插入需要指定 scene".to_string()))?
                .to_string(),
        };

        let mut spec = sop
            .scene(&scene_name)
            .ok_or_else(|| StoreError::NotFound(format!("scene 不存在: {scene_name}")))?
            .spec
            .clone();

        let new_id = node.id;
        match after {
            Some(after) => {
                let parent = spec
                    .steps
                    .iter_mut()
                    .find(|s| s.id == after)
                    .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {after}")))?;
                parent.next.push(Next {
                    scene: None,
                    node: Some(new_id),
                    ..Default::default()
                });
                spec.steps.push(node);
            }
            None => {
                if !spec.steps.is_empty() {
                    return Err(StoreError::Invalid(vec![format!(
                        "scene `{scene_name}` 不是空场景，不能插第一个节点"
                    )]));
                }
                spec.entry = new_id;
                spec.steps.push(node);
            }
        }

        store::save_scene(&self.root, sop_name, &spec, None)?;
        self.reload();
        Ok(new_id)
    }

    /// 给节点补一条跨场景出口（指向 `scene` 的 entry），并记下来源栈操作。
    ///
    /// 已存在同一条边（`scene == target && node == None`）时**更新**它的 `op`，
    /// 不新增重复边 —— 同一条边可能先被 `>` 产生、后被 `>>` 产生。
    pub fn link_to_scene(
        &self,
        sop_name: &str,
        step_id: Uuid,
        scene: &str,
        op: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let sop = self
            .get(sop_name)
            .ok_or_else(|| StoreError::NotFound(sop_name.to_string()))?;
        let scene_name = sop
            .scene_of_step(step_id)
            .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {step_id}")))?
            .to_string();
        let mut spec = sop
            .scene(&scene_name)
            .ok_or_else(|| StoreError::NotFound(format!("scene 不存在: {scene_name}")))?
            .spec
            .clone();

        let step = spec
            .steps
            .iter_mut()
            .find(|s| s.id == step_id)
            .ok_or_else(|| StoreError::NotFound(format!("节点不存在: {step_id}")))?;
        if let Some(existing) = step
            .next
            .iter_mut()
            .find(|n| n.scene.as_deref() == Some(scene) && n.node.is_none())
        {
            existing.op = op.map(str::to_string);
        } else {
            step.next.push(Next {
                scene: Some(scene.to_string()),
                node: None,
                op: op.map(str::to_string),
            });
        }

        store::save_scene(&self.root, sop_name, &spec, None)?;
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

    /// 重命名 scene（同步改 entry_scene / extends / next.scene）。
    pub fn rename_scene(&self, sop_name: &str, old: &str, new: &str) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::rename_scene(&self.root, sop_name, old, new)?;
        self.reload();
        Ok(())
    }

    pub fn save_tool(
        &self,
        sop_name: &str,
        spec: &crate::sop::ToolSpec,
        expect_hash: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_tool(&self.root, sop_name, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn save_policy(
        &self,
        sop_name: &str,
        spec: &crate::sop::PolicySpec,
        expect_hash: Option<&str>,
    ) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::save_policy(&self.root, sop_name, spec, expect_hash)?;
        self.reload();
        Ok(())
    }

    pub fn remove_item(&self, sop_name: &str, kind: &str, name: &str) -> Result<(), StoreError> {
        let lock = self.write_lock(sop_name);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        store::remove_item(&self.root, sop_name, kind, name)?;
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
        let (reg, report) = SopRegistry::load_from("/no/such/dir/lumina-sop");
        assert!(reg.names().is_empty());
        assert!(report.is_empty());
    }

    #[test]
    fn loads_and_indexes() {
        let root = std::env::temp_dir().join("lumina-reg-sop");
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
