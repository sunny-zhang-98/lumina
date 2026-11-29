//! SOP（作业规程）—— 纯文件定义。
//!
//! 本模块当前只做**加载**：扫描 `~/.lumina/sops/`，把每个子目录的 `sop.yaml`
//! 解析、校验、放进内存。写文件 / 热重载 / 脚本工具注册 / 流程引擎接入都不在这里。
//!
//! 入口是 [`SopRegistry::load_default`]。

pub mod builtin;
pub mod load;
pub mod spec;
pub mod store;
pub mod validate;

pub use load::{load_dir, LoadFailure, LoadReport, LoadedSop, SopEntry};
pub use spec::{ModeDef, NextEdge, PolicyCase, PolicyDef, PromptSpec, SopSpec, StepNode, ToolPerm};
pub use store::{DirLock, StoreError};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// 全部已加载 SOP 的内存索引。
///
/// 设计点：读路径全部走内存，不碰磁盘。目前是只读的（加载一次），
/// 写 / 重载留给后续阶段，所以这里只暴露 `load_*` 与只读查询。
pub struct SopRegistry {
    root: PathBuf,
    sop_by_name: RwLock<HashMap<String, Arc<LoadedSop>>>,
    /// `节点 id → SOP 名`。节点 id 全局唯一时才能直接反查；
    /// 不唯一时只保留第一个，并在加载报告里告警（见 `load_report`）。
    step_index: RwLock<HashMap<Uuid, String>>,
}

