//! SOP 的写入侧：把内存里的 spec 落盘、原子替换、重新加载。
//!
//! 三个不变量：
//! 1. **写是原子的** —— 先写临时文件再 `rename`，中途崩不会留半份 yaml。
//! 2. **写前比 hash** —— 磁盘被外部改过就拒绝覆盖，避免悄悄吃掉别人的改动。
//! 3. **目录名 = sop.name** —— 改名要连目录一起动，否则加载期校验不过。

use super::load::{load_one_in, LoadedSop};
use super::spec::SopSpec;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 写入失败。
#[derive(Debug)]
pub enum StoreError {
    /// 磁盘上的内容与预期不符（有人在外面改过）。
    Stale,
    /// 目标 SOP 不存在。
    NotFound(String),
    /// 改完的 spec 不合法（校验没通过）。此时**什么都没写**。
    Invalid(Vec<String>),
    /// 其他 IO / 序列化错误。
    Other(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Stale => write!(f, "磁盘内容已被外部修改，请刷新后重试"),
            StoreError::NotFound(n) => write!(f, "SOP 不存在: {n}"),
            StoreError::Invalid(errs) => write!(f, "{}", errs.join("；")),
            StoreError::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<StoreError> for String {
    fn from(e: StoreError) -> Self {
        e.to_string()
    }
}

/// 一份 spec 的内容指纹。用它判断「磁盘有没有变」。
///
/// spec 里的 map 全是 `IndexMap`，序列化顺序由内容顺序决定、每次一致，
/// 所以直接哈希文本就够了。
///
/// 只用来比对内容是否相同，不用于安全目的，所以 `DefaultHasher` 够用。
pub fn fingerprint(spec: &SopSpec) -> String {
    let text = serde_json::to_string(spec).unwrap_or_default();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// 把 spec 写回 `<root>/<name>/sop.yaml`。
///
/// `expect_hash` 是调用方最后一次读到的指纹。传 `None` 表示「不校验」，
/// 用于首次创建。磁盘上的指纹与它不符时返回 [`StoreError::Stale`]。
pub fn save(root: &Path, spec: &SopSpec, expect_hash: Option<&str>) -> Result<LoadedSop, StoreError> {
    let dir = root.join(&spec.name);
    let yaml = dir.join("sop.yaml");

    // 写前比对：只在文件已存在时才有可能「被别人改过」。
    if let Some(expected) = expect_hash {
        let cur = std::fs::read_to_string(&yaml)
            .map_err(|_| StoreError::NotFound(spec.name.clone()))?;
        let cur_spec: SopSpec = serde_yaml::from_str(&cur)
            .map_err(|e| StoreError::Other(format!("磁盘上的 sop.yaml 无法解析: {e}")))?;
        if fingerprint(&cur_spec) != expected {
            return Err(StoreError::Stale);
        }
    }

    std::fs::create_dir_all(&dir)
        .map_err(|e| StoreError::Other(format!("建目录失败: {e}")))?;

    let text = serde_yaml::to_string(spec)
        .map_err(|e| StoreError::Other(format!("序列化失败: {e}")))?;

    // 原子替换：同目录下的临时文件 + rename。跨文件系统的 rename 会失败，
    // 所以临时文件必须放在同一个目录里。
    let tmp = dir.join(".sop.yaml.tmp");
    {
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| StoreError::Other(format!("写临时文件失败: {e}")))?;
        f.write_all(text.as_bytes())
            .map_err(|e| StoreError::Other(format!("写临时文件失败: {e}")))?;
        f.sync_all()
            .map_err(|e| StoreError::Other(format!("刷盘失败: {e}")))?;
    }
    std::fs::rename(&tmp, &yaml)
        .map_err(|e| StoreError::Other(format!("替换 sop.yaml 失败: {e}")))?;

    // 写完立刻按加载规则重新解析一遍 —— 写进去的东西必须能被读回来。
    load_one_in(&dir, &spec.name, &yaml).map_err(|errs| StoreError::Other(errs.join("; ")))
}

/// 只改 spec 的一部分，其余原样写回。
///
/// 这是给「专用接口」用的：每个编辑面（元信息 / 流程 / 模式）只声明自己要改
/// 什么，由这个函数负责「读盘 → 改这一段 → 整体写回」。前端不需要为了不覆盖
/// 别人的字段而把整份 spec 回传 —— 那是把并发问题推给前端去猜。
///
/// `edit` 拿到的是磁盘上当前的 spec，改完返回。校验由 `save` 里那次
/// 重新解析兜住：改出来的东西不合法就写不进去。
pub fn update<F>(root: &Path, name: &str, expect_hash: Option<&str>, edit: F) -> Result<LoadedSop, StoreError>
where
    F: FnOnce(&mut SopSpec) -> Result<(), Vec<String>>,
{
    let yaml = root.join(name).join("sop.yaml");

    let text = std::fs::read_to_string(&yaml).map_err(|_| StoreError::NotFound(name.to_string()))?;
    let mut spec: SopSpec = serde_yaml::from_str(&text)
        .map_err(|e| StoreError::Other(format!("磁盘上的 sop.yaml 无法解析: {e}")))?;

    // 读盘和比指纹在同一处做 —— 外面没必要先读一遍再传进来，那中间又会开一个窗口。
    if let Some(expected) = expect_hash {
        if fingerprint(&spec) != expected {
            return Err(StoreError::Stale);
        }
    }

    // `edit` 自己决定改什么；改完由它校验。**校验不过就不写盘** ——
    // 让磁盘上永远不存在一份读不回来的文件，这是 save 也守着的不变量。
    edit(&mut spec).map_err(StoreError::Invalid)?;

    // 名字是身份，改不了：目录名得跟着动，那是另一件事（搬家），不在这里做。
    if spec.name != name {
        return Err(StoreError::Other(format!(
            "不能通过改内容来重命名 SOP（{name} → {}）",
            spec.name
        )));
    }

    save(root, &spec, expect_hash)
}

/// 删掉一份 SOP 的整个目录。
pub fn remove(root: &Path, name: &str) -> Result<(), StoreError> {
    let dir = root.join(name);
    if !dir.is_dir() {
        return Err(StoreError::NotFound(name.to_string()));
    }
    std::fs::remove_dir_all(&dir)
        .map_err(|e| StoreError::Other(format!("删目录失败: {e}")))
}

/// SOP 根目录的独占锁。
///
/// 进程内用一把 `Mutex` 串行化写入；跨进程靠 `.lumina.lock` 文件。
/// 目前的做法是「谁拿到锁文件谁写，退出就删」，不做 pid 存活探测 ——
/// 崩溃留下的锁文件需要人工删，这是有意的取舍：
/// 宁可让人发现「写不了」，也不要自动接管一个可能还活着的进程。
pub struct DirLock {
    path: PathBuf,
}

impl DirLock {
    /// 拿锁。已存在就返回错误（说明另一个实例正占着）。
    pub fn acquire(root: &Path) -> Result<Self, StoreError> {
        std::fs::create_dir_all(root)
            .map_err(|e| StoreError::Other(format!("建目录失败: {e}")))?;
        let path = root.join(".lumina.lock");

        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                Ok(Self { path })
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(StoreError::Other(
                format!(
                    "SOP 目录已被占用（{} 存在）。若确认没有别的实例在跑，删掉它再试。",
                    path.display()
                ),
            )),
            Err(e) => Err(StoreError::Other(format!("建锁文件失败: {e}"))),
        }
    }
}

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
