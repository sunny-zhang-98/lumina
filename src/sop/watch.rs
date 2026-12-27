//! SOP 目录的文件监听与热加载。
//!
//! `<data_dir>/sops/` 是**共享目录**：用户、编辑器、脚本都能直接改它。所以本模块
//! 不靠锁去阻止别人写，而是反过来 —— 别人写了，我们把新内容推上来：
//!
//! 1. `notify` 盯住根目录（递归监听，再逐级过滤出 `<root>/<name>/sop.yaml`）；
//! 2. 防抖 `DEBOUNCE`，把编辑器一次保存炸出的一串事件合成一批；
//! 3. 每份真正变了的 SOP 重新解析、校验、换掉内存索引；
//! 4. 广播 [`SopChangedNotice`]，前端据此决定「自动同步」还是「弹三选一」。
//!
//! 两条关键取舍：
//!
//! - **校验失败保留旧版本**。编辑器保存到一半时 yaml 是坏的，不能因此把正在
//!   用的 SOP 从内存里摘掉 —— 只是记下错误，等下一次成功的保存覆盖。
//! - **自己写盘的回声要吞掉**。`store::save` 的 `rename` 也会触发事件；内存里
//!   已经是这份内容了（指纹相同），就不该再广播一遍，否则前端会以为「外部改的」。
//!
//! 接口（`api::sops`）**不依赖这个模块** —— 它每次现扫盘，永远返回磁盘真相。
//! 所以监听漏事件（网络盘、inotify 队列溢出）的后果只是「内存快照旧了」，
//! 不会让用户保存失败。兜底是 `POST /api/sops/reload`。

use super::{load, SopRegistry};
use notify::{Event, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// 防抖窗口。
///
/// VSCode / vim 保存是「写临时文件 + rename」，一次保存会放出 3～5 个事件，
/// 且可能在文件只写了一半时就触发。攒满这个窗口再动手，才拿得到完整内容。
const DEBOUNCE: Duration = Duration::from_millis(250);

/// 一份 SOP 变了（被外部改动、改坏、或删除）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SopChangedNotice {
    /// SOP 名（等于目录名）。
    pub name: String,
    /// 新内容的指纹。`ok: false` 时为空 —— 此时磁盘上的内容不可用。
    ///
    /// 前端拿它和自己的 `baseHash` 比：相同 = 这就是我手上这份，不用动。
    pub fingerprint: String,
    /// 内容是否可用。`false` = YAML 坏了（内存里仍是旧版本）或文件被删了。
    pub ok: bool,
    /// 文件被删了。与「YAML 坏了」区分开 —— 两者都 `ok: false`，
    /// 但前端该说的话不一样：一个是「这份 SOP 没了」，一个是「有人在改、改坏了」。
    pub deleted: bool,
    /// `ok: false` 时的逐条原因。
    pub errors: Vec<String>,
}

/// 起一个后台线程盯住 SOP 根目录。
///
/// 调用点必须是「内置 SOP 已铺好、注册表已加载」之后 —— 否则启动时那批写盘
/// 会先炸出一串事件，白跑几轮重载。
///
/// `on_reload` 在每份 SOP 被重新载入内存后调用，参数是它的名字。给工具注册表
/// 用：`sop.yaml` 里的 `scripts` / `tools` / `policies` 改了，`lua.*` 那批工具
/// 也得跟着重建 —— 内存索引换了但注册表没换，模型看到的仍是旧脚本。
pub fn spawn(
    registry: Arc<SopRegistry>,
    tx: tokio::sync::broadcast::Sender<SopChangedNotice>,
    on_reload: impl Fn(&str) + Send + 'static,
) -> std::io::Result<()> {
    let root = registry.root().to_path_buf();
    if !root.is_dir() {
        // 目录都还没有，没什么可盯的。不是错误：首次使用就是这个状态。
        return Ok(());
    }

    let (raw_tx, raw_rx) = std::sync::mpsc::channel::<String>();

    // notify 的回调跑在它自己的线程里。这里**只做最轻的事**：认出是哪个 SOP
    // 就把名字丢进队列，解析、校验、换索引全部交给下面的工作线程。
    let filter_root = root.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else { return };
        for path in event.paths {
            if let Some(name) = sop_name_of(&filter_root, &path) {
                // 工作线程没了（进程在退出）就静默丢弃。
                let _ = raw_tx.send(name);
            }
        }
    })
    .map_err(|e| std::io::Error::other(format!("创建文件监听失败: {e}")))?;

    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|e| std::io::Error::other(format!("监听 {} 失败: {e}", root.display())))?;

    std::thread::Builder::new()
        .name("sop-watch".into())
        .spawn(move || {
            // watcher 必须活到这个线程结束 —— drop 掉就等于关掉监听。
            let _watcher = watcher;

            loop {
                // 先阻塞等第一个事件；等不到说明所有发送端都没了，收工。
                let Ok(first) = raw_rx.recv() else { return };
                let mut names: HashSet<String> = HashSet::from([first]);

                // 再攥 `DEBOUNCE` 这么久，把同一次保存炸出来的事件合成一批。
                while let Ok(name) = raw_rx.recv_timeout(DEBOUNCE) {
                    names.insert(name);
                }

                for name in names {
                    let Some(notice) = reload_one(&registry, &root, &name) else {
                        continue;
                    };
                    // 内存索引已经换了，工具注册表也得跟上，否则模型手里的
                    // `lua.*` 还是旧脚本（甚至是被删掉的那条）。
                    on_reload(&name);
                    // 没有任何前端连着时 `send` 会返回 Err（无接收者）。这不是错误。
                    let _ = tx.send(notice);
                }
            }
        })
        .map_err(|e| std::io::Error::other(format!("启动监听线程失败: {e}")))?;

    Ok(())
}

