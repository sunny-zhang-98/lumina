//! 拆分工具：按源文件里的 `@@SPLIT` 注释头，把内容分发到各目标文件。
//!
//! # 它是干什么的
//!
//! 大文件（`main.rs`、`agent/mod.rs`）常按「域」拆成多个模块。手工搬容易漏、
//! 顺序也难对齐。这个工具把「哪一段该去哪个文件」编码成文件里的注释头，
//! 一次调用完成拆分。
//!
//! # 规则
//!
//! - `// @@SPLIT: <目标路径>`：**从这一行之后**的内容归属该文件，
//!   直到下一个 `@@SPLIT` 头或文件末尾。头标记本身不写入任何文件。
//! - 文件开头到第一个标记之间的内容，归属**源文件自身**。
//! - 多个块指向同一路径时，按出现顺序**追加合并**（不是覆盖）。
//! - 目标路径相对工作目录解析，且不许越出沙箱。

use super::{require_str, Note, Preview};
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 头标记前缀。格式：`// @@SPLIT: <目标路径>`。
const MARKER: &str = "// @@SPLIT: ";

pub struct SplitFile;

/// 一次拆分的产物：每个目标文件收到的行数，以及源文件剩余行数。
///
/// 顺序按**首次出现**排列，这样报告读起来和文件里的顺序一致。
struct Outcome {
    /// `(展示路径, 行数)`，源文件排在最前。
    parts: Vec<(String, usize)>,
}

impl Outcome {
    fn render(&self) -> String {
        let mut s = String::from("拆分完成：\n");
        for (path, lines) in &self.parts {
            s.push_str(&format!("  {path}  {lines} 行\n"));
        }
        s.trim_end().to_string()
    }
}

/// 纯函数：把 `content` 按标记拆开，产出「目标路径 → 该文件应写入的全部内容」
/// 以及源文件应保留的内容。不碰磁盘，方便单测。
///
/// 返回 `(源文件剩余内容, 目标文件列表)`，目标文件保留**首次出现顺序**。
fn split_content(content: &str) -> (String, Vec<(String, String)>) {
    let mut kept = String::new(); // 归属源文件自身
    let mut targets: Vec<(String, String)> = Vec::new(); // 顺序即首次出现顺序

    // 当前这一段往哪写：None = 源文件自身，Some(索引) = targets 里的第几项。
    let mut current: Option<usize> = None;

    for line in content.split_inclusive('\n') {
        // 行尾可能带 \r（CRLF）。比较标记前先剥掉，写入时再决定是否保留 ——
        // 这里刻意**按原样写回**，不替用户改换行符。
        let trimmed = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);

        if let Some(path) = trimmed.strip_prefix(MARKER) {
            let path = path.trim().to_string();
            // 找到已有的同名目标就复用它（追加合并），否则新建一项。
            let idx = match targets.iter().position(|(p, _)| p == &path) {
                Some(i) => i,
                None => {
                    targets.push((path, String::new()));
                    targets.len() - 1
                }
            };
            current = Some(idx);
            continue; // 头标记本身不写入任何文件
        }

        match current {
            None => kept.push_str(line),
            Some(i) => targets[i].1.push_str(line),
        }
    }

    (kept, targets)
}

