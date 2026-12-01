//! `fs.run_command` —— 在本会话的工作目录里执行 shell 命令。
//!
//! # 这条路径在沙箱**之外**，而且是故意的
//!
//! 路径校验收紧到 `openat2` 也挡不住 `cat /etc/passwd`、`ln -s / out`、
//! `curl … | sh` —— 命令能做的事就是比文件工具多。所以：
//!
//! - 不假装它是安全边界。`cwd` 默认落在工作目录，但那只是**方便**，不是约束。
//! - 真正的控制手段是**审批**：角色里把这个工具设成 `auto_run: false`，
//!   每一次执行都要人点确认。预览会原样展示将要执行的命令。

use super::{require_str, Note, Preview};
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct RunCommand;

impl RunCommand {
    /// 命令的工作目录：相对路径按工作目录解析，绝对路径原样使用。
    ///
    /// **不做边界校验**（见文件头）。相对路径也只是拼在工作目录下，
    /// 让「默认在项目里跑」这件事符合直觉。
    fn cwd(root: &std::path::Path, input: &Value) -> std::path::PathBuf {
        match input["cwd"].as_str() {
            None | Some("") | Some(".") => root.to_path_buf(),
            Some(p) => {
                let path = std::path::Path::new(p);
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    root.join(path)
                }
            }
        }
    }
}

