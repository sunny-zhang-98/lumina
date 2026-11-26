//! `fs.run_command` —— 在客户端这台机器上执行 shell 命令。
//!
//! # 这条路径在沙箱**之外**，而且是故意的
//!
//! 路径校验收紧到 `openat2` 也挡不住 `cat /etc/passwd`、`ln -s / out`、
//! `curl … | sh` —— 命令能做的事就是比文件工具多。所以：
//!
//! - 不假装它是安全边界。工作目录默认落在启动目录，但那只是**方便**，不是约束。
//! - 真正的控制手段是**审批**：角色里把这个工具设成 `auto_run: false`，
//!   每一次执行都要人点确认。预览会原样展示将要执行的命令。
//!
//! 这不是新增的风险 —— 这个工具在 hub 里的时候就是同样的语义，只是那时它跑在
//! hub 那台机器上。搬到客户端之后它跑在**你启动客户端的这台机器**上，
//! 这正是把工具下沉过来的目的。

use super::{require_str, Env, LocalTool, Preview, ToolCtx, ToolError, ToolMeta, Note};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct RunCommand;

impl RunCommand {
    /// 工作目录：相对路径按启动目录解析，绝对路径原样使用。
    ///
    /// **不做边界校验**（见文件头）。相对路径也只是拼在启动目录下，
    /// 让「默认在项目里跑」这件事符合直觉。
    fn cwd(env: &Env, input: &Value) -> std::path::PathBuf {
        match input["cwd"].as_str() {
            None | Some("") | Some(".") => env.sandbox.root().to_path_buf(),
            Some(p) => {
                let path = std::path::Path::new(p);
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    env.sandbox.root().join(path)
                }
            }
        }
    }
}

