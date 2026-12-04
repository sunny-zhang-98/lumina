//! 从 `~/.lumina/sops/` 加载全部 SOP。
//!
//! 只负责「扫目录 → 读 yaml → 校验 → 建内存结构」。
//! 不写文件、不热重载、不碰 DB、不注册脚本工具。

use super::spec::SopSpec;
use super::validate;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// 一份已加载并通过校验的 SOP。
#[derive(Debug, Clone)]
pub struct LoadedSop {
    pub spec: SopSpec,
    /// 这个 SOP 所在目录（绝对路径）。
    pub root: PathBuf,
    /// `id → 节点`，读的时候不必再线性扫 `spec.nodes`。
    pub nodes: HashMap<Uuid, super::spec::StepNode>,
    /// `id → 节点在 spec.nodes 里的下标`，需要按声明顺序遍历时用。
    pub order: Vec<Uuid>,
}

impl LoadedSop {
    /// 按 id 取节点。
    pub fn node(&self, id: Uuid) -> Option<&super::spec::StepNode> {
        self.nodes.get(&id)
    }

    /// 起点节点。加载时已校验过 `entry` 存在，所以这里是 `unwrap` 的。
    pub fn entry(&self) -> &super::spec::StepNode {
        self.nodes
            .get(&self.spec.entry)
            .expect("entry 已在加载期校验存在")
    }
}

/// 单个 SOP 的加载失败。
#[derive(Debug)]
pub struct LoadFailure {
    /// 目录名（拿不到时用路径显示）。
    pub name: String,
    pub path: PathBuf,
    /// 全部错误，一次报完。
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

/// 一次扫描里的一项 —— 要么加载成功，要么失败。
///
/// 成功和失败放在同一个列表里，调用方（比如列表接口）直接遍历即可，
/// 不用再去拼两份数据。
#[derive(Debug)]
pub enum SopEntry {
    /// 加载并通过校验。
    Ok(Box<LoadedSop>),
    /// 加载或校验失败。`name` 是目录名（或根目录路径）。
    Failed(LoadFailure),
}

impl SopEntry {
    /// 名字。成功用 `spec.name`，失败用目录名。
    pub fn name(&self) -> &str {
        match self {
            SopEntry::Ok(s) => &s.spec.name,
            SopEntry::Failed(f) => &f.name,
        }
    }

    /// 成功的就是 `Some`。
    pub fn loaded(&self) -> Option<&LoadedSop> {
        match self {
            SopEntry::Ok(s) => Some(s),
            SopEntry::Failed(_) => None,
        }
    }

    /// 失败的就是 `Some`。
    pub fn failure(&self) -> Option<&LoadFailure> {
        match self {
            SopEntry::Ok(_) => None,
            SopEntry::Failed(f) => Some(f),
        }
    }
}

/// 一次全量扫描的结果：一个列表，成功和失败都在里面。
///
/// 部分失败不影响其他：能加载的都加载，坏的作为 `Failed` 项并列出现。
pub type LoadReport = Vec<SopEntry>;

/// 默认 SOP 根目录：`~/.lumina/sops/`。
///
/// 取不到 home 就退回 `./.lumina/sops`，不 panic。
pub fn default_root() -> PathBuf {
    home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".lumina")
        .join("sops")
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 扫一个根目录，加载里面所有 SOP。
///
/// 目录不存在不报错，返回空结果——首次使用时本来就没有这个目录。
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

    // 已占用的名字 -> 目录，用来查重。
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
            // 子目录里没 sop.yaml 就跳过。可能是 assets、备份目录。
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

    // 按名字排序：成功与失败混在一起，前端不用管顺序。
    entries.sort_by(|a, b| a.name().cmp(b.name()));
    entries
}

/// 读一个 SOP 目录并校验。
///
/// 同时供写入侧使用：写完立刻调它验证「写进去的能被读回来」。
pub fn load_one_in(dir: &Path, dir_name: &str, yaml: &Path) -> Result<LoadedSop, Vec<String>> {
    load_one(dir, dir_name, yaml)
}

