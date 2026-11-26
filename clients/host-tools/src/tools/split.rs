//! 拆分工具：按源文件里的 `@@SPLIT` 注释头，把内容分发到各目标文件。
//!
//! # 它是干什么的
//!
//! 大文件（`main.rs`、`agent/mod.rs`）常按「域」拆成多个模块。手工搬容易漏、
//! 顺序也难对齐。这个工具把「哪一段该去哪个文件」编码成文件里的注释头，
//! 一次调用完成拆分。原先是一个 shell 脚本（`scripts/split_main.sh`），
//! 现已并入工具，脚本已删除。
//!
//! # 规则
//!
//! - `// @@SPLIT: <目标路径>`：**从这一行之后**的内容归属该文件，
//!   直到下一个 `@@SPLIT` 头或文件末尾。头标记本身不写入任何文件。
//! - 文件开头到第一个标记之间的内容，归属**源文件自身**。
//! - 多个块指向同一路径时，按出现顺序**追加合并**（不是覆盖）。
//! - 目标路径相对启动目录解析，且不许越出沙箱。

use super::{require_str, Env, LocalTool, Note, Preview, ToolCtx, ToolError, ToolMeta};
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
impl LocalTool for SplitFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "split_file",
            chinese_name: "拆分文件",
            group: "文件.写入",
            // 预览：它会改／删源文件、写新文件，属于写操作。声明 previews 让它
            // 走审批。此处先给描述，preview 的真假由 previews() 决定。
            description: "按源文件里的 `// @@SPLIT: <目标路径>` 注释头，把内容分发到各目标文件。\
                          标记行本身不写入任何文件；标记之前的内容归属源文件；多个块指向同一路径时按顺序追加合并。\
                          路径相对启动目录。执行后源文件被就地改写（只保留未标记部分），目标文件被写入/覆盖。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要拆分的源文件路径（相对启动目录）" }
                },
                "required": ["path"]
            }),
        }
    }

    /// 会改源文件、写目标文件 —— 是写操作，要过审批。用 `Note` 预览（而不是 diff）：
    /// 「一份文件变多份」用单文件 diff 表达不了，列清单更清楚。
    fn previews(&self) -> bool {
        true
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let raw = require_str(&input, "path")?;
        let src_abs = env.sandbox.resolve(raw)?;
        let content = std::fs::read_to_string(&src_abs).map_err(|e| {
            ToolError::new("IO", format!("读取 {} 失败: {e}", env.sandbox.display(&src_abs)))
        })?;

        let (kept, targets) = split_content(&content);
        let src_display = env.sandbox.display(&src_abs);

        // 清单：源文件（截短后剩几行）+ 每个目标（几行）。目标路径也要过一遍沙箱，
        // 越界就在预览阶段报错 —— 别等点了「确认」才说路径不合法。
        let mut rows = vec![format!(
            "<tr><td class='src'>{}</td><td>截短为 {} 行</td></tr>",
            esc(&src_display),
            kept.lines().count()
        )];
        for (path, body) in &targets {
            let shown = preview_target(env, path)?;
            rows.push(format!(
                "<tr><td>{}</td><td>{} 行</td></tr>",
                esc(&shown),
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

        Ok(Some(Preview::Note(Note {
            summary: format!("拆分 {src_display} → {} 个文件", targets.len()),
            html,
        })))
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let raw = require_str(&input, "path")?;
        let src_abs = env.sandbox.resolve(raw)?;

        let content = std::fs::read_to_string(&src_abs).map_err(|e| {
            ToolError::new("IO", format!("读取 {} 失败: {e}", env.sandbox.display(&src_abs)))
        })?;

        let (kept, targets) = split_content(&content);

        // 先把所有目标路径解析并校验完，再落盘：半路发现一个越界路径就中止，
        // 不至于留下一半写了一半没写。
        let mut resolved: Vec<(PathBuf, String)> = Vec::new();
        for (path, body) in &targets {
            let abs = env.sandbox.resolve_for_write(path, true)?;
            resolved.push((abs, body.clone()));
        }

        let mut parts: Vec<(String, usize)> = Vec::new();
        for (abs, body) in &resolved {
            std::fs::create_dir_all(abs.parent().unwrap_or_else(|| Path::new(".")))
                .map_err(|e| ToolError::new("IO", format!("创建目录失败: {e}")))?;
            std::fs::write(abs, body)
                .map_err(|e| ToolError::new("IO", format!("写入 {} 失败: {e}", env.sandbox.display(abs))))?;
            parts.push((env.sandbox.display(abs), body.lines().count()));
        }

        // 源文件：只留未标记部分。这一步放在最后 —— 目标都写成功了才动源文件。
        std::fs::write(&src_abs, &kept)
            .map_err(|e| ToolError::new("IO", format!("回写源文件失败: {e}")))?;

        let mut all: Vec<(String, usize)> = vec![(env.sandbox.display(&src_abs), kept.lines().count())];
        all.extend(parts);

        Ok(Outcome { parts: all }.render())
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 预览用：校验目标路径合法并返回展示路径，**不创建任何目录**。
fn preview_target(env: &Env, path: &str) -> Result<String, ToolError> {
    let abs = env.sandbox.resolve_preview(path)?;
    Ok(env.sandbox.display(&abs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::{all, Env, Staging};
    use std::time::Duration;

    fn env(tag: &str) -> (Env, PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-split-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let env = Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        (env, std::fs::canonicalize(&d).unwrap())
    }

    fn tool() -> std::sync::Arc<dyn LocalTool> {
        all().into_iter().find(|t| t.meta().full_name() == "fs.split_file").unwrap()
    }

    /// 纯函数：头之前归源、之后归目标，头本身不出现。
    #[test]
    fn split_content_routes_blocks() {
        let src = "head\n// @@SPLIT: a.rs\nA1\nA2\n// @@SPLIT: b.rs\nB1\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, "head\n");
        assert_eq!(targets[0], ("a.rs".to_string(), "A1\nA2\n".to_string()));
        assert_eq!(targets[1], ("b.rs".to_string(), "B1\n".to_string()));
    }

    /// 多个块指向同一路径要**追加合并**，且顺序保留。
    #[test]
    fn split_content_merges_repeated_targets() {
        let src = "// @@SPLIT: a.rs\nA\n// @@SPLIT: b.rs\nB\n// @@SPLIT: a.rs\nC\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, "");
        assert_eq!(targets.len(), 2, "同名目标只算一个");
        assert_eq!(targets[0], ("a.rs".to_string(), "A\nC\n".to_string()));
        assert_eq!(targets[1], ("b.rs".to_string(), "B\n".to_string()));
    }

    /// 没有标记的文件：内容原样留在源文件，不产生任何目标。
    #[test]
    fn split_content_without_markers_keeps_everything() {
        let src = "just\nsome\nlines\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, src);
        assert!(targets.is_empty());
    }

    /// CRLF 要原样保留，不替用户改换行符。
    #[test]
    fn split_content_preserves_crlf() {
        let src = "head\r\n// @@SPLIT: a.rs\r\nA\r\n";
        let (kept, targets) = split_content(src);
        assert_eq!(kept, "head\r\n");
        assert_eq!(targets[0].1, "A\r\n");
    }

    #[tokio::test]
    async fn invoke_writes_targets_and_truncates_source() {
        let (e, d) = env("basic");
        std::fs::write(
            d.join("main.rs"),
            "use x;\n// @@SPLIT: out/a.rs\nmod a;\n// @@SPLIT: out/b.rs\nmod b;\n",
        )
        .unwrap();

        let out = tool()
            .invoke(&e, &ToolCtx::default(), json!({"path":"main.rs"}))
            .await
            .unwrap();
        assert!(out.contains("拆分完成"), "{out}");
        assert_eq!(std::fs::read_to_string(d.join("main.rs")).unwrap(), "use x;\n");
        assert_eq!(std::fs::read_to_string(d.join("out/a.rs")).unwrap(), "mod a;\n");
        assert_eq!(std::fs::read_to_string(d.join("out/b.rs")).unwrap(), "mod b;\n");
    }

    /// 目标路径越界要在**写任何文件之前**被拒，源文件保持原样。
    #[tokio::test]
    async fn invoke_denies_escape_without_touching_anything() {
        let (e, d) = env("deny");
        let original = "head\n// @@SPLIT: ../escape.rs\nbad\n";
        std::fs::write(d.join("main.rs"), original).unwrap();

        let err = tool()
            .invoke(&e, &ToolCtx::default(), json!({"path":"main.rs"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "PATH_DENIED", "{err}");
        assert_eq!(
            std::fs::read_to_string(d.join("main.rs")).unwrap(),
            original,
            "被拒时源文件必须原封不动"
        );
    }

    #[tokio::test]
    async fn invoke_reports_missing_source() {
        let (e, _d) = env("missing");
        // 源文件不存在：沙箱解析阶段就会拒绝（`resolve` 要求路径可达），
        // 报错文案里带原始文件名即可 —— 关键是别静默成功。
        let err = tool()
            .invoke(&e, &ToolCtx::default(), json!({"path":"nope.rs"}))
            .await
            .unwrap_err();
        assert!(err.message.contains("nope.rs"), "{err}");
    }

    /// 预览**不改动任何文件** —— 这是审批卡片的地基。
    #[tokio::test]
    async fn preview_does_not_touch_anything() {
        let (e, d) = env("preview");
        let original = "head\n// @@SPLIT: out/a.rs\nmod a;\n";
        std::fs::write(d.join("main.rs"), original).unwrap();

        let pv = tool()
            .plan(&e, &ToolCtx::default(), json!({"path":"main.rs"}))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(std::fs::read_to_string(d.join("main.rs")).unwrap(), original);
        assert!(!d.join("out").exists(), "预览不该创建目标");
        assert!(pv.summary().contains("main.rs"), "摘要要带源文件: {}", pv.summary());
        assert!(pv.html().contains("out/a.rs"), "卡片要列出目标: {}", pv.html());
        assert!(pv.html().contains("预览不改动任何文件"));
        for bad in ["src=\"http", "href=\"http", "<link", "<script"] {
            assert!(!pv.html().contains(bad), "不该出现 {bad}");
        }
    }

    /// 越界目标路径要在**预览阶段**就报错，让人当场看到，而不是点了确认才被拒。
    #[tokio::test]
    async fn preview_rejects_escaping_target() {
        let (e, d) = env("preview-deny");
        std::fs::write(d.join("main.rs"), "// @@SPLIT: ../escape.rs\nbad\n").unwrap();
        let err = tool()
            .plan(&e, &ToolCtx::default(), json!({"path":"main.rs"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "PATH_DENIED", "{err}");
    }
}
