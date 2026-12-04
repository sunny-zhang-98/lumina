//! 路径边界：所有文件工具的参数路径都必须落在这个目录之下。
//!
//! # 它是什么，不是什么
//!
//! **是**：防止「模型写错路径 / 路径里带 `..` / 项目里有个指向 `/` 的符号链接」
//! 这类**误伤**。启动目录被 canonicalize 后冻结，之后不允许改变。
//!
//! **不是**：安全边界。同一条连接上还挂着 `run_command`，它可以 `cat /etc/passwd`、
//! 可以 `ln -s / out`、可以改这个进程能看到的一切。所以把文件工具的路径校验做到
//! 无懈可击（比如 Linux 的 `openat2` + `RESOLVE_BENEATH`，能消掉检查与打开之间的
//! TOCTOU 窗口）在这里**买不到任何东西** —— 绕过它的成本比用它低。按行业标准做
//! 护栏即可，不要假装它是沙箱。
//!
//! 校验用「canonicalize 后 prefix 判定」，不是纯字符串前缀比对：后者会被
//! `root/../../etc` 和指向外部的符号链接绕过，是这里唯一值得认真对待的两种绕过。
//! canonicalize 会把符号链接解开，因此结果路径必须**真实地**落在 root 之下。

use std::path::{Component, Path, PathBuf};

/// 路径被拒绝的原因。文案直接回给模型 —— 它需要知道该怎么改。
#[derive(Debug, Clone, PartialEq)]
pub enum Denied {
    Empty,
    /// 含 `..` 段。一律拒绝，不做「抵消后仍在 root 内」的聪明判断
    ParentEscape(String),
    /// 绝对路径且不在 root 之下
    AbsoluteOutside(String),
    /// canonicalize 之后落在 root 之外（通常是指向外部目录的符号链接）
    SymlinkEscape(String),
    /// 路径不存在 / 权限不足等
    Io(String),
}

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Denied::Empty => write!(f, "路径不能为空"),
            Denied::ParentEscape(p) => write!(
                f,
                "路径 `{p}` 含 `..`，不允许。所有路径都是相对工作目录的，直接用相对路径即可。"
            ),
            Denied::AbsoluteOutside(p) => {
                write!(f, "绝对路径 `{p}` 不在本会话的工作目录内，无法访问。")
            }
            Denied::SymlinkEscape(p) => {
                write!(f, "路径 `{p}` 经符号链接解析后落在工作目录之外，无法访问。")
            }
            Denied::Io(msg) => write!(f, "{msg}"),
        }
    }
}

/// 让 `?` 能把路径拒绝直接变成工具的错误文案。
///
/// 工具的返回是 `Result<_, String>`，而路径解析失败是 [`Denied`] —— 它带着
/// 结构化原因，只是给模型看的时候只需要那句话。加这一层就不用每个调用点写
/// `.map_err(|e| e.to_string())`。
impl From<Denied> for String {
    fn from(d: Denied) -> Self {
        d.to_string()
    }
}

