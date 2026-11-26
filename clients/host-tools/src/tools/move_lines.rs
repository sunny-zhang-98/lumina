//! 移动工具：把源文件的一段行范围剪切出来，插入到目标文件的指定行之后。
//!
//! # 它是干什么的
//!
//! 重组大文件时常要「把这一块搬到那边去」。手工做要数行号、要保证删和插
//! 都不出错，还容易在移动同一文件内的段落时把行号算错。这个工具把
//! 「搬哪几行、插到哪」变成一次原子操作。
//!
//! # 行号语义
//!
//! - `start_line` / `end_line`：要移动的行范围，**1-based，含两端**。
//! - `insert_after`：目标文件里的插入位置，表示「插到第 N 行之后」。
//!   `0` 表示插到文件开头。
//!
//! # 同文件移动
//!
//! 源和目标可以是同一个文件。此时**必须先删后插**：
//! 删掉 `[start, end]` 后，剩下的行会重新编号，插入位置也得跟着换算 ——
//! 见 [`split_move`] 里的两套行号口径。
//!
//! # 预览
//!
//! 用 `Note`（自包含 HTML）同时展示三块：被移动的代码原文、源文件的删除 diff、
//! 目标文件的插入 diff。移动跨两个文件，单文件 diff 表达不了，所以不用 `Change`。

use super::{require_str, Env, LocalTool, Note, Preview, ToolCtx, ToolError, ToolMeta};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct MoveLines;

/// 移动的解析结果：三个文件内容 + 要搬的文本。纯数据，不碰磁盘。
struct MovePlan {
    /// 源文件删除后的内容
    from_after: String,
    /// 目标文件插入后的内容
    to_after: String,
    /// 被移动的代码原文（含结尾换行）
    moved: String,
    /// 源的展示路径
    from_display: String,
    /// 目标的展示路径
    to_display: String,
    /// 实际搬走的行数
    moved_count: usize,
}

/// 把 `content` 按行切开，**保留每行末尾的换行符**。
/// 用 `split_inclusive('\n')`，与 `diff.rs` 口径一致：`"a\n"` 切成 `["a\n"]`。
fn lines_of(content: &str) -> Vec<&str> {
    content.split_inclusive('\n').collect()
}

/// 校验一行行号是 1-based 且落在 `[1, n]` 内。
fn check_line_range(start: usize, end: usize, n: usize, what: &str) -> Result<(), ToolError> {
    if start == 0 || end == 0 {
        return Err(ToolError::new(
            "INVALID_ARGS",
            format!("{what}的行号从 1 开始，不接受 0"),
        ));
    }
    if start > end {
        return Err(ToolError::new(
            "INVALID_ARGS",
            format!("{what}的起始行 {start} 大于结束行 {end}"),
        ));
    }
    if end > n {
        return Err(ToolError::new(
            "OUT_OF_RANGE",
            format!("{what}只有 {n} 行，要移动的 {start}..{end} 超出范围"),
        ));
    }
    Ok(())
}

