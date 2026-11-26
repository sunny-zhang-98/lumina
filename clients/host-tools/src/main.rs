//! **host-tools** —— 把文件 / 命令 / 搜索工具跑在你自己那台机器上的命令行客户端。
//!
//! # 它解决什么
//!
//! 这些工具原本是主系统的内置工具，只能操作**主系统所在机器**的文件系统。
//! 这个客户端在哪个目录启动，工具就作用于哪个目录 —— 把主系统跑在服务器上、
//! 把客户端跑在你自己的笔记本或开发机上，agent 就能直接改你手边的代码。
//!
//! ```text
//!   host-tools --url ws://127.0.0.1:3000/api/plugin-ws --token *** --root ~/project
//! ```
//!
//! # 它连出去，不监听
//!
//! 全程只有一条出向的 WebSocket，所以放在 NAT 后面、容器里、或者别人的内网机器上
//! 都能用，不需要任何入向端口或回调地址。
//!
//! # 它没有界面
//!
//! 交互（审批、看 diff）全在 agent 的 Web 页面上：写操作的预览由本进程算出来，
//! 以 HTML 回给主系统渲染成卡片。这里只往 stdout 打一行行日志 —— 那是用来
//! 事后核对「这台机器上到底被做了什么」的。
//!
//! # 安全边界在哪
//!
//! 路径工具收在启动目录里（`sandbox.rs`），但 **`run_command` 在边界之外**，
//! 而且是故意的：命令能做的事本来就比文件工具多，假装拦得住只是自欺欺人。
//! 真正的控制手段是**审批** —— 把角色的 `run_command` 设成 `auto_run: false`。
//! 详见 `tools/run.rs` 的文件头。

mod client;
mod diff;
mod sandbox;
mod tools;

use client::{Config, SessionEnd};
use sandbox::Sandbox;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tools::{Env, Staging};

const DEFAULT_URL: &str = "ws://127.0.0.1:3000/api/plugin-ws";
/// 命令默认超时。
///
/// **必须明显小于主系统下发 `invoke` 的超时（`DEFAULT_INVOKE_TIMEOUT_MS` = 30 秒）**：
/// 主系统先超时的话，模型看到的是「插件没响应」；客户端先超时的话，模型看到的是
/// 「命令太慢，超时了」—— 后者才对模型有用（它会知道要跑得更省事一点）。
const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(25);
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// 一次会话活过这么久就算「连上过」，退避计数归零。
const SESSION_STABLE: Duration = Duration::from_secs(5);

fn main() {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        // `--help` / `--version`：正常退出
        Ok(None) => return,
        Err(msg) => {
            eprintln!("参数错误：{msg}\n");
            eprintln!("{}", Args::usage());
            std::process::exit(2);
        }
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("创建 tokio 运行时失败");
    if let Err(e) = rt.block_on(run(args)) {
        eprintln!("✗ {e}");
        std::process::exit(1);
    }
}

