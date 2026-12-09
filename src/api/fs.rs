//! 目录浏览器：给「选工作目录」那个下拉框用。
//!
//! # 为什么不复用 `fs.list_dir`
//!
//! 那个工具是给**模型**用的，路径被沙箱限制在会话的工作目录里 —— 而选工作目录
//! 的时候恰恰还没有工作目录，它自己就套住了。所以这里要一条独立的、**不受沙箱
//! 限制**的只读通路。
//!
//! # 边界在哪
//!
//! 只列目录，不读文件内容、不写、不删。多出来的信息只有「有哪些子目录」和
//! 「这些名字叫什么」—— 这在一个本机桌面应用里不算越权：用户本来就能在文件
//! 管理器里看到同样的东西。真正的控制手段是**工具调用时的沙箱**，那里卡死
//! 会话的工作目录，不受这条通路影响。

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 一次最多返回多少个子目录。超出的截断并如实告知 —— 静默截断会让用户
/// 以为「目录就这么几个」。
const MAX_ENTRIES: usize = 500;

/// GET /api/fs/list?path=… — 列出一个目录下的子目录。
///
/// `path` 省略时给 home 目录（前端首次打开浏览器时的起点）。
///
/// 只列目录：这个接口唯一的用途是选工作目录，把文件也列出来只会让列表变长。
/// 想两样都看的地方请用 `fs.list_dir` 工具。
pub(crate) async fn list_dirs(
    axum::extract::Query(q): axum::extract::Query<ListQuery>,
) -> Result<axum::Json<Value>, String> {
    let path = match q.path.filter(|s| !s.trim().is_empty()) {
        Some(p) => PathBuf::from(p),
        None => home_dir().ok_or_else(|| "没有 home 目录，请显式传 path".to_string())?,
    };

    // 允许用户输入 `~/xxx`：手敲路径时它是最自然的写法，不展开的话会变成
    // 一个叫 `~` 的相对路径（cwd 下），报出来的错与用户意图毫不相干。
    let path = expand_tilde(&path);

    if !path.is_dir() {
        return Err(format!("`{}` 不是一个存在的目录", path.display()));
    }

    // canonicalize 一次：这样返回的 `path` 和 `parent` 前后自洽 ——
    // 不 canonicalize 的话，从符号链接目录点「上一层」会跳到一个文字上
    // 相关、实际不相干的位置，用户点几下就迷路了。
    let path =
        std::fs::canonicalize(&path).map_err(|e| format!("`{}` 无法访问: {e}", path.display()))?;

    let mut dirs: Vec<Value> = Vec::new();
    let mut truncated = false;
    let entries = std::fs::read_dir(&path).map_err(|e| format!("读取目录失败: {e}"))?;
    for entry in entries {
        // 单个条目读失败（权限不足、跑到一半被删）就跳过：
        // 一个坏条目不该让整个目录都打不开。
        let Ok(entry) = entry else { continue };
        let is_dir = entry
            .file_type()
            .map(|t| {
                // 符号链接指向目录时也算目录 —— 用户选的是一个「能进去的位置」，
                // 链接本身是不是目录不重要。
                if t.is_symlink() {
                    entry.path().is_dir()
                } else {
                    t.is_dir()
                }
            })
            .unwrap_or(false);
        if !is_dir {
            continue;
        }
        if dirs.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        // 隐藏目录也列出来：`.config`、`.ssh` 是用户真切会选的工作目录，
        // 藏起来等于让人以为它们不存在。
        dirs.push(json!({
            "name": name,
            "path": entry.path().to_string_lossy(),
        }));
    }

    // 按名字排序，而不是按 inode / 目录顺序 —— 后者在不同文件系统上完全没规律，
    // 每次刷新顺序都可能不一样。
    dirs.sort_by(|a, b| {
        let (x, y) = (
            a["name"].as_str().unwrap_or(""),
            b["name"].as_str().unwrap_or(""),
        );
        x.to_lowercase().cmp(&y.to_lowercase())
    });

    Ok(axum::Json(json!({
        "path": path.to_string_lossy(),
        // 上一级；已在根目录时为 null，前端据此禁用「上一层」按钮。
        "parent": path.parent().map(|p| p.to_string_lossy().to_string()),
        "home": home_dir().map(|p| p.to_string_lossy().to_string()),
        "dirs": dirs,
        "truncated": truncated,
    })))
}

/// 最近用过的目录最多给几个。再多也翻不到，反而把常用的挤出视野。
const RECENT_LIMIT: u64 = 12;

/// GET /api/fs/recent — 最近用过的工作目录，按最近活动倒序；没有时 `[]`。
pub(crate) async fn recent_dirs(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::AppState>>,
) -> Result<axum::Json<Value>, String> {
    let rows = crate::repositories::session::SessionRepository::recent_workspaces(
        &state.sea_db,
        RECENT_LIMIT,
    )
    .await
    .map_err(|e| format!("db: {e}"))?;

    Ok(axum::Json(json!(keep_existing(rows))))
}