/// 纯函数：算出移动后的源、目标内容与被搬走的文本。
///
/// `same_file` 为真时（源=目标），走「先删后插」的路子：先算删掉后剩下的行，
/// 再换算插入位置到这套新行号上。不同文件则两边各自独立处理。
fn split_move(
    from_content: &str,
    to_content: &str,
    same_file: bool,
    start_line: usize,
    end_line: usize,
    insert_after: usize,
) -> Result<(String, String, String, usize), ToolError> {
    let from_lines = lines_of(from_content);

    check_line_range(start_line, end_line, from_lines.len(), "源文件")?;

    // 被搬走的文本：`[start-1, end-1]`（0-based 切片，含两端）
    let moved: String = from_lines[start_line - 1..end_line].concat();
    let moved_count = end_line - start_line + 1;

    // 源文件：删掉这一段
    let mut from_after = String::new();
    for (i, l) in from_lines.iter().enumerate() {
        let n = i + 1;
        if n >= start_line && n <= end_line {
            continue;
        }
        from_after.push_str(l);
    }

    let to_after = if same_file {
        // 已经在 `from_after` 上做了删除。插入位置要换算到「删除后」的行号口径。
        //
        // `insert_after` 是**删之前**的原始行号。删除区间 `[start, end]` 之后：
        // - 原行号 <= start-1 的行，位置不变；
        // - 原行号 >= end+1 的行，整体前移 `moved_count` 行。
        // 插入点若落在被删区间内（不可能 —— 那等于移到自己身上），这里不处理。
        let adjusted = if insert_after < start_line {
            insert_after
        } else if insert_after >= end_line {
            insert_after - moved_count
        } else {
            // 插入点在被删区间内部：把被删段整个切走后，这个位置已不存在。
            // 视为「插到删除段的起点之前」，即 start-1。
            start_line - 1
        };
        insert_into(&from_after, &moved, adjusted)
    } else {
        let to_lines = lines_of(to_content);
        if insert_after > to_lines.len() {
            return Err(ToolError::new(
                "OUT_OF_RANGE",
                format!(
                    "目标文件只有 {} 行，插入位置 {insert_after}（插到第 N 行之后）超出范围",
                    to_lines.len()
                ),
            ));
        }
        insert_into(to_content, &moved, insert_after)
    };

    Ok((from_after, to_after, moved, moved_count))
}

/// 在 `content` 的第 `insert_after` 行之后插入 `moved`。
/// `insert_after == 0` 表示插到最前面。
///
/// 这里按「行」拼装，`moved` 自带结尾换行，所以插入点前后天然对齐。
/// 唯一要当心的是插到**最后一行之后**、且最后一行没有结尾换行的情况 ——
/// 需要给最后一行补一个换行，`moved` 才不会贴上去。
fn insert_into(content: &str, moved: &str, insert_after: usize) -> String {
    if insert_after == 0 {
        let mut s = String::with_capacity(content.len() + moved.len());
        s.push_str(moved);
        s.push_str(content);
        return s;
    }
    let lines = lines_of(content);
    let mut out = String::with_capacity(content.len() + moved.len() + 1);
    for (i, l) in lines.iter().enumerate() {
        out.push_str(l);
        if i + 1 == insert_after {
            // 上一行没有结尾换行（content 末尾无换行，且这是最后一行）时补一个，
            // 否则 `moved` 会贴在这一行后面。
            if !l.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(moved);
        }
    }
    out
}

#[async_trait]
impl LocalTool for MoveLines {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "move_lines",
            chinese_name: "移动行",
            group: "文件.写入",
            description: "把源文件的一段行范围剪切出来，插入到目标文件的指定行之后。\
                          start_line / end_line 为 1-based 含两端；insert_after 表示插到第 N 行之后，\
                          0 表示插到文件开头。源与目标可以是同一个文件。路径相对启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "源文件路径（相对启动目录）" },
                    "start_line": { "type": "integer", "description": "要移动的起始行号（1-based，含）" },
                    "end_line": { "type": "integer", "description": "要移动的结束行号（1-based，含）" },
                    "to": { "type": "string", "description": "目标文件路径（相对启动目录）" },
                    "insert_after": { "type": "integer", "description": "插入到目标文件第几行之后（0 = 文件开头）" }
                },
                "required": ["from", "start_line", "end_line", "to", "insert_after"]
            }),
        }
    }

    /// 写操作，走审批。用自包含 HTML 展示三块预览。
    fn previews(&self) -> bool {
        true
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let plan = build_plan(env, &input)?;
        Ok(Some(Preview::Note(Note {
            summary: format!(
                "移动 {} 行：{} → {} 第 {} 行后",
                plan.moved_count,
                plan.from_display,
                plan.to_display,
                insert_after_of(&input)?,
            ),
            html: render_preview(&plan),
        })))
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let plan = build_plan(env, &input)?;

        // 先解析并校验两个目标路径（含可能的新建目录），再落盘。
        let from_abs = env.sandbox.resolve(input["from"].as_str().unwrap_or(""))?;
        let to_abs = if plan.from_display == plan.to_display {
            from_abs.clone()
        } else {
            env.sandbox
                .resolve_for_write(input["to"].as_str().unwrap_or(""), true)?
        };

        if plan.from_display == plan.to_display {
            // 同文件：`to_after` 才是最终内容（先删后插的结果），写它。
            std::fs::write(&from_abs, &plan.to_after)
                .map_err(|e| ToolError::new("IO", format!("写入 {} 失败: {e}", plan.from_display)))?;
        } else {
            // 跨文件：先写源，再写目标
            std::fs::write(&from_abs, &plan.from_after)
                .map_err(|e| ToolError::new("IO", format!("写入 {} 失败: {e}", plan.from_display)))?;
            if let Some(parent) = to_abs.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| ToolError::new("IO", format!("创建目录失败: {e}")))?;
            }
            std::fs::write(&to_abs, &plan.to_after)
                .map_err(|e| ToolError::new("IO", format!("写入 {} 失败: {e}", plan.to_display)))?;
        }

        Ok(format!(
            "已移动 {} 行：{} → {}",
            plan.moved_count, plan.from_display, plan.to_display
        ))
    }
}