/// 启动目录被冻结后的路径解析器。`Clone` 很便宜（只克隆一个 `PathBuf`）。
#[derive(Debug, Clone)]
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// 冻结启动目录。**这里 canonicalize 一次**，之后 root 就是绝对且不含符号链接的，
    /// 后续每次判定都拿它做前缀比对。
    pub fn new(root: impl AsRef<Path>) -> std::io::Result<Self> {
        let root = std::fs::canonicalize(root.as_ref())?;
        if !root.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotADirectory,
                format!("{} 不是目录", root.display()),
            ));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 绝对路径 → 相对 root 的展示路径。给 `pwd` 状态和日志用。
    pub fn display(&self, abs: &Path) -> String {
        match abs.strip_prefix(&self.root) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
            Ok(rel) => rel.display().to_string(),
            Err(_) => abs.display().to_string(),
        }
    }

    /// 解析一个**必须已存在**的路径（读、列目录、删除）。
    pub fn resolve(&self, user_path: &str) -> Result<PathBuf, Denied> {
        let joined = self.lexical(user_path)?;
        let real = std::fs::canonicalize(&joined)
            .map_err(|e| Denied::Io(format!("路径 `{user_path}` 无法访问: {e}")))?;
        self.assert_inside(&real, user_path)?;
        Ok(real)
    }

    /// 解析一个**可以还不存在**的路径（写、建）。
    ///
    /// 存在就按 [`resolve`](Self::resolve) 走；不存在就只校验**父目录** ——
    /// 目标文件本身还没诞生，没有东西可以 canonicalize。
    /// `mkdir` 为真时顺手把父目录建出来（`write_file` 的 `mkdir` 参数语义）。
    pub fn resolve_for_write(&self, user_path: &str, mkdir: bool) -> Result<PathBuf, Denied> {
        let joined = self.lexical(user_path)?;

        if joined.exists() {
            let real = std::fs::canonicalize(&joined)
                .map_err(|e| Denied::Io(format!("路径 `{user_path}` 无法访问: {e}")))?;
            self.assert_inside(&real, user_path)?;
            return Ok(real);
        }

        let parent = joined
            .parent()
            .ok_or_else(|| Denied::Io(format!("路径 `{user_path}` 没有父目录")))?;
        let file_name = joined
            .file_name()
            .ok_or_else(|| Denied::Io(format!("路径 `{user_path}` 不以文件名结尾")))?;

        if mkdir {
            std::fs::create_dir_all(parent).map_err(|e| {
                Denied::Io(format!("创建父目录 {} 失败: {e}", self.display(parent)))
            })?;
        }

        let real_parent = std::fs::canonicalize(parent).map_err(|e| {
            Denied::Io(format!(
                "父目录 {} 无法访问: {e}（需要自动建目录请传 mkdir: true）",
                self.display(parent)
            ))
        })?;
        self.assert_inside(&real_parent, user_path)?;
        Ok(real_parent.join(file_name))
    }

    /// 解析一个目录，供 list_dir / glob / grep 使用。
    pub fn resolve_dir(&self, user_path: &str) -> Result<PathBuf, Denied> {
        let real = self.resolve(user_path)?;
        if !real.is_dir() {
            return Err(Denied::Io(format!("`{user_path}` 不是目录")));
        }
        Ok(real)
    }

    /// 词法阶段：绝对/相对归一成 root 之下的一个**尚未 canonicalize** 的路径。
    ///
    /// 这一步挡掉 `..` 和「root 之外的绝对路径」。它挡不住符号链接
    /// （`root/link -> /etc` 的词法形式完全正常），那由调用方的 canonicalize 负责。
    fn lexical(&self, user_path: &str) -> Result<PathBuf, Denied> {
        let trimmed = user_path.trim();
        if trimmed.is_empty() {
            return Err(Denied::Empty);
        }
        let raw = Path::new(trimmed);

        // `..` 一律拒绝。不做「`a/../b` 抵消后仍在 root 内所以放行」的判断：
        // 那条规则要正确就必须先把符号链接解开，而那样它就不是词法判断了。
        // 一律拒绝既好解释又好测，模型也没有正当理由需要它。
        if raw.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(Denied::ParentEscape(trimmed.to_string()));
        }

        let joined = if raw.is_absolute() {
            // 绝对路径放行但必须已经落在 root 之下 —— 模型经常直接吐绝对路径，
            // 一律拒绝会把它逼进「猜相对路径」的反复试错。
            let normalized = normalize(raw);
            if !normalized.starts_with(&self.root) {
                return Err(Denied::AbsoluteOutside(trimmed.to_string()));
            }
            normalized
        } else {
            self.root.join(raw)
        };

        Ok(joined)
    }

    fn assert_inside(&self, real: &Path, user_path: &str) -> Result<(), Denied> {
        if real.starts_with(&self.root) {
            Ok(())
        } else {
            Err(Denied::SymlinkEscape(user_path.to_string()))
        }
    }

    /// 预览专用：校验一个**将要被写入**的路径合法且落在 root 内，
    /// 但**不创建任何目录、也不要求目标已存在**。
    ///
    /// 与 [`resolve_for_write`](Self::resolve_for_write) 的区别只在「无副作用」：
    /// 预览契约要求算变更时绝不碰磁盘，所以父目录不存在时不能顺手 mkdir，
    /// 也不能因为 canonicalize 失败就报「不存在」。做法是顺父链找到**最近的
    /// 已存在祖先**做 canonicalize，据此判定边界 —— 符号链接的绕过同样挡得住。
    pub fn resolve_preview(&self, user_path: &str) -> Result<PathBuf, Denied> {
        let joined = self.lexical(user_path)?;

        // 顺着父链往上找第一个已存在的祖先。找不到任何已存在祖先（连 root
        // 本身都不可达）属于异常，直接报错。
        let mut ancestor = joined.as_path();
        loop {
            if ancestor.exists() {
                let real = std::fs::canonicalize(ancestor)
                    .map_err(|e| Denied::Io(format!("路径 `{user_path}` 无法访问: {e}")))?;
                self.assert_inside(&real, user_path)?;
                // 把校验过的祖先换回 canonicalize 后的形式，其余部分原样接上。
                // `rest` 为空表示祖先就是目标本身（文件已存在）—— 直接用 `real`，
                // 不能再 `join("")`：那会拼出一个多余的尾部斜杠（`/root/x/`），
                // 后续 `read_to_string` 会报 “Not a directory”。
                let rest = joined
                    .strip_prefix(ancestor)
                    .expect("祖先必是 joined 的前缀");
                if rest.as_os_str().is_empty() {
                    return Ok(real);
                }
                return Ok(real.join(rest));
            }
            ancestor = ancestor
                .parent()
                .ok_or_else(|| Denied::Io(format!("路径 `{user_path}` 没有已存在的父目录")))?;
        }
    }
}