/// 从事件路径认出「这是 `<root>/<name>/` 下的某个 yaml」，返回那个 `name`。
///
/// 监听是递归的，`assets/` 里任意深度的文件都会报上来。规则：
/// - 文件必须是 `.yaml`（`.tmp`、`.bak`、图片都不算）；
/// - 往上走，遇到的第一层目录就是 SOP 目录，它的父目录必须是 `root`。
///
/// 也就是只认真的顶层 SOP 目录，`<root>/a/b/x.yaml` 这种多一层的不算。
/// `scenes/xxx.yaml`、`tools/xxx.yaml`、`policies/xxx.yaml` 都在其下，改它们
/// 也要重载整份 SOP —— 否则手动改盘后内存索引一直是旧的。
fn sop_name_of(root: &Path, path: &Path) -> Option<String> {
    if path.extension()? != "yaml" {
        return None;
    }
    // 沿父目录往上找，碰到 root 就算这一层是 SOP 目录。
    let mut dir = path.parent()?;
    loop {
        let parent = dir.parent()?;
        if parent == root {
            return Some(dir.file_name()?.to_str()?.to_string());
        }
        dir = parent;
    }
}

/// 重新加载一份 SOP。
///
/// 返回 `None` = 不用通知（内容没变，多半是自己刚写盘触发的回声）。
fn reload_one(registry: &SopRegistry, root: &Path, name: &str) -> Option<SopChangedNotice> {
    let dir = root.join(name);
    let yaml = dir.join("sop.yaml");

    // 和写盘串行。不拿这把锁会有一个窄但真实的竞态：
    //   外部改 → 我们读到新内容 → 后端正好写盘落地 → 我们把**旧的**塞进索引。
    // 拿锁之后，「读盘 → 换索引」和 save 的「写盘 → 换索引」不可能交错。
    let lock = registry.write_lock(name);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    // 文件没了 = 这份 SOP 被删了（或改名了）。从内存摘掉。
    if !yaml.is_file() {
        let existed = registry.get(name).is_some();
        registry.forget(name);
        if !existed {
            // 本来就没加载过，没什么可通知的。
            return None;
        }
        return Some(SopChangedNotice {
            name: name.to_string(),
            fingerprint: String::new(),
            ok: false,
            deleted: true,
            errors: vec!["sop.yaml 已被删除".to_string()],
        });
    }

    match load::load_one_in(&dir, name, &yaml) {
        Ok(sop) => {
            let fp = super::store::fingerprint_sop(&sop.spec);
            // 内存里已经是这份内容 → 自己写盘的回升，不必再推一遍。
            // 按指纹判断而不是按路径/时间戳：外部改成等价内容时也确实无事可做。
            if registry.fingerprint_of(name).as_deref() == Some(fp.as_str()) {
                return None;
            }
            registry.insert_loaded(sop);
            Some(SopChangedNotice {
                name: name.to_string(),
                fingerprint: fp,
                ok: true,
                deleted: false,
                errors: Vec::new(),
            })
        }
        // 解析 / 校验失败：**保留内存里的旧版本**，只把错误报出去。
        // 编辑器保存到一半、用户手滑删了个字段，都会走到这里。
        Err(errors) => Some(SopChangedNotice {
            name: name.to_string(),
            fingerprint: String::new(),
            ok: false,
            deleted: false,
            errors,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const SOP: &str = r#"
apiVersion: 2
name: demo
prompt:
  layout: 原来的提示词
entry_scene: start
"#;

    const SCENE: &str = r#"
apiVersion: 2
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
"#;

    /// 每个测试一个独立目录，避免互相干扰。
    fn scaffold(tag: &str) -> (PathBuf, Arc<SopRegistry>) {
        let root = std::env::temp_dir().join(format!("lumina-sop-watch-{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("demo");
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(dir.join("sop.yaml"), SOP).unwrap();
        std::fs::write(dir.join("scenes").join("start.yaml"), SCENE).unwrap();
        let (reg, _) = SopRegistry::load_from(&root);
        (root, Arc::new(reg))
    }

    /// 只有根目录下第一层的 `sop.yaml` 才算数。
    #[test]
    fn recognises_only_top_level_sop_yaml() {
        let root = PathBuf::from("/home/u/.lumina/sops");

        // 正常的一份
        assert_eq!(
            sop_name_of(&root, &root.join("programming").join("sop.yaml")),
            Some("programming".to_string())
        );

        // 别的文件名 / 更深的目录 / 根目录自己 —— 都不算
        assert_eq!(
            sop_name_of(&root, &root.join("programming").join("readme.md")),
            None
        );
        assert_eq!(
            sop_name_of(
                &root,
                &root.join("programming").join("assets").join("sop.yaml")
            ),
            None
        );
        assert_eq!(sop_name_of(&root, &root.join("sop.yaml")), None);
    }

    // 测什么：外部把提示词改了。
    // 期望：返回一条 ok 的通知，内存索引已换成新内容。
    #[test]
    fn picks_up_external_edit() {
        let (root, reg) = scaffold("edit");
        let before = reg.fingerprint_of("demo").unwrap();

        let edited = SOP.replace("原来的提示词", "外部改过的提示词");
        std::fs::write(root.join("demo").join("sop.yaml"), edited).unwrap();

        let notice = reload_one(&reg, &root, "demo").expect("应当通知");
        assert!(notice.ok && !notice.deleted);
        assert!(!notice.fingerprint.is_empty());
        assert_ne!(notice.fingerprint, before, "内容变了，指纹就该变");

        let sop = reg.get("demo").unwrap();
        assert_eq!(sop.spec.prompt.layout, "外部改过的提示词");
    }

    // 测什么：内容没变又触发了一次事件（自己写盘的回声）。
    // 期望：返回 None —— 不该再推一遍，否则前端会以为「外部改的」。
    #[test]
    fn identical_content_is_not_reported() {
        let (root, reg) = scaffold("echo");
        assert!(
            reload_one(&reg, &root, "demo").is_none(),
            "内容和内存一致时不该通知"
        );
    }

    // 测什么：外部把 yaml 改成坏的（编辑器保存到一半就是这样）。
    // 期望：报 ok=false，但**内存里仍是旧版本**，不能因此把在用的 SOP 摘掉。
    #[test]
    fn broken_yaml_keeps_old_version() {
        let (root, reg) = scaffold("broken");
        std::fs::write(root.join("demo").join("sop.yaml"), "apiVersion: [").unwrap();

        let notice = reload_one(&reg, &root, "demo").expect("应当报错");
        assert!(!notice.ok && !notice.deleted);
        assert!(!notice.errors.is_empty());

        let sop = reg.get("demo").expect("旧版本必须还在");
        assert_eq!(sop.spec.prompt.layout, "原来的提示词");
    }

    // 测什么：外部把整个文件删了。
    // 期望：报 deleted=true，内存索引摘掉。
    #[test]
    fn deletion_is_reported_and_forgotten() {
        let (root, reg) = scaffold("deleted");
        std::fs::remove_file(root.join("demo").join("sop.yaml")).unwrap();

        let notice = reload_one(&reg, &root, "demo").expect("应当通知");
        assert!(!notice.ok && notice.deleted);
        assert!(reg.get("demo").is_none(), "内存索引里也该没有了");
    }

    // 测什么：一份本来就没加载过的 SOP 报了删除事件。
    // 期望：返回 None，不打扰用户。
    #[test]
    fn deletion_of_unknown_sop_is_silent() {
        let (root, reg) = scaffold("unknown");
        assert!(reload_one(&reg, &root, "never-existed").is_none());
    }

    // 测什么：整条链路真的跑得通 —— 起监听、外面写文件、广播里收到通知。
    //
    // 前面几个测的都是 `reload_one`（纯函数）。这个测的是 `spawn`：
    // notify 有没有真的盯上目录、防抖之后有没有真的推出来。
    // 两者坏掉的原因完全不同，不能只测前者。
    #[test]
    fn spawn_broadcasts_on_external_write() {
        let (root, reg) = scaffold("spawn");
        let (tx, mut rx) = tokio::sync::broadcast::channel(8);
        spawn(reg.clone(), tx, |_| {}).expect("监听应当能起来");

        // 给监听线程一点时间把 inotify 挂上。不等的话，紧接着的写入会漏。
        std::thread::sleep(Duration::from_millis(300));

        let edited = SOP.replace("原来的提示词", "被外部改成了这句");
        std::fs::write(root.join("demo").join("sop.yaml"), edited).unwrap();

        // 防抖 250ms + 解析，留足余量。用一次性线程兜住 `blocking_recv`，
        // 主线程带超时等 —— 否则监听坏了这个测试会一直挂着。
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(rx.blocking_recv());
        });

        let notice = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("5 秒内应当收到通知")
            .expect("广播通道不该关闭");

        assert_eq!(notice.name, "demo");
        assert!(notice.ok, "改动是合法的，应当 ok: true");
        assert_eq!(
            reg.get("demo").unwrap().spec.prompt.layout,
            "被外部改成了这句",
            "内存索引应当已经换成新内容"
        );
    }
}