/// 读一个 SOP 目录并校验。
fn load_one(dir: &Path, dir_name: &str, yaml: &Path) -> Result<LoadedSop, Vec<String>> {
    let text = std::fs::read_to_string(yaml)
        .map_err(|e| vec![format!("读取 {} 失败: {e}", yaml.display())])?;

    let spec: SopSpec = serde_yaml::from_str(&text).map_err(|e| {
        // yaml 语法错时没法继续，但把行号带出来。
        vec![format!("sop.yaml 解析失败: {e}")]
    })?;

    let errs = validate::validate(&spec, dir_name);
    if !errs.is_empty() {
        return Err(errs);
    }

    let nodes: HashMap<Uuid, super::spec::StepNode> =
        spec.nodes.iter().map(|n| (n.id, n.clone())).collect();

    let order = spec.nodes.iter().map(|n| n.id).collect();

    Ok(LoadedSop {
        spec,
        root: dir.to_path_buf(),
        nodes,
        order,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 在临时目录里铺一份 SOP，返回根目录（已存在）。
    fn scaffold(name: &str, yaml: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "lumina-sop-test-{}-{:?}",
            name,
            std::thread::current().id()
        ));
        let dir = base.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = std::fs::File::create(dir.join("sop.yaml")).unwrap();
        f.write_all(yaml.as_bytes()).unwrap();
        base
    }

    const GOOD: &str = r#"
apiVersion: 1
name: demo
title: 演示
prompt:
  layout: 你是助手
entry: 00000000-0000-0000-0000-000000000001
nodes:
  - id: 00000000-0000-0000-0000-000000000001
    type: user_talk
    title: 开始
    config:
      content: 你好
    next:
      - 00000000-0000-0000-0000-000000000002
  - id: 00000000-0000-0000-0000-000000000002
    type: user_talk
    title: 结束
    next: []
"#;

    // 测什么：往目录里放一份完整的、写对了的 sop.yaml，走一次加载。
    // 期望：不报错，拿到 SOP；节点顺序对、起点找得到、连线也读到了。
    #[test]
    fn loads_good_sop() {
        let root = scaffold("demo", GOOD);
        let report = load_dir(&root);
        assert!(
            report.iter().all(|e| e.failure().is_none()),
            "不应失败: {:?}",
            report
        );
        let sop = report
            .iter()
            .find_map(|e| e.loaded())
            .expect("应当加载到 demo");
        assert_eq!(sop.order.len(), 2);
        assert_eq!(sop.entry().title, "开始");
        assert_eq!(sop.node(Uuid::from_u128(1)).unwrap().next.len(), 1);
    }

    // 测什么：第一次使用，~/.lumina/sops/ 这个目录压根还没建。
    // 期望：不报错，返回空结果。因为「还没用过」不是错误。
    #[test]
    fn missing_dir_is_not_an_error() {
        let report = load_dir(Path::new("/definitely/not/here/xyz"));
        assert!(report.is_empty(), "目录不存在不应产生任何项");
    }

    // 测什么：根目录下有个子目录，但它里面没有 sop.yaml（比如是 assets 或备份目录）。
    // 期望：直接跳过，既不加载也不报错。
    #[test]
    fn subdir_without_sop_yaml_is_skipped() {
        let root = std::env::temp_dir().join("lumina-sop-test-skip");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let report = load_dir(&root);
        assert!(report.is_empty());
    }

    // 测什么：sop.yaml 的 yaml 语法本身就是坏的（括号没闭合）。
    // 期望：报「解析失败」，并且拿不到 SOP。
    #[test]
    fn bad_yaml_reports_error() {
        let root = scaffold("broken", "apiVersion: [1\n");
        let report = load_dir(&root);
        assert!(report.iter().all(|e| e.loaded().is_none()));
        let failed: Vec<_> = report.iter().filter_map(|e| e.failure()).collect();
        assert_eq!(failed.len(), 1);
        assert!(failed[0].errors[0].contains("解析失败"));
    }

    // 测什么：yaml 语法没问题，但内容不合格（目录名跟 name 不一致、起点节点不存在）。
    // 期望：报错，而且一次报出多条。
    #[test]
    fn validation_errors_are_collected() {
        // name 与目录名不符 + entry 不存在：应当一次报两条。
        let yaml = r#"
apiVersion: 1
name: other
prompt:
  layout: hi
entry: 00000000-0000-0000-0000-0000000000ff
nodes:
  - id: 00000000-0000-0000-0000-000000000001
    type: user_talk
    next: []
"#;
        let root = scaffold("demo2", yaml);
        let report = load_dir(&root);
        let failed: Vec<_> = report.iter().filter_map(|e| e.failure()).collect();
        assert_eq!(failed.len(), 1);
        assert!(
            failed[0].errors.len() >= 2,
            "应当多条: {:?}",
            failed[0].errors
        );
    }

    // 测什么：连线只写一个纯 id，不带 { target, label } 那层包装。
    // 期望：也能正确读出来。验证两种写法都支持，省得每次都写这么啰嗦。
    #[test]
    fn bare_uuid_edge_works() {
        let yaml = r#"
apiVersion: 1
name: bare
prompt:
  layout: hi
entry: 00000000-0000-0000-0000-000000000001
nodes:
  - id: 00000000-0000-0000-0000-000000000001
    type: send_command
    config:
      content: hi
    next:
      - 00000000-0000-0000-0000-000000000002
  - id: 00000000-0000-0000-0000-000000000002
    type: user_talk
    next: []
"#;
        let root = scaffold("bare", yaml);
        let report = load_dir(&root);
        assert!(
            report.iter().all(|e| e.failure().is_none()),
            "不应失败: {:?}",
            report
        );
        let sop = report.iter().find_map(|e| e.loaded()).unwrap();
        assert_eq!(
            sop.node(Uuid::from_u128(1)).unwrap().next[0],
            Uuid::from_u128(2)
        );
    }
}