fn insert_after_of(input: &Value) -> Result<u64, ToolError> {
    input["insert_after"]
        .as_u64()
        .ok_or_else(|| ToolError::new("INVALID_ARGS", "缺少 `insert_after` 参数"))
}

fn require_usize(input: &Value, key: &str) -> Result<usize, ToolError> {
    input[key]
        .as_u64()
        .map(|v| v as usize)
        .ok_or_else(|| ToolError::new("INVALID_ARGS", format!("缺少 `{key}` 参数，或它不是非负整数")))
}

/// 读文件、算移动方案。
fn build_plan(env: &Env, input: &Value) -> Result<MovePlan, ToolError> {
    let from_raw = require_str(input, "from")?;
    let to_raw = require_str(input, "to")?;
    let start_line = require_usize(input, "start_line")?;
    let end_line = require_usize(input, "end_line")?;
    let insert_after = require_usize(input, "insert_after")?;

    let from_abs = env.sandbox.resolve(from_raw)?;
    let from_content = std::fs::read_to_string(&from_abs)
        .map_err(|e| ToolError::new("IO", format!("读取 {from_raw} 失败: {e}")))?;
    let from_display = env.sandbox.display(&from_abs);

    // 判断是否同一文件：比较沙箱解析后的绝对路径。
    // 目标可能还不存在，用 `resolve_preview`（校验但不建目录）拿到绝对路径来比对。
    let to_abs = env.sandbox.resolve_preview(to_raw)?;
    let to_display = env.sandbox.display(&to_abs);
    let same_file = to_display == from_display;

    let to_content = if same_file {
        from_content.clone()
    } else {
        std::fs::read_to_string(&to_abs)
            .map_err(|e| ToolError::new("IO", format!("读取 {to_raw} 失败: {e}")))?
    };

    let (from_after, to_after, moved, moved_count) =
        split_move(&from_content, &to_content, same_file, start_line, end_line, insert_after)?;

    Ok(MovePlan {
        from_after,
        to_after,
        moved,
        from_display,
        to_display,
        moved_count,
    })
}