#[async_trait]
impl LocalTool for RunCommand {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "run_command",
            chinese_name: "执行命令",
            group: "系统.命令",
            description: "在客户端所在的机器上执行 Shell 命令并返回输出，请谨慎使用。工作目录默认为客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "要执行的 shell 命令" },
                    "cwd": { "type": "string", "description": "工作目录（相对启动目录），默认启动目录本身" }
                },
                "required": ["command"]
            }),
        }
    }

    fn previews(&self) -> bool {
        true
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let cmd = require_str(&input, "command")?;
        let cwd = Self::cwd(env, &input);

        let fut = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(cmd)
            .current_dir(&cwd)
            .output();

        let output = tokio::time::timeout(env.command_timeout, fut)
            .await
            .map_err(|_| {
                ToolError::new(
                    "TIMEOUT",
                    format!("命令执行超时（{} 秒）", env.command_timeout.as_secs()),
                )
            })?
            .map_err(|e| ToolError::new("SPAWN_FAILED", format!("命令执行失败: {e}")))?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        // 退出码要带上 —— 原来是丢掉的，于是 `false` 和 `echo` 在模型眼里长得一样。
        let head = if output.status.success() {
            String::new()
        } else {
            format!("[退出码 {}]\n", output.status.code().unwrap_or(-1))
        };

        Ok(match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => format!("{head}(无输出)"),
            (false, true) => format!("{head}{stdout}"),
            (true, false) => format!("{head}[stderr]\n{stderr}"),
            (false, false) => format!("{head}[stdout]\n{stdout}\n[stderr]\n{stderr}"),
        })
    }

    /// 预览**不执行**命令，只把「将要跑什么、在哪跑」摆出来。
    ///
    /// 执行一下就为看输出的话，那就不是预览了 —— 审批的意义正是「还没发生」。
    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let cmd = require_str(&input, "command")?;
        let cwd = Self::cwd(env, &input);
        let shown_cwd = env.sandbox.display(&cwd);

        let html = format!(
            r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root {{ color-scheme: light dark; }}
body {{ margin:0; font:13px/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }}
.hd {{ padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa; color:#57606a; }}
.cmd {{ padding:12px; white-space:pre-wrap; word-break:break-all; font-size:14px; }}
.cmd::before {{ content:"$ "; color:#8c959f; }}
.warn {{ padding:8px 12px; background:#fff8c5; border-top:1px solid #d0d7de; color:#57606a; }}
@media (prefers-color-scheme: dark) {{
  body {{ background:#0d1117; color:#e6edf3; }}
  .hd {{ background:#161b22; border-color:#30363d; }}
  .warn {{ background:#3a2d00; border-color:#30363d; }}
}}
</style></head>
<body>
<div class="hd">工作目录：{cwd}</div>
<div class="cmd">{cmd}</div>
<div class="warn">预览不执行命令。批准后在客户端所在机器上运行。</div>
</body></html>"#,
            cwd = esc(&shown_cwd),
            cmd = esc(cmd),
        );

        Ok(Some(Preview::Note(Note {
            summary: format!("将执行：{cmd}（工作目录 {shown_cwd}）"),
            html,
        })))
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::Staging;
    use std::time::Duration;

    fn env(tag: &str) -> (Env, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-run-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let root = std::fs::canonicalize(&d).unwrap();
        let env = Env {
            sandbox: Sandbox::new(&root).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        (env, root)
    }

    #[tokio::test]
    async fn runs_in_the_launch_directory_by_default() {
        let (e, root) = env("cwd");
        let out = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"pwd"}))
            .await
            .unwrap();
        assert_eq!(out.trim(), root.display().to_string());
    }

    #[tokio::test]
    async fn captures_stdout_and_stderr() {
        let (e, _) = env("streams");
        let out = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"echo out; echo err 1>&2"}))
            .await
            .unwrap();
        assert!(out.contains("[stdout]\nout"), "{out}");
        assert!(out.contains("[stderr]\nerr"), "{out}");
    }

    /// 退出码必须带回来。丢掉的话 `false` 和 `echo` 在模型眼里长得一样，
    /// 它会以为命令成功了。
    #[tokio::test]
    async fn nonzero_exit_is_surfaced() {
        let (e, _) = env("exitcode");
        let out = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"exit 3"}))
            .await
            .unwrap();
        assert!(out.contains("退出码 3"), "{out}");

        // 成功时不该画蛇添足
        let ok = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"echo fine"}))
            .await
            .unwrap();
        assert!(!ok.contains("退出码"), "{ok}");
    }

    #[tokio::test]
    async fn timeout_is_enforced() {
        let (mut e, _) = env("timeout");
        e.command_timeout = Duration::from_millis(200);
        let err = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"sleep 5"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "TIMEOUT");
    }

    /// **预览绝不执行命令。** 这条是审批机制的地基：点开卡片不该有任何副作用。
    #[tokio::test]
    async fn preview_does_not_execute_the_command() {
        let (e, root) = env("nomagic");
        let marker = root.join("should-not-exist.txt");

        let pv = RunCommand
            .plan(
                &e,
                &ToolCtx::default(),
                json!({"command": format!("touch {}", marker.display())}),
            )
            .await
            .unwrap()
            .unwrap();

        assert!(!marker.exists(), "预览绝不能真的执行命令");
        assert!(pv.summary().contains("touch"), "摘要里要能看见要跑什么");
        assert!(pv.html().contains("预览不执行命令"), "卡片上要明说这一点");
    }

    #[tokio::test]
    async fn relative_cwd_resolves_under_root() {
        let (e, root) = env("relcwd");
        std::fs::create_dir(root.join("sub")).unwrap();
        let out = RunCommand
            .invoke(&e, &ToolCtx::default(), json!({"command":"pwd","cwd":"sub"}))
            .await
            .unwrap();
        assert_eq!(out.trim(), root.join("sub").display().to_string());
    }

    /// 命令里的 HTML 要转义 —— 卡片是往沙箱 iframe 里塞的。
    #[tokio::test]
    async fn preview_escapes_the_command() {
        let (e, _) = env("esc");
        let pv = RunCommand
            .plan(&e, &ToolCtx::default(), json!({"command":"echo <img src=x onerror=alert(1)>"}))
            .await
            .unwrap()
            .unwrap();
        assert!(!pv.html().contains("<img"), "命令内容里的标签必须被转义");
        assert!(pv.html().contains("&lt;img"));
    }
}