async fn run(args: Args) -> Result<(), String> {
    // 启动目录在这里冻结一次，此后所有相对路径都相对它解析。
    let sandbox = Sandbox::new(&args.root).map_err(|e| {
        format!(
            "工作目录 {} 不可用：{e}\n（它必须存在且可读 —— 客户端的沙箱根就是它）",
            args.root.display()
        )
    })?;

    let env = Arc::new(Env {
        sandbox,
        staging: Staging::default(),
        command_timeout: args.command_timeout,
    });
    let tools = Arc::new(tools::all());

    let mut instance_id = match &args.instance {
        Some(id) => {
            check_instance_id(id)?;
            id.clone()
        }
        None => load_or_create_instance(&args.state_dir, env.sandbox.root())?,
    };

    println!("📁 host-tools {}", env!("CARGO_PKG_VERSION"));
    println!("   工作目录 {}", env.sandbox.root().display());
    println!("   连接 {}", args.url);
    println!("   实例 {instance_id}");
    println!("   命令超时 {} 秒", args.command_timeout.as_secs());
    println!();
    println!("   写操作的审批在 agent 的 Web 页面上完成，这里只打日志。");
    println!();

    let shutdown = Arc::new(tokio::sync::Notify::new());
    {
        // Ctrl-C 只触发一次下线，第二次按就直接退出 —— 卡在长命令上时，
        // 「再按一次」是用户唯一能用的逃生口。
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            shutdown.notify_one();
            let _ = tokio::signal::ctrl_c().await;
            eprintln!("\n强制退出。");
            std::process::exit(130);
        });
    }

    let mut backoff = BACKOFF_BASE;
    loop {
        let cfg = Config {
            url: args.url.clone(),
            token: args.token.clone(),
            instance_id: instance_id.clone(),
            label: args.label.clone().unwrap_or_else(|| {
                // 面板上要能一眼看出是**哪台机器上的哪个目录**，否则同时开两个
                // 客户端时分不清谁是谁。
                let dir = env
                    .sandbox
                    .root()
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| env.sandbox.root().display().to_string());
                format!("{} · {dir}", hostname())
            }),
        };

        let started = Instant::now();
        let end = client::run_once(cfg, env.clone(), tools.clone(), shutdown.clone()).await;

        match end {
            SessionEnd::Shutdown => {
                println!("已下线。");
                return Ok(());
            }
            SessionEnd::Fatal(msg) => return Err(msg),
            SessionEnd::Replaced => {
                // 被顶替了。**必须换一个 instance_id**，否则新连接和我们会
                // 无限互顶 —— 共用状态目录的两个进程就会走到这里。
                instance_id = new_instance_id(env.sandbox.root());
                save_instance(&args.state_dir, env.sandbox.root(), &instance_id)?;
                println!("⚠️  已换用新实例名 `{instance_id}` 重连。");
                backoff = BACKOFF_BASE;
            }
            SessionEnd::Disconnected(msg) => {
                // 连上过、且稳定存活过一段时间 = 这次断线是偶发，退避从头来。
                if started.elapsed() >= SESSION_STABLE {
                    backoff = BACKOFF_BASE;
                }
                eprintln!("⚠️  {msg}");
            }
        }

        println!("   {} 秒后重连…", backoff.as_secs());
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

// ── 实例名 ────────────────────────────────────────────────────────────────

/// 实例名必须匹配 `^[a-zA-Z0-9_-]{1,64}$`（协议对 `instance_id` 的约束）。
fn check_instance_id(id: &str) -> Result<(), String> {
    if plugin_protocol::is_valid_instance_id(id) {
        Ok(())
    } else {
        Err(format!(
            "`--instance {id}` 不合法：只允许字母、数字、下划线和连字符，长度 1..=64。"
        ))
    }
}

fn new_instance_id(root: &Path) -> String {
    // 目录名进实例名，是为了让面板上「哪个实例对应哪个目录」不用查表。
    let name: String = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(24)
        .collect();
    let name = if name.is_empty() { "host".to_string() } else { name };

    // 加一段随机后缀：同名目录（两台机器上的 `~/project`）必须是两个实例，
    // 否则后连上的会把先连上的顶掉。
    format!("{name}-{}", uuid::Uuid::new_v4().simple())
        .chars()
        .take(64)
        .collect()
}

/// `instance_id` 要**持久化**。
///
/// 会话与实例的绑定（`binding.rs`）是按 `instance_id` 存的：重启后换了名字，
/// 已有的会话就绑不回这个客户端，模型会看到「插件不可用」。所以它落在磁盘上，
/// **按工作目录分开存** —— 同时开两个客户端（两个目录）必须有各自的实例名。
fn instance_file(state_dir: &Path, root: &Path) -> PathBuf {
    state_dir.join(format!("{}.instance", short_hash(root)))
}