#[async_trait]
impl Tool for RunCommand {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| ToolDef {
            name: "fs.run_command".into(),
            chinese_name: "执行命令".into(),
            group: "系统.命令".into(),
            description: "在本机执行 Shell 命令并返回输出，请谨慎使用。工作目录默认为本会话的工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "要执行的 shell 命令" },
                    "cwd": { "type": "string", "description": "工作目录（相对工作目录），默认工作目录本身" }
                },
                "required": ["command"]
            }),
            params_html: r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem"><div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">执行</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ command }}</code></div>{% if cwd %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">目录</span><span>{{ cwd }}</span></div>{% endif %}</div>"#.into(),
            params_text: "$ {{ command }}".into(),
            result_html: String::new(),
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(
        &self,
        input: Value,
        ctx: &ToolContext,
        _runner: &(dyn crate::tools::ToolRunner),
    ) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let cmd = require_str(&input, "command")?.to_string();
        let cwd = Self::cwd(sandbox.root(), &input);

        let fut = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&cmd)
            .current_dir(&cwd)
            .output();

        let timeout = crate::tools::shell::COMMAND_TIMEOUT;
        let output = tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| format!("命令执行超时（{} 秒）", timeout.as_secs()))?
            .map_err(|e| format!("命令执行失败: {e}"))?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        // 退出码要带上 —— 原来是丢掉的，于是 `false` 和 `echo` 在模型眼里长得一样。
        let head = if output.status.success() {
            String::new()
        } else {
            format!("[退出码 {}]\n", output.status.code().unwrap_or(-1))
        };

        Ok(ToolOutcome::text(match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => format!("{head}(无输出)"),
            (false, true) => format!("{head}{stdout}"),
            (true, false) => format!("{head}[stderr]\n{stderr}"),
            (false, false) => format!("{head}[stdout]\n{stdout}\n[stderr]\n{stderr}"),
        }))
    }

    /// 预览**不执行**命令，只把「将要跑什么、在哪跑」摆出来。
    ///
    /// 执行一下就为看输出的话，那就不是预览了 —— 审批的意义正是「还没发生」。
    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<ToolOutcome> {
        let sandbox = match super::sandbox_of(ctx) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let cmd = input["command"].as_str()?;
        let cwd = Self::cwd(sandbox.root(), &input);
        let shown_cwd = sandbox.display(&cwd);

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
<div class="warn">预览不执行命令。批准后在本机运行。</div>
</body></html>"#,
            cwd = esc(&shown_cwd),
            cmd = esc(cmd),
        );

        Some(crate::tools::shell::preview_outcome(Preview::Note(Note {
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
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-run-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        (
            ToolContext {
                session_id: "s".into(),
                tool_use_id: "t1".into(),
                workspace_root: Some(d.to_string_lossy().into_owned()),
                staging: Default::default(),
            },
            d,
        )
    }

    struct NoRunner;

    #[async_trait]
    impl crate::tools::ToolRunner for NoRunner {
        async fn list(&self) -> Vec<(String, String, String)> {
            Vec::new()
        }
        async fn detail(&self, _name: &str) -> Option<Value> {
            None
        }
        async fn invoke(&self, _name: &str, _params: Value) -> Result<ToolOutcome, String> {
            Err("不该被调用".into())
        }
    }

    async fn run(ctx: &ToolContext, input: Value) -> Result<String, String> {
        RunCommand
            .execute_with(input, ctx, &NoRunner)
            .await
            .map(|o| o.content)
    }

    /// 默认就在会话工作目录里跑 —— 这是「agent 改我手边这个项目」的前提。
    #[tokio::test]
    async fn runs_in_the_workspace_by_default() {
        let (c, d) = ctx("cwd");
        std::fs::write(d.join("marker.txt"), "").unwrap();
        let out = run(&c, json!({"command":"ls"})).await.unwrap();
        assert!(out.contains("marker.txt"), "没在工作目录里跑: {out}");
    }

    /// 相对 cwd 也要落在工作目录之下。
    #[tokio::test]
    async fn relative_cwd_resolves_under_the_workspace() {
        let (c, d) = ctx("rel-cwd");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/inner.txt"), "").unwrap();
        let out = run(&c, json!({"command":"ls","cwd":"sub"})).await.unwrap();
        assert!(out.contains("inner.txt"), "{out}");
    }

    #[tokio::test]
    async fn captures_stdout_and_stderr() {
        let (c, _d) = ctx("streams");
        let out = run(&c, json!({"command":"echo out; echo err >&2"}))
            .await
            .unwrap();
        assert!(out.contains("[stdout]"), "{out}");
        assert!(out.contains("out"));
        assert!(out.contains("[stderr]"), "{out}");
        assert!(out.contains("err"));
    }

    /// 退出码必须带上。原来丢掉了，于是 `false` 和 `echo` 在模型眼里长得一样，
    /// 它会以为命令成功了继续往下走。
    #[tokio::test]
    async fn nonzero_exit_is_surfaced() {
        let (c, _d) = ctx("exit");
        let out = run(&c, json!({"command":"exit 3"})).await.unwrap();
        assert!(out.contains("退出码 3"), "{out}");
    }

    #[tokio::test]
    async fn no_output_is_stated_explicitly() {
        let (c, _d) = ctx("silent");
        let out = run(&c, json!({"command":"true"})).await.unwrap();
        assert!(out.contains("无输出"), "{out}");
    }

    /// **预览绝不执行命令。** 这是审批的地基：用户还没点确认，
    /// 命令就已经把事做完了的话，拒绝按钮毫无意义。
    #[tokio::test]
    async fn preview_does_not_execute_the_command() {
        let (c, d) = ctx("preview");
        let pv = RunCommand
            .preview(json!({"command":"touch created-by-preview.txt"}), &c)
            .await
            .expect("run_command 必须有预览");
        assert!(pv.content.contains("touch"), "预览要说明将执行什么: {}", pv.content);
        assert!(
            !d.join("created-by-preview.txt").exists(),
            "预览阶段绝不能真的执行命令"
        );
    }

    /// 预览的 HTML 要能塞进沙箱：不许外链，而且命令内容要转义。
    #[tokio::test]
    async fn preview_html_is_self_contained_and_escaped() {
        let (c, _d) = ctx("preview-html");
        let pv = RunCommand
            .preview(json!({"command":"echo <script>alert(1)</script>"}), &c)
            .await
            .unwrap();
        let html = match pv.render {
            Some(crate::tools::ToolRender::View { html, .. }) => html,
            _ => panic!("预览必须是 View 渲染"),
        };
        assert!(html.contains("<style>"), "样式必须内联");
        assert!(!html.contains("<script>alert"), "命令内容必须被转义");
        for bad in ["src=\"http", "href=\"http"] {
            assert!(!html.contains(bad), "不该有外链: {bad}");
        }
    }

    /// 没设工作目录时，`run_command` 也要明确报「不可用」，
    /// 而不是拿进程当前目录糊弄过去。
    #[tokio::test]
    async fn no_workspace_means_unavailable() {
        let c = ToolContext {
            session_id: "s".into(),
            tool_use_id: "t1".into(),
            workspace_root: None,
            staging: Default::default(),
        };
        let err = run(&c, json!({"command":"echo hi"})).await.unwrap_err();
        assert!(err.contains("工作目录"), "{err}");
    }
}
