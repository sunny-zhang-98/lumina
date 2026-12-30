//! 移动工具：把源文件的一段行范围剪切出来，插入到目标文件的指定行之后。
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
//! 用 `Note`（自包含 HTML）展示被搬走的代码原文。移动跨两个文件，
//! 单文件 diff 表达不了，所以不用 `Change`。

use super::require_str;
use crate::plugins::protocol::ToolTpl;
use crate::tools::shell::Sandbox;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct MoveLines;

/// 移动的解析结果：两个文件内容 + 要搬的文本。纯数据，不碰磁盘。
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
fn check_line_range(start: usize, end: usize, n: usize, what: &str) -> Result<(), String> {
    if start == 0 || end == 0 {
        return Err(format!("{what}的行号从 1 开始，不接受 0"));
    }
    if start > end {
        return Err(format!("{what}的起始行 {start} 大于结束行 {end}"));
    }
    if end > n {
        return Err(format!(
            "{what}只有 {n} 行，要移动的 {start}..{end} 超出范围"
        ));
    }
    Ok(())
}

/// 纯函数：算出移动后的源、目标内容与被搬走的文本。
fn split_move(
    from_content: &str,
    to_content: &str,
    same_file: bool,
    start_line: usize,
    end_line: usize,
    insert_after: usize,
) -> Result<(String, String, String, usize), String> {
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
            return Err(format!(
                "目标文件只有 {} 行，插入位置 {insert_after}（插到第 N 行之后）超出范围",
                to_lines.len()
            ));
        }
        insert_into(to_content, &moved, insert_after)
    };

    Ok((from_after, to_after, moved, moved_count))
}

/// 在 `content` 的第 `insert_after` 行之后插入 `moved`。
/// `insert_after == 0` 表示插到最前面。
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

/// 读文件、算移动方案。
fn build_plan(sandbox: &Sandbox, input: &Value) -> Result<MovePlan, String> {
    let from_raw = require_str(input, "from")?;
    let to_raw = require_str(input, "to")?;
    let start_line = require_usize(input, "start_line")?;
    let end_line = require_usize(input, "end_line")?;
    let insert_after = require_usize(input, "insert_after")?;

    let from_abs = sandbox.resolve(from_raw)?;
    let from_content =
        std::fs::read_to_string(&from_abs).map_err(|e| format!("读取 {from_raw} 失败: {e}"))?;
    let from_display = sandbox.display(&from_abs);

    // 判断是否同一文件：比较沙箱解析后的绝对路径。
    // 目标可能还不存在，用 `resolve_preview`（校验但不建目录）拿到绝对路径来比对。
    let to_abs = sandbox.resolve_preview(to_raw)?;
    let to_display = sandbox.display(&to_abs);
    let same_file = to_display == from_display;

    let to_content = if same_file {
        from_content.clone()
    } else {
        std::fs::read_to_string(&to_abs).map_err(|e| format!("读取 {to_raw} 失败: {e}"))?
    };

    let (from_after, to_after, moved, moved_count) = split_move(
        &from_content,
        &to_content,
        same_file,
        start_line,
        end_line,
        insert_after,
    )?;

    Ok(MovePlan {
        from_after,
        to_after,
        moved,
        from_display,
        to_display,
        moved_count,
    })
}

fn require_usize(input: &Value, key: &str) -> Result<usize, String> {
    input[key]
        .as_u64()
        .map(|v| v as usize)
        .ok_or_else(|| format!("缺少 `{key}` 参数，或它不是非负整数"))
}