fn load_or_create_instance(state_dir: &Path, root: &Path) -> Result<String, String> {
    let file = instance_file(state_dir, root);
    if let Ok(s) = std::fs::read_to_string(&file) {
        let id = s.trim().to_string();
        // 读出来的东西也要验：文件被人手改坏了的话，带着非法实例名去连，
        // 服务端只会回一个含糊的 hello 拒绝。
        if plugin_protocol::is_valid_instance_id(&id) {
            return Ok(id);
        }
        eprintln!("⚠️  {} 里的实例名不合法，已重新生成。", file.display());
    }
    let id = new_instance_id(root);
    save_instance(state_dir, root, &id)?;
    Ok(id)
}

fn save_instance(state_dir: &Path, root: &Path, id: &str) -> Result<(), String> {
    std::fs::create_dir_all(state_dir)
        .map_err(|e| format!("创建状态目录 {} 失败：{e}", state_dir.display()))?;
    let file = instance_file(state_dir, root);
    std::fs::write(&file, id).map_err(|e| format!("写入 {} 失败：{e}", file.display()))
}

/// 路径 → 稳定的短标识。用标准库的哈希器即可：它不要求抗碰撞，只要求
/// 「同一个路径每次算出同一个值」。撞了也只是两个目录共用一个实例名，
/// 而那条路已经被 `SessionEnd::Replaced` 兜住了。
fn short_hash(p: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "host".to_string())
}

// ── 参数 ──────────────────────────────────────────────────────────────────

#[derive(Debug)]
struct Args {
    url: String,
    token: Option<String>,
    root: PathBuf,
    label: Option<String>,
    instance: Option<String>,
    state_dir: PathBuf,
    command_timeout: Duration,
}

impl Args {
    fn usage() -> String {
        format!(
            "\
host-tools —— 把文件 / 命令 / 搜索工具跑在本机

用法：
  host-tools [选项]

选项：
  --url <ws://…>        主系统地址（默认 {DEFAULT_URL}）
  --token <令牌>        插件接入令牌（默认读 $PLUGIN_REGISTER_TOKEN）
  --root <目录>         工作目录，工具的作用范围（默认当前目录）
  --label <名字>        面板上显示的实例名（默认「主机名 · 目录名」）
  --instance <id>       固定实例名。默认按 --root 持久化，一般不用给
  --state-dir <目录>    实例名等状态存放处（默认 $XDG_STATE_HOME/host-tools）
  --command-timeout <秒>  单条命令超时（默认 {}）
  -h, --help            显示这段帮助
  -V, --version         显示版本",
            DEFAULT_COMMAND_TIMEOUT.as_secs()
        )
    }

    /// `Ok(None)` = 已经打印过帮助/版本，正常退出。
    fn parse(argv: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        let mut url = DEFAULT_URL.to_string();
        let mut token = std::env::var("PLUGIN_REGISTER_TOKEN").ok();
        let mut root = std::env::current_dir().map_err(|e| format!("读当前目录失败：{e}"))?;
        let mut label = None;
        let mut instance = None;
        let mut state_dir = default_state_dir();
        let mut command_timeout = DEFAULT_COMMAND_TIMEOUT;

        let mut it = argv.peekable();
        while let Some(arg) = it.next() {
            // 支持 `--k=v` 和 `--k v` 两种写法。前者在脚本里更省事，
            // 后者更符合直觉，两个都收下比挑一个更省事。
            let (key, inline) = match arg.split_once('=') {
                Some((k, v)) if k.starts_with("--") => (k.to_string(), Some(v.to_string())),
                _ => (arg.clone(), None),
            };
            let mut value = |name: &str| -> Result<String, String> {
                match inline.clone() {
                    Some(v) => Ok(v),
                    None => it
                        .next()
                        .ok_or_else(|| format!("`{name}` 后面缺少值")),
                }
            };

            match key.as_str() {
                "-h" | "--help" => {
                    println!("{}", Self::usage());
                    return Ok(None);
                }
                "-V" | "--version" => {
                    println!("host-tools {}", env!("CARGO_PKG_VERSION"));
                    return Ok(None);
                }
                "--url" => url = value("--url")?,
                "--token" => token = Some(value("--token")?),
                "--root" => root = PathBuf::from(value("--root")?),
                "--label" => label = Some(value("--label")?),
                "--instance" => instance = Some(value("--instance")?),
                "--state-dir" => state_dir = PathBuf::from(value("--state-dir")?),
                "--command-timeout" => {
                    let raw = value("--command-timeout")?;
                    let secs: u64 = raw
                        .parse()
                        .map_err(|_| format!("`--command-timeout {raw}` 不是秒数"))?;
                    if secs == 0 {
                        return Err("`--command-timeout` 不能为 0".to_string());
                    }
                    command_timeout = Duration::from_secs(secs);
                }
                other => return Err(format!("不认识的选项 `{other}`")),
            }
        }

        if url.contains("token=") {
            return Err(
                "--url 里不要带 ?token=：令牌请用 --token 传，它会走 Authorization 头，\
                 不落进服务端和代理的访问日志。"
                    .to_string(),
            );
        }
        if token.as_deref() == Some("") {
            token = None;
        }

        Ok(Some(Args {
            url,
            token,
            root,
            label,
            instance,
            state_dir,
            command_timeout,
        }))
    }
}