#[async_trait]
impl Tool for SplitFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| ToolDef {
            name: "fs.split_file".into(),
            chinese_name: "拆分文件".into(),
            group: "文件.写入".into(),
            description: "按源文件里的 `// @@SPLIT: <目标路径>` 注释头，把内容分发到各目标文件。\
                          标记行本身不写入任何文件；标记之前的内容归属源文件；多个块指向同一路径时按顺序追加合并。\
                          路径相对工作目录。执行后源文件被就地改写（只保留未标记部分），目标文件被写入/覆盖。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要拆分的源文件路径（相对工作目录）" }
                },
                "required": ["path"]
            }),
            params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">拆分</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#.into(),
            params_text: "拆分 {{ path }}".into(),
            result_html: String::new(),
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    /// 会改源文件、写目标文件 —— 是写操作，要过审批。用 `Note` 预览（而不是 diff）：
    /// 「一份文件变多份」用单文件 diff 表达不了，列清单更清楚。
    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<ToolOutcome> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let raw = input["path"].as_str()?;
        let src_abs = sandbox.resolve(raw).ok()?;
        let content = std::fs::read_to_string(&src_abs).ok()?;

        let (kept, targets) = split_content(&content);
        let src_display = sandbox.display(&src_abs);

        // 清单：源文件（截短后剩几行）+ 每个目标（几行）。目标路径也要过一遍沙箱，
        // 越界就在预览阶段报错 —— 别等点了「确认」才说路径不合法。
        let mut rows = vec![format!(
            "<tr><td class='src'>{}</td><td>截短为 {} 行</td></tr>",
            esc(&src_display),
            kept.lines().count()
        )];
        for (path, body) in &targets {
            let shown = sandbox.resolve_preview(path).ok()?;
            rows.push(format!(
                "<tr><td>{}</td><td>{} 行</td></tr>",
                esc(&sandbox.display(&shown)),
                body.lines().count()
            ));
        }

        let html = format!(
            r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root {{ color-scheme: light dark; }}
body {{ margin:0; font:13px/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }}
.hd {{ padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa; color:#57606a; }}
table {{ border-collapse:collapse; width:100%; }}
td {{ padding:6px 12px; border-bottom:1px solid #d0d7de; word-break:break-all; }}
td:last-child {{ text-align:right; color:#57606a; white-space:nowrap; }}
td.src {{ font-weight:600; }}
.warn {{ padding:8px 12px; background:#fff8c5; border-top:1px solid #d0d7de; color:#57606a; }}
@media (prefers-color-scheme: dark) {{
  body {{ background:#0d1117; color:#e6edf3; }}
  .hd, .warn {{ background:#161b22; border-color:#30363d; }}
  td {{ border-color:#30363d; }}
}}
</style></head>
<body>
<div class="hd">拆分 {src} → {n} 个文件</div>
<table>{rows}</table>
<div class="warn">预览不改动任何文件。批准后源文件被就地截短，目标文件被写入/覆盖。</div>
</body></html>"#,
            src = esc(&src_display),
            n = targets.len(),
            rows = rows.join(""),
        );

        Some(crate::tools::shell::preview_outcome(Preview::Note(Note {
            summary: format!("拆分 {src_display} → {} 个文件", targets.len()),
            html,
        })))
    }

    async fn execute_with(
        &self,
        input: Value,
        ctx: &ToolContext,
        _runner: &(dyn crate::tools::ToolRunner),
    ) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let raw = require_str(&input, "path")?;
        let src_abs = sandbox.resolve(raw)?;

        let content = std::fs::read_to_string(&src_abs)
            .map_err(|e| format!("读取 {} 失败: {e}", sandbox.display(&src_abs)))?;

        let (kept, targets) = split_content(&content);

        // 先把所有目标路径解析并校验完，再落盘：半路发现一个越界路径就中止，
        // 不至于留下一半写了一半没写。
        let mut resolved: Vec<(PathBuf, String)> = Vec::new();
        for (path, body) in &targets {
            let abs = sandbox.resolve_for_write(path, true)?;
            resolved.push((abs, body.clone()));
        }

        let mut parts: Vec<(String, usize)> = Vec::new();
        for (abs, body) in &resolved {
            std::fs::create_dir_all(abs.parent().unwrap_or_else(|| Path::new(".")))
                .map_err(|e| format!("创建目录失败: {e}"))?;
            std::fs::write(abs, body)
                .map_err(|e| format!("写入 {} 失败: {e}", sandbox.display(abs)))?;
            parts.push((sandbox.display(abs), body.lines().count()));
        }

        // 源文件：只留未标记部分。这一步放在最后 —— 目标都写成功了才动源文件。
        std::fs::write(&src_abs, &kept).map_err(|e| format!("回写源文件失败: {e}"))?;

        let mut all: Vec<(String, usize)> =
            vec![(sandbox.display(&src_abs), kept.lines().count())];
        all.extend(parts);

        Ok(ToolOutcome::text(Outcome { parts: all }.render()))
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
        let d = std::env::temp_dir().join(format!("shell-split-{}-{}", tag, std::process::id()));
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
        SplitFile
            .execute_with(input, ctx, &NoRunner)
            .await
            .map(|o| o.content)
    }

    // ── 纯函数部分 ────────────────────────────────────────────────────────

    #[test]
    fn split_content_routes_blocks() {
        let src = "head\n// @@SPLIT: a.rs\nalpha\n// @@SPLIT: b.rs\nbeta\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, "head\n");
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0], ("a.rs".to_string(), "alpha\n".to_string()));
        assert_eq!(targets[1], ("b.rs".to_string(), "beta\n".to_string()));
    }

    /// 多个块指向同一路径 = 按顺序追加合并，而不是后者覆盖前者。
    #[test]
    fn split_content_merges_repeated_targets() {
        let src = "// @@SPLIT: a.rs\none\n// @@SPLIT: b.rs\nmid\n// @@SPLIT: a.rs\ntwo\n";
        let (_, targets) = split_content(src);
        assert_eq!(targets.len(), 2, "同名目标应合并成一项: {targets:?}");
        assert_eq!(targets[0].0, "a.rs");
        assert_eq!(targets[0].1, "one\ntwo\n", "按出现顺序追加");
        assert_eq!(targets[1].0, "b.rs");
    }

    #[test]
    fn split_content_without_markers_keeps_everything() {
        let src = "just\nplain\ntext\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, src);
        assert!(targets.is_empty());
    }

    /// CRLF 文件要原样保留 `\r` —— 替用户改换行符会让整份 diff 全红。
    #[test]
    fn split_content_preserves_crlf() {
        let src = "head\r\n// @@SPLIT: a.rs\r\nbody\r\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, "head\r\n", "源文件保留 CRLF");
        assert_eq!(targets[0].1, "body\r\n", "目标文件也保留 CRLF");
    }

    // ── 落盘 ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn execute_writes_targets_and_truncates_source() {
        let (c, d) = ctx("exec");
        std::fs::write(
            d.join("src.rs"),
            "head\n// @@SPLIT: a.rs\nalpha\n// @@SPLIT: b.rs\nbeta\n",
        )
        .unwrap();

        run(&c, json!({"path":"src.rs"})).await.unwrap();

        assert_eq!(std::fs::read_to_string(d.join("a.rs")).unwrap(), "alpha\n");
        assert_eq!(std::fs::read_to_string(d.join("b.rs")).unwrap(), "beta\n");
        assert_eq!(
            std::fs::read_to_string(d.join("src.rs")).unwrap(),
            "head\n",
            "源文件只留未标记部分"
        );
    }

    /// 越界的目标路径要在**动手之前**被拒，一个文件都不许写。
    ///
    /// 边写边校验的话，越界那个报错时前面的已经落盘了 ——
    /// 用户看到的是一次「部分成功」，那是最难收拾的状态。
    #[tokio::test]
    async fn execute_denies_escape_without_touching_anything() {
        let (c, d) = ctx("escape");
        std::fs::write(d.join("src.rs"), "// @@SPLIT: ../outside.rs\nx\n").unwrap();

        let err = run(&c, json!({"path":"src.rs"})).await.unwrap_err();
        assert!(err.contains("..") || err.contains("工作目录"), "{err}");

        // 源文件必须原封不动
        assert_eq!(std::fs::read_to_string(d.join("src.rs")).unwrap(), "// @@SPLIT: ../outside.rs\nx\n");
        assert!(!d.parent().unwrap().join("outside.rs").exists());
    }

    #[tokio::test]
    async fn execute_reports_missing_source() {
        let (c, _d) = ctx("missing");
        let err = run(&c, json!({"path":"nope.rs"})).await.unwrap_err();
        assert!(!err.is_empty());
    }

    /// 预览绝不碰磁盘。
    #[tokio::test]
    async fn preview_does_not_touch_anything() {
        let (c, d) = ctx("preview");
        let src = "// @@SPLIT: a.rs\nx\n// @@SPLIT: b.rs\ny\n";
        std::fs::write(d.join("src.rs"), src).unwrap();

        let pv = SplitFile
            .preview(json!({"path":"src.rs"}), &c)
            .await
            .expect("拆分必须有预览");
        assert!(pv.render.is_some());
        assert_eq!(
            std::fs::read_to_string(d.join("src.rs")).unwrap(),
            src,
            "预览阶段源文件不能变"
        );
        assert!(!d.join("a.rs").exists(), "预览阶段不能写目标文件");
        assert!(!d.join("b.rs").exists());
    }

    /// 预览也要挡住越界目标 —— 用户在确认前就该知道这次拆不了。
    #[tokio::test]
    async fn preview_rejects_escaping_target() {
        let (c, d) = ctx("preview-escape");
        std::fs::write(d.join("src.rs"), "// @@SPLIT: ../out.rs\nx\n").unwrap();
        assert!(
            SplitFile.preview(json!({"path":"src.rs"}), &c).await.is_none(),
            "越界目标不该给出预览"
        );
    }
}