/// 移动行的预览模板：把将被搬走的代码原文列出来（`{% for l in lines %}`）。
///
/// 与旧版 `render_preview` 的 HTML 一字不差地等价，只是改由模板渲染 ——
/// 数据放在 `tpl.preview` 的输入里，模板来自工具声明。
const MOVE_PREVIEW_TPL: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root { color-scheme: light dark; }
body { margin:0; font:13px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }
.hd { padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa; }
.path { font-weight:600; }
.rm { color:#cf222e; }
.sec { padding:6px 12px; border-top:1px solid #d0d7de; }
.sec.ttl { background:#f6f8fa; color:#57606a; }
.moved { background:#eef6ff; }
.mrow { padding:0 12px; white-space:pre; }
.warn { padding:8px 12px; background:#fff8c5; border-top:1px solid #d0d7de; color:#57606a; }
@media (prefers-color-scheme: dark) {
  body { background:#0d1117; color:#e6edf3; }
  .hd, .sec.ttl, .warn { background:#161b22; border-color:#30363d; }
  .moved { background:#0c2d6b; }
}
</style></head>
<body>
<div class="hd">移动 <span class="rm">{{ count }} 行</span>：<span class="path">{{ from }}</span> → <span class="path">{{ to }}</span></div>
<div class="sec ttl">将被移动的代码（{{ count }} 行，不再留在原位）</div>
<div class="sec moved">{% for l in lines %}<div class="mrow">{{ l }}</div>{% endfor %}</div>
<div class="warn">预览不改动任何文件。批准后按上述范围剪切并插入到目标位置。</div>
</body></html>"#;

/// 渲染用：摘掉行尾换行，避免 `white-space:pre` 多断一次行。
fn visible(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

#[async_trait]
impl Tool for MoveLines {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.move_lines".into(),
            chinese_name: "移动行".into(),
            group: "文件.写入".into(),
            description: "把源文件的一段行范围剪切出来，插入到目标文件的指定行之后。\
                          start_line / end_line 为 1-based 含两端；insert_after 表示插到第 N 行之后，\
                          0 表示插到文件开头。源与目标可以是同一个文件。路径相对工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "源文件路径（相对工作目录）" },
                    "start_line": { "type": "integer", "description": "要移动的起始行号（1-based，含）" },
                    "end_line": { "type": "integer", "description": "要移动的结束行号（1-based，含）" },
                    "to": { "type": "string", "description": "目标文件路径（相对工作目录）" },
                    "insert_after": { "type": "integer", "description": "插入到目标文件第几行之后（0 = 文件开头）" }
                },
                "required": ["from", "start_line", "end_line", "to", "insert_after"]
            }),
            tpl: ToolTpl {
                preview: Some(MOVE_PREVIEW_TPL.to_string()),
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">移动</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ from }}:{{ start_line }}-{{ end_line }}</code><span style="color:var(--ds-text-dim)">→</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ to }}:{{ insert_after }}</code></div>"#
                        .into(),
                ),
                args_label: Some("{{ from }} 第 {{ start_line }}-{{ end_line }} 行 → {{ to }} 第 {{ insert_after }} 行后".into()),
                ..Default::default()
            },
            resources: vec![
                crate::sop::spec::ResourceDecl {
                    param: "from".into(),
                    kind: "path".into(),
                    access: crate::sop::spec::ResourceAccess::Delete,
                },
                crate::sop::spec::ResourceDecl {
                    param: "to".into(),
                    kind: "path".into(),
                    access: crate::sop::spec::ResourceAccess::Create,
                },
            ],
            write: true,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    /// 写操作，走审批。预览数据里带「将被移动的代码原文」。
    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<Value> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let plan = build_plan(&sandbox, &input).ok()?;
        let insert_after = input["insert_after"].as_u64().unwrap_or(0);

        let lines: Vec<String> = lines_of(&plan.moved)
            .iter()
            .map(|l| visible(l).to_string())
            .collect();

        Some(json!({
            "kind": "move",
            "summary": format!(
                "移动 {} 行：{} → {} 第 {} 行后",
                plan.moved_count, plan.from_display, plan.to_display, insert_after,
            ),
            "count": plan.moved_count,
            "from": plan.from_display,
            "to": plan.to_display,
            "lines": lines,
        }))
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let plan = build_plan(&sandbox, &input)?;

        // 先解析并校验两个目标路径（含可能的新建目录），再落盘。
        let from_abs = sandbox.resolve(input["from"].as_str().unwrap_or(""))?;
        let to_abs = if plan.from_display == plan.to_display {
            from_abs.clone()
        } else {
            sandbox.resolve_for_write(input["to"].as_str().unwrap_or(""), true)?
        };

        if plan.from_display == plan.to_display {
            // 同文件：`to_after` 才是最终内容（先删后插的结果），写它。
            std::fs::write(&from_abs, &plan.to_after)
                .map_err(|e| format!("写入 {} 失败: {e}", plan.from_display))?;
        } else {
            // 跨文件：先写源，再写目标
            std::fs::write(&from_abs, &plan.from_after)
                .map_err(|e| format!("写入 {} 失败: {e}", plan.from_display))?;
            if let Some(parent) = to_abs.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
            }
            std::fs::write(&to_abs, &plan.to_after)
                .map_err(|e| format!("写入 {} 失败: {e}", plan.to_display))?;
        }

        Ok(ToolOutcome::text(format!(
            "已移动 {} 行：{} → {}",
            plan.moved_count, plan.from_display, plan.to_display
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-move-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        (
            ToolContext {
                session_id: "s".into(),
                tool_use_id: "t1".into(),
                workspace_root: Some(d.to_string_lossy().into_owned()),
                staging: Default::default(),
                ..Default::default()
            },
            d,
        )
    }

    async fn run(ctx: &ToolContext, input: Value) -> Result<String, String> {
        MoveLines.execute_with(input, ctx).await.map(|o| o.content)
    }

    // ── 纯函数：跨文件 ────────────────────────────────────────────────────

    #[test]
    fn split_move_across_files() {
        let (from, to, moved, n) = split_move("a\nb\nc\n", "x\ny\n", false, 2, 2, 1).unwrap();
        assert_eq!(from, "a\nc\n", "源文件删掉第 2 行");
        assert_eq!(to, "x\nb\ny\n", "插到目标第 1 行之后");
        assert_eq!(moved, "b\n");
        assert_eq!(n, 1);
    }

    #[test]
    fn split_move_inserts_at_top() {
        let (_, to, _, _) = split_move("a\nb\n", "x\ny\n", false, 1, 1, 0).unwrap();
        assert_eq!(to, "a\nx\ny\n");
    }

    // ── 纯函数：同文件 ────────────────────────────────────────────────────

    /// 同文件下移：插入点在被删区间**之后**，行号要减去被搬走的行数。
    /// 这是这段逻辑里最容易错的一处 —— 不换算的话搬完位置就跑偏了。
    #[test]
    fn split_move_within_same_file_moves_down() {
        // 把第 1 行搬到第 3 行之后
        let (from, to, _, _) = split_move("a\nb\nc\nd\n", "", true, 1, 1, 3).unwrap();
        assert_eq!(from, "b\nc\nd\n");
        assert_eq!(to, "b\nc\na\nd\n", "a 落到原第 3 行（c）之后");
    }

    /// 同文件上移：插入点在删除区间**之前**，行号不变。
    #[test]
    fn split_move_within_same_file_moves_up() {
        // 把第 4 行搬到第 1 行之后
        let (from, to, _, _) = split_move("a\nb\nc\nd\n", "", true, 4, 4, 1).unwrap();
        assert_eq!(from, "a\nb\nc\n");
        assert_eq!(to, "a\nd\nb\nc\n");
    }

    #[test]
    fn split_move_within_same_file_to_top() {
        let (_, to, _, _) = split_move("a\nb\nc\n", "", true, 3, 3, 0).unwrap();
        assert_eq!(to, "c\na\nb\n");
    }

    #[test]
    fn split_move_rejects_out_of_range() {
        // 源文件只有 3 行，要搬 5..5
        assert!(split_move("a\nb\nc\n", "x\n", false, 5, 5, 0).is_err());
        // start > end
        assert!(split_move("a\nb\nc\n", "x\n", false, 3, 1, 0).is_err());
        // 目标只有 2 行，插到第 9 行之后
        assert!(split_move("a\nb\nc\n", "x\ny\n", false, 1, 1, 9).is_err());
    }

    // ── 落盘 ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn execute_moves_across_files() {
        let (c, d) = ctx("exec-cross");
        std::fs::write(d.join("from.txt"), "a\nb\nc\n").unwrap();
        std::fs::write(d.join("to.txt"), "x\n").unwrap();

        run(
            &c,
            json!({
                "from":"from.txt","to":"to.txt",
                "start_line":2,"end_line":2,"insert_after":1
            }),
        )
        .await
        .unwrap();

        assert_eq!(
            std::fs::read_to_string(d.join("from.txt")).unwrap(),
            "a\nc\n"
        );
        assert_eq!(std::fs::read_to_string(d.join("to.txt")).unwrap(), "x\nb\n");
    }

    #[tokio::test]
    async fn execute_moves_within_same_file() {
        let (c, d) = ctx("exec-same");
        std::fs::write(d.join("f.txt"), "a\nb\nc\nd\n").unwrap();
        run(
            &c,
            json!({
                "from":"f.txt","to":"f.txt",
                "start_line":1,"end_line":1,"insert_after":3
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("f.txt")).unwrap(),
            "b\nc\na\nd\n"
        );
    }

    /// 预览绝不碰磁盘，但要能显示搬了什么。
    #[tokio::test]
    async fn preview_shows_moved_code_and_touches_nothing() {
        let (c, d) = ctx("preview");
        std::fs::write(d.join("from.txt"), "a\nb\nc\n").unwrap();
        std::fs::write(d.join("to.txt"), "x\n").unwrap();

        let pv = MoveLines
            .preview(
                json!({
                    "from":"from.txt","to":"to.txt",
                    "start_line":2,"end_line":2,"insert_after":1
                }),
                &c,
            )
            .await
            .expect("搬到别处必须有预览");
        assert_eq!(pv["kind"], "move");
        assert_eq!(pv["count"], 1);
        assert_eq!(pv["lines"][0], "b", "预览要列出被搬走的代码原文: {pv}");
        assert_eq!(
            std::fs::read_to_string(d.join("from.txt")).unwrap(),
            "a\nb\nc\n"
        );
        assert_eq!(std::fs::read_to_string(d.join("to.txt")).unwrap(), "x\n");
    }

    #[tokio::test]
    async fn execute_denies_escape() {
        let (c, d) = ctx("escape");
        std::fs::write(d.join("f.txt"), "a\n").unwrap();
        let err = run(
            &c,
            json!({
                "from":"../outside.txt","to":"f.txt",
                "start_line":1,"end_line":1,"insert_after":0
            }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("..") || err.contains("工作目录"), "{err}");
        assert_eq!(std::fs::read_to_string(d.join("f.txt")).unwrap(), "a\n");
    }
}