fn default_state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("host-tools")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Args>, String> {
        Args::parse(args.iter().map(|s| s.to_string()))
    }

    /// 令牌出现在 URL 里是个**反复会犯**的错误（照抄浏览器 SDK 的用法就会这样），
    /// 而它的代价是令牌进服务端日志。所以直接拒绝，并说清怎么办。
    #[test]
    fn rejects_a_token_in_the_url() {
        let e = parse(&["--url", "ws://h/api/plugin-ws?token=abc"]).unwrap_err();
        assert!(e.contains("--token"), "{e}");
    }

    /// `--command-timeout` 必须留在主系统下发的 invoke 超时之内，否则模型看到的
    /// 是「插件没响应」而不是「命令超时」。默认值守住这条。
    #[test]
    fn default_command_timeout_is_under_the_invoke_timeout() {
        assert!((DEFAULT_COMMAND_TIMEOUT.as_millis() as u64) < plugin_protocol::DEFAULT_INVOKE_TIMEOUT_MS);
    }

    /// 生成出来的实例名必须过协议校验 —— 它在握手时会被服务端逐字检查。
    #[test]
    fn generated_instance_ids_are_valid() {
        for r in ["/a/b/project", "/", "/tmp/目录 名", "/x/.hidden"] {
            let id = new_instance_id(Path::new(r));
            assert!(
                plugin_protocol::is_valid_instance_id(&id),
                "`{id}`（来自 {r}）不合法"
            );
            assert!(id.len() <= 64);
        }
    }

    /// 同一个工作目录每次都要算出同一个状态文件名，否则持久化形同虚设。
    #[test]
    fn instance_file_is_stable_per_root() {
        let d = Path::new("/state");
        assert_eq!(instance_file(d, Path::new("/a/b")), instance_file(d, Path::new("/a/b")));
        assert_ne!(instance_file(d, Path::new("/a/b")), instance_file(d, Path::new("/a/c")));
    }

    #[test]
    fn instance_id_round_trips_and_survives_a_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("host-tools-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = Path::new("/tmp/some-root");

        let first = load_or_create_instance(&dir, root).unwrap();
        assert_eq!(load_or_create_instance(&dir, root).unwrap(), first, "必须能续上");

        // 文件被手改坏了 → 重新生成，而不是拿着非法名字去连
        std::fs::write(instance_file(&dir, root), "有 空格 的名字").unwrap();
        let again = load_or_create_instance(&dir, root).unwrap();
        assert_ne!(again, "有 空格 的名字");
        assert!(plugin_protocol::is_valid_instance_id(&again));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