/// 剔除已经不存在的目录 —— 留着它只会让用户点一下收获一句报错。
/// 只判 `is_dir`，**不 canonicalize**：存的就是用户当初选的路径。
fn keep_existing(
    rows: Vec<crate::repositories::session::RecentWorkspace>,
) -> Vec<crate::repositories::session::RecentWorkspace> {
    rows.into_iter()
        .filter(|r| Path::new(&r.path).is_dir())
        .collect()
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ListQuery {
    path: Option<String>,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// 把开头的 `~` 展开成 home。只认 `~` 和 `~/xxx`，不认 `~user` ——
/// `~user` 在跨平台下没有可靠实现，遇到时原样交给下一层去报错，比猜错好。
fn expand_tilde(p: &Path) -> PathBuf {
    let Some(s) = p.to_str() else {
        return p.to_path_buf();
    };
    if s == "~" {
        return home_dir().unwrap_or_else(|| p.to_path_buf());
    }
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(mut home) = home_dir() {
            home.push(rest);
            return home;
        }
    }
    p.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lumina-fsapi-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    async fn list(path: &str) -> Value {
        let r = list_dirs(axum::extract::Query(ListQuery {
            path: Some(path.into()),
        }))
        .await
        .expect("应能列出目录");
        r.0
    }

    /// 只列目录，不列文件 —— 这个接口的用途就是选工作目录。
    #[tokio::test]
    async fn lists_only_directories() {
        let d = tmpdir("onlydir");
        std::fs::create_dir(d.join("alpha")).unwrap();
        std::fs::create_dir(d.join("beta")).unwrap();
        std::fs::write(d.join("file.txt"), "x").unwrap();

        let v = list(d.to_str().unwrap()).await;
        let names: Vec<&str> = v["dirs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["alpha", "beta"], "文件不该出现，且按名字排序");
    }

    /// 排序要不分大小写，否则 `Zebra` 会跑到 `apple` 前面，
    /// 用户找目录时看不出来是按什么排的。
    #[tokio::test]
    async fn sorting_ignores_case() {
        let d = tmpdir("sort");
        for n in ["Zebra", "apple", "Banana"] {
            std::fs::create_dir(d.join(n)).unwrap();
        }
        let v = list(d.to_str().unwrap()).await;
        let names: Vec<&str> = v["dirs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["apple", "Banana", "Zebra"]);
    }

    /// `parent` 为 null 时前端要禁用「上一层」，所以根目录这条得真的返回 null。
    #[tokio::test]
    async fn root_has_no_parent() {
        let v = list("/").await;
        assert!(v["parent"].is_null(), "根目录的 parent 应为 null");
    }

    #[tokio::test]
    async fn parent_points_one_level_up() {
        let d = tmpdir("parent");
        let child = d.join("child");
        std::fs::create_dir(&child).unwrap();
        let v = list(child.to_str().unwrap()).await;
        assert_eq!(v["parent"].as_str().unwrap(), d.to_str().unwrap());
    }

    #[tokio::test]
    async fn rejects_nonexistent_and_file_paths() {
        let d = tmpdir("bad");
        std::fs::write(d.join("f.txt"), "x").unwrap();

        let missing = d.join("nope");
        let e = list_dirs(axum::extract::Query(ListQuery {
            path: Some(missing.to_string_lossy().into_owned()),
        }))
        .await
        .unwrap_err();
        assert!(e.contains("不是一个存在的目录"), "{e}");

        let as_file = list_dirs(axum::extract::Query(ListQuery {
            path: Some(d.join("f.txt").to_string_lossy().into_owned()),
        }))
        .await
        .unwrap_err();
        assert!(as_file.contains("不是一个存在的目录"), "{as_file}");
    }

    /// 隐藏目录必须列出来：`.config` / `.ssh` 是用户真切会选的工作目录。
    #[tokio::test]
    async fn hidden_directories_are_included() {
        let d = tmpdir("hidden");
        std::fs::create_dir(d.join(".config")).unwrap();
        let v = list(d.to_str().unwrap()).await;
        let names: Vec<&str> = v["dirs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&".config"), "{names:?}");
    }

    /// 返回的 path 必须是 canonicalize 过的：否则从符号链接目录点「上一层」
    /// 会跳到一个文字上相关、实际不相干的地方。
    #[cfg(unix)]
    #[tokio::test]
    async fn returned_path_is_canonicalized() {
        let d = tmpdir("canon");
        let real = d.join("real");
        std::fs::create_dir(&real).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let v = list(link.to_str().unwrap()).await;
        assert_eq!(v["path"].as_str().unwrap(), real.to_str().unwrap());
    }

    /// 已删掉的目录不能露出来：点一下就是一句报错，比不显示更烦人。
    #[tokio::test]
    async fn recent_drops_vanished_dirs() {
        use crate::repositories::session::RecentWorkspace;

        let d = tmpdir("recent");
        let gone = d.join("gone");
        let mk = |p: &Path, uses: i64| RecentWorkspace {
            path: p.to_string_lossy().into_owned(),
            last_used: chrono::Utc::now(),
            uses,
        };

        let out = keep_existing(vec![mk(&d, 2), mk(&gone, 1)]);
        let paths: Vec<&str> = out.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, vec![d.to_str().unwrap()], "不存在的目录应被剔除");
    }

    #[test]
    fn tilde_expands_to_home() {
        let Some(home) = home_dir() else { return };
        assert_eq!(expand_tilde(Path::new("~")), home);
        assert_eq!(expand_tilde(Path::new("~/x")), home.join("x"));
        // `~user` 不展开，原样返回（没有可靠实现，猜错比不猜更糟）
        assert_eq!(expand_tilde(Path::new("~root/x")), PathBuf::from("~root/x"));
        assert_eq!(expand_tilde(Path::new("/abs/x")), PathBuf::from("/abs/x"));
    }
}