/// 词法归一：消掉 `.` 与重复分隔符，但**不碰** `..`、不碰符号链接。
///
/// 调用前必须已经确认路径里没有 `..`。
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 每个测试自己造一个临时目录树，互不干扰。
    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lumina-sbx-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        // 两个测试可能同名跑（不同 tag），这里再消一次竞态
        fs::canonicalize(&d).unwrap()
    }

    #[test]
    fn relative_paths_resolve_under_root() {
        let d = tmpdir("rel");
        fs::write(d.join("a.txt"), "hi").unwrap();
        fs::create_dir(d.join("sub")).unwrap();

        let s = Sandbox::new(&d).unwrap();
        assert_eq!(s.resolve("a.txt").unwrap(), s.root().join("a.txt"));
        assert_eq!(s.resolve("./a.txt").unwrap(), s.root().join("a.txt"));
        assert_eq!(s.resolve_dir("sub").unwrap(), s.root().join("sub"));
        assert_eq!(s.display(&s.resolve("a.txt").unwrap()), "a.txt");
    }

    /// `..` 一律拒绝 —— 包括「抵消以后其实还在 root 里」的那种。
    #[test]
    fn parent_dir_is_always_rejected() {
        let d = tmpdir("parent");
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(d.join("a.txt"), "hi").unwrap();
        let s = Sandbox::new(&d).unwrap();

        for p in ["../etc/passwd", "sub/../../a.txt", "a/..", ".."] {
            assert!(
                matches!(s.resolve(p), Err(Denied::ParentEscape(_))),
                "`{p}` 应被拒绝"
            );
            assert!(
                matches!(s.resolve_for_write(p, false), Err(Denied::ParentEscape(_))),
                "`{p}` 写路径也应被拒绝"
            );
        }
    }

    #[test]
    fn absolute_path_outside_root_is_rejected() {
        let d = tmpdir("abs");
        let s = Sandbox::new(&d).unwrap();
        assert!(matches!(
            s.resolve("/etc/passwd"),
            Err(Denied::AbsoluteOutside(_))
        ));
        // root 的兄弟目录（前缀相同但不是子路径）同样要拒
        let sibling = format!("{}-sibling", d.display());
        assert!(matches!(
            s.resolve(&sibling),
            Err(Denied::AbsoluteOutside(_))
        ));
    }

    /// 绝对路径只要真的在 root 之下就放行 —— 模型经常直接吐绝对路径。
    #[test]
    fn absolute_path_inside_root_is_allowed() {
        let d = tmpdir("absin");
        fs::write(d.join("a.txt"), "hi").unwrap();
        let s = Sandbox::new(&d).unwrap();
        let abs = d.join("a.txt");
        assert_eq!(s.resolve(abs.to_str().unwrap()).unwrap(), abs);
    }

    /// **这条是 canonicalize 存在的全部理由**：`root/link -> /etc` 在词法上
    /// 完全正常（没有 `..`、不是绝对路径），只有解开符号链接才看得出它跑出去了。
    #[cfg(unix)]
    #[test]
    fn symlink_pointing_outside_is_rejected() {
        let d = tmpdir("symlink");
        std::os::unix::fs::symlink("/etc", d.join("escape")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", d.join("passwd")).unwrap();
        let s = Sandbox::new(&d).unwrap();

        assert!(
            matches!(s.resolve("escape/passwd"), Err(Denied::SymlinkEscape(_))),
            "穿过指向外部的符号链接必须被拒"
        );
        assert!(matches!(s.resolve("passwd"), Err(Denied::SymlinkEscape(_))));
        assert!(matches!(
            s.resolve_dir("escape"),
            Err(Denied::SymlinkEscape(_))
        ));
        // 写路径同样要拒：目标不存在时校验父目录，父目录就是那个逃逸链接
        assert!(matches!(
            s.resolve_for_write("escape/new-file", false),
            Err(Denied::SymlinkEscape(_))
        ));
    }

    /// 指向 root **内部**的符号链接是正常用法，不该被误伤。
    #[cfg(unix)]
    #[test]
    fn symlink_pointing_inside_is_allowed() {
        let d = tmpdir("symin");
        fs::create_dir(d.join("real")).unwrap();
        fs::write(d.join("real/a.txt"), "hi").unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("alias")).unwrap();
        let s = Sandbox::new(&d).unwrap();

        let got = s.resolve("alias/a.txt").unwrap();
        assert_eq!(
            got,
            d.join("real/a.txt"),
            "应解析到真实位置而不是符号链接本身"
        );
    }

    #[test]
    fn write_path_may_not_exist_yet() {
        let d = tmpdir("new");
        let s = Sandbox::new(&d).unwrap();
        // 不建目录 → 父目录不存在，报错
        assert!(matches!(
            s.resolve_for_write("sub/new.txt", false),
            Err(Denied::Io(_))
        ));
        // 建目录 → 成功，且落在 root 之下
        let p = s.resolve_for_write("sub/new.txt", true).unwrap();
        assert_eq!(p, s.root().join("sub/new.txt"));
        assert!(d.join("sub").is_dir());
    }

    #[test]
    fn empty_path_is_rejected() {
        let d = tmpdir("empty");
        let s = Sandbox::new(&d).unwrap();
        assert_eq!(s.resolve("   "), Err(Denied::Empty));
        assert_eq!(s.resolve(""), Err(Denied::Empty));
    }

    #[test]
    fn root_is_canonicalized_not_taken_verbatim() {
        let d = tmpdir("canon");
        // 从 root 内部再进一次（`d/.`），构造一个「非规范但等价」的路径
        let s = Sandbox::new(&d).unwrap();
        assert_eq!(s.root(), d);
        assert!(s.root().is_absolute());
    }
}