impl SopRegistry {
    /// 用指定根目录建一个空注册表，不加载。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            sop_by_name: RwLock::new(HashMap::new()),
            step_index: RwLock::new(HashMap::new()),
        }
    }

    /// 用默认目录（`~/.lumina/sops/`）加载。
    ///
    /// 首次使用目录不存在时返回一个空注册表，不报错。
    pub fn load_default() -> (Self, LoadReport) {
        Self::load_from(load::default_root())
    }

    /// 从指定目录加载并建索引。
    ///
    /// 部分失败不阻止启动：好的 SOP 能用，坏的进 `report.failed`。
    /// 调用方自行决定要不要把 `failed` 打成日志 / 报给前端。
    pub fn load_from(root: impl Into<PathBuf>) -> (Self, LoadReport) {
        let root = root.into();
        let report = load_dir(&root);

        let mut by_name = HashMap::new();
        let mut step_index: HashMap<Uuid, String> = HashMap::new();
        for entry in &report {
            let Some(sop) = entry.loaded() else { continue };
            for id in &sop.order {
                // 节点 id 跨 SOP 重名不拦，只记第一个。
                step_index.entry(*id).or_insert_with(|| sop.spec.name.clone());
            }
        }
        for entry in &report {
            if let SopEntry::Ok(sop) = entry {
                by_name.insert(sop.spec.name.clone(), Arc::new(sop.as_ref().clone()));
            }
        }

        (
            Self {
                root,
                sop_by_name: RwLock::new(by_name),
                step_index: RwLock::new(step_index),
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

    /// 按节点 id 反查所属 SOP。
    pub fn get_by_step(&self, step_id: Uuid) -> Option<Arc<LoadedSop>> {
        let name = self.step_index.read().ok()?.get(&step_id).cloned()?;
        self.get(&name)
    }

    /// 按节点 id 直接拿节点定义。
    ///
    /// 引擎推进时只需要节点本身（类型 / 配置 / 下游），不必关心它属于哪个 SOP。
    pub fn node(&self, step_id: Uuid) -> Option<StepNode> {
        let sop = self.get_by_step(step_id)?;
        sop.node(step_id).cloned()
    }

    /// 已加载的 SOP 名，按字母序 —— 给前端列清单用。
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .sop_by_name
            .read()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// 已加载数量。
    pub fn len(&self) -> usize {
        self.sop_by_name.read().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 写一份 SOP 到磁盘并重建索引。
    ///
    /// `expect_hash` 见 [`store::save`]。写盘成功但重建索引失败（理论上不会，
    /// 因为 save 内部已经重新解析过）时，内存保持旧状态 —— 宁可和磁盘短暂
    /// 不一致，也不要留一份半残的索引。
    pub fn save(
        &self,
        spec: &SopSpec,
        expect_hash: Option<&str>,
    ) -> Result<(), store::StoreError> {
        let loaded = store::save(&self.root, spec, expect_hash)?;
        self.insert_loaded(loaded);
        Ok(())
    }

    /// 只改一份 SOP 的一部分，其余原样保留。
    ///
    /// 给专用接口用：调用方声明「我这次改什么」，读盘、比对指纹、校验、
    /// 写回都在 `store::update` 里完成。前端因此不需要把整份 spec 回传。
    ///
    /// `edit` 里顺手做校验，返回 `Err(错误列表)` 就整份不写盘。
    pub fn update<F>(
        &self,
        name: &str,
        expect_hash: Option<&str>,
        edit: F,
    ) -> Result<(), store::StoreError>
    where
        F: FnOnce(&mut SopSpec) -> Result<(), Vec<String>>,
    {
        let loaded = store::update(&self.root, name, expect_hash, edit)?;
        self.insert_loaded(loaded);
        Ok(())
    }

    /// 重新扫一遍整个根目录，全量替换内存索引。
    ///
    /// 返回本次扫描的报告（含失败项），由调用方打日志或报给前端。
    pub fn reload(&self) -> LoadReport {
        let report = load_dir(&self.root);
        let mut by_name = HashMap::new();
        let mut step_index: HashMap<Uuid, String> = HashMap::new();
        for entry in &report {
            let Some(sop) = entry.loaded() else { continue };
            for id in &sop.order {
                step_index.entry(*id).or_insert_with(|| sop.spec.name.clone());
            }
            by_name.insert(sop.spec.name.clone(), Arc::new(sop.clone()));
        }
        if let Ok(mut m) = self.sop_by_name.write() {
            *m = by_name;
        }
        if let Ok(mut idx) = self.step_index.write() {
            *idx = step_index;
        }
        report
    }

    /// 删一份 SOP：删目录 + 摘掉内存索引。
    pub fn remove(&self, name: &str) -> Result<(), store::StoreError> {
        store::remove(&self.root, name)?;
        if let Ok(mut m) = self.sop_by_name.write() {
            m.remove(name);
        }
        if let Ok(mut idx) = self.step_index.write() {
            idx.retain(|_, v| v != name);
        }
        Ok(())
    }

    /// 往索引里塞一份已加载的 SOP（同名覆盖）。
    fn insert_loaded(&self, sop: LoadedSop) {
        let name = sop.spec.name.clone();
        let ids: Vec<Uuid> = sop.order.clone();
        if let Ok(mut idx) = self.step_index.write() {
            // 先把这份 SOP 的旧节点摘掉，再并入新节点 —— 否则删掉的节点会残留。
            idx.retain(|_, v| v != &name);
            for id in ids {
                idx.entry(id).or_insert_with(|| name.clone());
            }
        }
        if let Ok(mut m) = self.sop_by_name.write() {
            m.insert(name, Arc::new(sop));
        }
    }

    /// 某份 SOP 当前的内容指纹，用于写前比对。
    pub fn fingerprint_of(&self, name: &str) -> Option<String> {
        self.get(name).map(|s| store::fingerprint(&s.spec))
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

    const SOP: &str = r#"
apiVersion: 1
name: alpha
prompt:
  layout: 你是助手
entry: 00000000-0000-0000-0000-000000000001
nodes:
  - id: 00000000-0000-0000-0000-000000000001
    type: user_talk
    title: 开始
    next:
      - 00000000-0000-0000-0000-000000000002
  - id: 00000000-0000-0000-0000-000000000002
    type: user_talk
    title: 结束
    next: []
"#;

    fn write_sop(dir: &Path, name: &str, yaml: &str) {
        let d = dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("sop.yaml"), yaml).unwrap();
    }

    // 测什么：目录里放一份写对的 SOP，建注册表。
    // 期望：能按名字取到它；能拿提示词；能取到起点节点；能拿节点 id 反查它属于哪个 SOP；查不存在的 id 返回 None。
    #[test]
    fn loads_and_indexes() {
        let root = std::env::temp_dir().join("lumina-reg-test-basic");
        let _ = std::fs::remove_dir_all(&root);
        write_sop(&root, "alpha", SOP);

        let (reg, report) = SopRegistry::load_from(&root);
        let failed: Vec<_> = report.iter().filter_map(|e| e.failure()).collect();
        assert!(failed.is_empty(), "{:?}", failed);
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.names(), vec!["alpha".to_string()]);

        let sop = reg.get("alpha").unwrap();
        assert_eq!(sop.spec.prompt.layout, "你是助手");
        assert_eq!(sop.entry().title, "开始");

        // 反查
        let by_step = reg.get_by_step(Uuid::from_u128(2)).unwrap();
        assert_eq!(by_step.spec.name, "alpha");
        assert!(reg.get_by_step(Uuid::from_u128(404)).is_none());
    }

    // 测什么：从一个根本不存在、从没创建过的目录加载。
    // 期望：得到一个空注册表，不报错。首次使用就是这个状态。
    #[test]
    fn missing_root_yields_empty_registry() {
        let (reg, report) = SopRegistry::load_from("/no/such/dir/lumina");
        assert!(reg.is_empty());
        assert!(report.is_empty(), "目录不存在不应产生任何项");
    }

    // 测什么：目录里同时放一份好的和一份坏的。
    // 期望：好的照样能用，坏的单独报错。不能因为一份坏文件就把整个软件拖垮。
    #[test]
    fn bad_sop_does_not_block_good_one() {
        let root = std::env::temp_dir().join("lumina-reg-test-partial");
        let _ = std::fs::remove_dir_all(&root);
        write_sop(&root, "alpha", SOP);
        write_sop(&root, "broken", "apiVersion: [
");

        let (reg, report) = SopRegistry::load_from(&root);
        assert_eq!(reg.len(), 1, "好的应当能用");
        let failed = report.iter().filter(|e| e.failure().is_some()).count();
        assert_eq!(failed, 1, "坏的应当报错");
    }
}