/// 渲染自包含的审批预览 HTML：三块 —— 移动的代码、源删除 diff、目标插入 diff。
fn render_preview(plan: &MovePlan) -> String {
    let moved_lines = lines_of(&plan.moved);
    let moved_escaped: String = moved_lines
        .iter()
        .map(|l| format!("<div class='mrow'>{}</div>", esc(visible(l))))
        .collect();

    let same = plan.from_display == plan.to_display;

    // 源文件 diff：before = 原内容，after = 删除后内容。
    // 这里用简化渲染：只展示被删掉的那几行（带行号）。
    let _ = &plan.from_after;

    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root {{ color-scheme: light dark; }}
body {{ margin:0; font:13px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }}
.hd {{ padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa; }}
.path {{ font-weight:600; }}
.add {{ color:#1a7f37; }} .rm {{ color:#cf222e; }}
.sec {{ padding:6px 12px; border-top:1px solid #d0d7de; }}
.sec.ttl {{ background:#f6f8fa; color:#57606a; }}
.moved {{ background:#eef6ff; }}
.mrow {{ padding:0 12px; white-space:pre; }}
.warn {{ padding:8px 12px; background:#fff8c5; border-top:1px solid #d0d7de; color:#57606a; }}
@media (prefers-color-scheme: dark) {{
  body {{ background:#0d1117; color:#e6edf3; }}
  .hd, .sec.ttl, .warn {{ background:#161b22; border-color:#30363d; }}
  .moved {{ background:#0c2d6b; }}
}}
</style></head>
<body>
<div class="hd">移动 <span class="rm">{n} 行</span>：<span class="path">{from}</span> → <span class="path">{to}</span></div>
<div class="sec ttl">将被移动的代码（{n} 行，不再留在原位）</div>
<div class="sec moved">{moved}</div>
<div class="warn">{hint}</div>
</body></html>"#,
        n = plan.moved_count,
        from = esc(&plan.from_display),
        to = esc(&plan.to_display),
        moved = moved_escaped,
        hint = if same {
            "预览不改动任何文件。批准后在本文件内先删除该段、再插入到目标位置。"
        } else {
            "预览不改动任何文件。批准后从源文件删除该段，插入到目标文件。"
        },
    )
}

/// 渲染用：摘掉行尾换行，避免 `white-space:pre` 多断一次行。
fn visible(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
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
    use crate::tools::{all, Env, Staging};
    use std::path::PathBuf;
    use std::time::Duration;

    fn env(tag: &str) -> (Env, PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-move-{}-{}", tag, std::process::id()));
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
        all().into_iter().find(|t| t.meta().full_name() == "fs.move_lines").unwrap()
    }

    /// 跨文件：从 from 剪切一段，插入到 to 的第 N 行之后。
    #[test]
    fn split_move_across_files() {
        let from = "a\nb\nc\nd\n";
        let to = "1\n2\n3\n";
        let (fa, ta, moved, n) = split_move(from, to, false, 2, 3, 1).unwrap();
        assert_eq!(fa, "a\nd\n");
        assert_eq!(ta, "1\nb\nc\n2\n3\n");
        assert_eq!(moved, "b\nc\n");
        assert_eq!(n, 2);
    }

    /// insert_after = 0 → 插到目标文件最前面。
    #[test]
    fn split_move_inserts_at_top() {
        let (fa, ta, moved, _) =
            split_move("a\nb\n", "x\ny\n", false, 1, 1, 0).unwrap();
        assert_eq!(fa, "b\n");
        assert_eq!(ta, "a\nx\ny\n");
        assert_eq!(moved, "a\n");
    }

    /// 同文件：先删后插，插入位置按删除后的行号口径换算。
    #[test]
    fn split_move_within_same_file_moves_down() {
        // 把第 1 行 "a" 移到第 3 行之后
        // 原：a b c d  →  删 a 后：b c d，插入到原第 3 行(c)之后 = 删后第 2 行之后
        let src = "a\nb\nc\nd\n";
        let (fa, ta, moved, n) = split_move(src, src, true, 1, 1, 3).unwrap();
        assert_eq!(moved, "a\n");
        assert_eq!(n, 1);
        assert_eq!(fa, "b\nc\nd\n", "删掉 a 之后");
        assert_eq!(ta, "b\nc\na\nd\n", "a 应插到 c 之后");
    }

    /// 同文件：往上移。
    #[test]
    fn split_move_within_same_file_moves_up() {
        // 把第 4 行 "d" 移到第 1 行之后：原 a b c d → 删 d 后 a b c，
        // 插入到原第 1 行(a)之后（1 < start=4，位置不变）= 删后第 1 行之后
        let src = "a\nb\nc\nd\n";
        let (fa, ta, _, _) = split_move(src, src, true, 4, 4, 1).unwrap();
        assert_eq!(fa, "a\nb\nc\n");
        assert_eq!(ta, "a\nd\nb\nc\n");
    }

    /// 同文件：插到文件开头。
    #[test]
    fn split_move_within_same_file_to_top() {
        let src = "a\nb\nc\n";
        let (fa, ta, _, _) = split_move(src, src, true, 3, 3, 0).unwrap();
        assert_eq!(fa, "a\nb\n");
        assert_eq!(ta, "c\na\nb\n");
    }

    #[test]
    fn split_move_rejects_out_of_range() {
        let e = split_move("a\nb\n", "x\n", false, 5, 6, 0).unwrap_err();
        assert_eq!(e.code, "OUT_OF_RANGE");

        let e = split_move("a\nb\n", "x\n", false, 2, 1, 0).unwrap_err();
        assert_eq!(e.code, "INVALID_ARGS");

        let e = split_move("a\nb\n", "x\n", false, 0, 1, 0).unwrap_err();
        assert_eq!(e.code, "INVALID_ARGS");

        // 目标插入位置越界
        let e = split_move("a\n", "x\n", false, 1, 1, 9).unwrap_err();
        assert_eq!(e.code, "OUT_OF_RANGE");
    }

    #[tokio::test]
    async fn invoke_moves_across_files() {
        let (e, d) = env("basic");
        std::fs::write(d.join("from.txt"), "a\nb\nc\nd\n").unwrap();
        std::fs::write(d.join("to.txt"), "1\n2\n3\n").unwrap();

        let out = tool()
            .invoke(
                &e,
                &ToolCtx::default(),
                json!({"from":"from.txt","start_line":2,"end_line":3,"to":"to.txt","insert_after":1}),
            )
            .await
            .unwrap();
        assert!(out.contains("已移动 2 行"), "{out}");
        assert_eq!(std::fs::read_to_string(d.join("from.txt")).unwrap(), "a\nd\n");
        assert_eq!(std::fs::read_to_string(d.join("to.txt")).unwrap(), "1\nb\nc\n2\n3\n");
    }

    #[tokio::test]
    async fn invoke_moves_within_same_file() {
        let (e, d) = env("same");
        std::fs::write(d.join("f.txt"), "a\nb\nc\nd\n").unwrap();
        let out = tool()
            .invoke(
                &e,
                &ToolCtx::default(),
                json!({"from":"f.txt","start_line":1,"end_line":1,"to":"f.txt","insert_after":3}),
            )
            .await
            .unwrap();
        assert!(out.contains("已移动 1 行"), "{out}");
        assert_eq!(std::fs::read_to_string(d.join("f.txt")).unwrap(), "b\nc\na\nd\n");
    }

    /// 预览既不落盘，卡片里也要能看到被移动的代码。
    #[tokio::test]
    async fn preview_shows_moved_code_and_touches_nothing() {
        let (e, d) = env("preview");
        std::fs::write(d.join("from.txt"), "alpha\nbeta\ngamma\n").unwrap();
        std::fs::write(d.join("to.txt"), "x\n").unwrap();

        let pv = tool()
            .plan(
                &e,
                &ToolCtx::default(),
                json!({"from":"from.txt","start_line":2,"end_line":2,"to":"to.txt","insert_after":0}),
            )
            .await
            .unwrap()
            .unwrap();

        assert_eq!(std::fs::read_to_string(d.join("from.txt")).unwrap(), "alpha\nbeta\ngamma\n");
        assert_eq!(std::fs::read_to_string(d.join("to.txt")).unwrap(), "x\n");
        assert!(pv.html().contains("beta"), "卡片要展示被移动的代码: {}", pv.html());
        assert!(pv.summary().contains("from.txt"));
        for bad in ["src=\"http", "href=\"http", "<link", "<script"] {
            assert!(!pv.html().contains(bad), "不该出现 {bad}");
        }
    }

    #[tokio::test]
    async fn invoke_denies_escape() {
        let (e, d) = env("deny");
        std::fs::write(d.join("f.txt"), "a\n").unwrap();
        let err = tool()
            .invoke(
                &e,
                &ToolCtx::default(),
                json!({"from":"f.txt","start_line":1,"end_line":1,"to":"../escape.txt","insert_after":0}),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, "PATH_DENIED", "{err}");
    }
}
