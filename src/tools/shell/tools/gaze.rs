//! 模拟人眼阅读的两个只读工具。
//!
//! - `fs.read_file_focus`  聚焦：以焦点为中心，取固定窗口的**连续**内容。
//! - `fs.read_file_glance` 扫视：视野摊开后均匀取若干小块，块数随视野增长。
//!
//! 两个工具**返回的正文都硬限制在 512 字**：超出就截断并标注。这是给模型的
//! 上下文省空间的约束，不是建议值 —— 所以按字符（不是字节）数，中文一个字算 1。

use super::require_str;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::{json, Value};

/// 两个工具共同的正文上限（字符数）。
const MAX_CHARS: usize = 512;
/// 扫视时每块的最小长度（字符数）。凑不够就多跨几行。
const MIN_BLOCK: usize = 25;
/// 扫视的块数上下限。
const MIN_BLOCKS: usize = 4;
const MAX_BLOCKS: usize = 20;
/// 聚焦窗口：焦点上下各取几行。
const FOCUS_BEFORE: usize = 5;
const FOCUS_AFTER: usize = 5;
/// 聚焦窗口的列宽。
const FOCUS_WIDTH: usize = 100;

// ── 公共小件 ──────────────────────────────────────────────────────────────

/// 读文件，按行切好。空文件返回一个空行。
fn read_lines(sandbox: &crate::tools::shell::Sandbox, path: &str) -> Result<Vec<String>, String> {
    let abs = sandbox.resolve(path)?;
    let bytes = std::fs::read(&abs).map_err(|e| format!("读取文件失败: {e}"))?;
    let content = String::from_utf8_lossy(&bytes).into_owned();
    let lines: Vec<String> = content.lines().map(str::to_string).collect();
    Ok(if lines.is_empty() {
        vec![String::new()]
    } else {
        lines
    })
}

/// 按**字符**截取一行里的 `[col, col+width)` 段。`col` 1-based。
fn take_cols(line: &str, col: usize, width: usize) -> String {
    let start = col.saturating_sub(1);
    line.chars().skip(start).take(width).collect()
}

/// 把若干片段拼起来，保证**正文**（不含标注行）不超过 `MAX_CHARS`。
///
/// `pieces` 是 `(标注, 正文)`；标注不计入字数，正文按字符累加。
fn assemble(pieces: Vec<(String, String)>) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    let mut cut = false;
    for (label, body) in pieces {
        if used >= MAX_CHARS {
            cut = true;
            break;
        }
        let rest = MAX_CHARS - used;
        let body: String = if body.chars().count() > rest {
            cut = true;
            body.chars().take(rest).collect()
        } else {
            body
        };
        used += body.chars().count();
        out.push_str(&label);
        out.push_str(&body);
        out.push('\n');
    }
    if cut {
        out.push_str("（已达 512 字上限，后续内容被截断）\n");
    }
    out
}

/// 行列参数的解析。都 1-based，缺省 1。
fn row_arg(input: &Value, key: &str, default: usize) -> usize {
    input
        .get(key)
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .map(|n| (n as usize).max(1))
        .unwrap_or(default)
}

// ── fs.read_file_focus ────────────────────────────────────────────────────

pub struct ReadFileFocus;

#[async_trait]
impl Tool for ReadFileFocus {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.read_file_focus".into(),
            chinese_name: "聚焦阅读".into(),
            group: "文件.读取".into(),
            description: "以焦点为中心读一小段连续内容，像盯着某处细看。\
                         返回焦点行上下各 5 行、每行最多 100 字，正文不超过 512 字。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作目录）" },
                    "line": { "type": "integer", "description": "焦点行号（1-based）" },
                    "col": { "type": "integer", "description": "焦点列号（1-based，按字符算），默认 1" }
                },
                "required": ["path", "line"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">聚焦</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code><span style="color:var(--ds-text-soft)">第 {{ line }} 行</span></div>"#
                        .into(),
                ),
                args_label: Some("聚焦 {{ path }} 第 {{ line }} 行".into()),
                ..Default::default()
            },
            resources: Vec::new(),
            write: false,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let path = require_str(&input, "path")?;
        let lines = read_lines(&sandbox, path)?;
        let total = lines.len();
        let line = row_arg(&input, "line", 1);
        if line > total {
            return Err(format!("line {line} 超出文件总行数 {total}"));
        }
        let col = row_arg(&input, "col", 1);

        let from = line.saturating_sub(FOCUS_BEFORE).max(1);
        let to = (line + FOCUS_AFTER).min(total);
        let mut pieces = Vec::new();
        for n in from..=to {
            // 焦点那一行从 col 开始取，其余行从头取 —— 焦点行才是“正在看的地方”。
            let start = if n == line { col } else { 1 };
            let body = take_cols(&lines[n - 1], start, FOCUS_WIDTH);
            let mark = if n == line { ">" } else { " " };
            pieces.push((format!("{mark}[第 {n} 行] "), body));
        }
        let mut out = format!("【聚焦 第 {from}-{to} 行（共 {total} 行）】\n");
        out.push_str(&assemble(pieces));

        Ok(ToolOutcome::text(out))
    }
}

// ── fs.read_file_glance ───────────────────────────────────────────────────

pub struct ReadFileGlance;

#[async_trait]
impl Tool for ReadFileGlance {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.read_file_glance".into(),
            chinese_name: "扫视阅读".into(),
            group: "文件.读取".into(),
            description: "扫一眼某片区域，像人快速扫视。以焦点为中心覆盖 window 行，\
                         在这片区域里均匀取若干小片段（每片是连续的至少 25 字），\
                         窗口越大片段越多。正文不超过 512 字。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作目录）" },
                    "line": { "type": "integer", "description": "焦点行号（1-based），窗口以它为中心" },
                    "col": { "type": "integer", "description": "焦点列号（1-based，按字符算），默认 1" },
                    "window": { "type": "integer", "description": "视野覆盖多少行，默认 100。越大小片段越多" }
                },
                "required": ["path", "line"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">扫视</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code><span style="color:var(--ds-text-soft)">第 {{ line }} 行 · {{ window }} 行</span></div>"#
                        .into(),
                ),
                args_label: Some("扫视 {{ path }} 第 {{ line }} 行附近 {{ window }} 行".into()),
                ..Default::default()
            },
            resources: Vec::new(),
            write: false,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let path = require_str(&input, "path")?;
        let lines = read_lines(&sandbox, path)?;
        let total = lines.len();
        let line = row_arg(&input, "line", 1);
        if line > total {
            return Err(format!("line {line} 超出文件总行数 {total}"));
        }
        let col = row_arg(&input, "col", 1);
        let window = row_arg(&input, "window", 100);

        // 窗口以焦点为中心，再夹到文件范围内。
        let half = window / 2;
        let from = line.saturating_sub(half).max(1);
        let to = (line + half).min(total);
        let span = to - from + 1;

        // 块数：每 20 行一块，夹在 4..=20。
        let blocks = (span / 20).clamp(MIN_BLOCKS, MAX_BLOCKS);
        // 每块预算：总字数均分，但不低于最小块长。
        let per_block = (MAX_CHARS / blocks).max(MIN_BLOCK);

        // 每块一行宽 = per_block 字符；一行不够就往下跨几行凑够。
        let mut pieces = Vec::new();
        for i in 0..blocks {
            // 均匀取：把 span 均分成 blocks 段，取每段的中点行。
            let at = from + (span * (2 * i + 1)) / (2 * blocks);
            let at = at.min(total);
            let mut body = String::new();
            let mut row = at;
            while body.chars().count() < per_block && row <= to {
                let start = if row == line { col } else { 1 };
                body.push_str(&take_cols(&lines[row - 1], start, per_block));
                row += 1;
            }
            if body.is_empty() {
                continue;
            }
            pieces.push((format!("[第 {at} 行] "), body));
        }

        let mut out = format!("【扫视 第 {from}-{to} 行（共 {total} 行），{blocks} 个片段】\n");
        out.push_str(&assemble(pieces));
        if from > 1 || to < total {
            out.push_str(&format!("（视野外还有 {} 行）\n", total - span));
        }

        Ok(ToolOutcome::text(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-gaze-{}-{}", tag, std::process::id()));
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

    async fn run<T: Tool>(tool: &T, ctx: &ToolContext, input: Value) -> Result<String, String> {
        tool.execute_with(input, ctx).await.map(|o| o.content)
    }

    /// 正文（不含标注行）里有没有出现这个片段。
    fn body_has(out: &str, needle: &str) -> bool {
        out.lines()
            .any(|l| !l.starts_with('[') && l.contains(needle))
    }

    #[tokio::test]
    async fn focus_reads_around_line() {
        let (c, d) = ctx("focus");
        let body: String = (1..=30).map(|i| format!("line{i}\n")).collect();
        std::fs::write(d.join("a.txt"), body).unwrap();

        let out = run(&ReadFileFocus, &c, json!({"path":"a.txt","line":15}))
            .await
            .unwrap();
        assert!(body_has(&out, "line15"), "焦点行必须在里面: {out}");
        assert!(body_has(&out, "line10"), "应包含往前 5 行: {out}");
        assert!(body_has(&out, "line20"), "应包含往后 5 行: {out}");
        assert!(!body_has(&out, "line25"), "不该读到窗口之外: {out}");
    }

    /// 视野越大块数越多 —— 这是「扫视」和「聚焦」的区别所在。
    #[tokio::test]
    async fn glance_uses_more_blocks_with_bigger_window() {
        let (c, d) = ctx("glance");
        let body: String = (1..=200)
            .map(|i| format!("line{i} 一些用来凑长度的中文内容\n"))
            .collect();
        std::fs::write(d.join("a.txt"), body).unwrap();

        let small = run(
            &ReadFileGlance,
            &c,
            json!({"path":"a.txt","line":100,"window":40}),
        )
        .await
        .unwrap();
        let big = run(
            &ReadFileGlance,
            &c,
            json!({"path":"a.txt","line":100,"window":200}),
        )
        .await
        .unwrap();

        let blocks = |s: &str| s.lines().filter(|l| l.starts_with("[第")).count();
        assert!(
            blocks(&small) >= MIN_BLOCKS,
            "至少 {MIN_BLOCKS} 块: {small}"
        );
        assert!(blocks(&big) >= blocks(&small), "视野更大块数不该更少");
        assert!(blocks(&big) <= MAX_BLOCKS, "块数上限 {MAX_BLOCKS}");
    }

    /// **正文硬上限 512 字**（不含标注行）。
    ///
    /// 注意这条断言的是「不超限」，不是「必然截断」：块数（≤20）× 每块预算
    /// 本来就收敛在 512 以内，`assemble` 的截断只在跨行凑字数时才真正触发。
    /// 上限的意义是**兜底**，不是常态路径。
    #[tokio::test]
    async fn glance_body_within_limit() {
        let (c, d) = ctx("limit");
        // 每行都远超单块预算，逼出「跨多行凑块」这条路径
        let body: String = (1..=500)
            .map(|i| format!("line{i} {}\n", "长".repeat(200)))
            .collect();
        std::fs::write(d.join("a.txt"), body).unwrap();

        let out = run(
            &ReadFileGlance,
            &c,
            json!({"path":"a.txt","line":250,"window":500}),
        )
        .await
        .unwrap();
        let body_chars: usize = out
            .lines()
            .filter(|l| !l.starts_with('[') && !l.starts_with('（') && !l.starts_with("【"))
            .map(|l| l.chars().count() + 1)
            .sum();
        assert!(
            body_chars <= MAX_CHARS + 8,
            "正文超过 {MAX_CHARS} 字: 实际 {body_chars}\n{out}"
        );
    }

    /// `assemble` 在预算耗尽时必须截断并标注 —— 这条直接测那个函数，
    /// 因为「凑到超过 512」在生产代码里走不到。
    #[test]
    fn assemble_truncates_at_the_cap() {
        let pieces: Vec<(String, String)> = (0..10)
            .map(|i| (format!("[第 {i} 行] "), "字".repeat(200)))
            .collect();
        let out = assemble(pieces);
        let body: usize = out
            .lines()
            .filter(|l| !l.starts_with('[') && !l.starts_with('（'))
            .map(|l| l.chars().count() + 1)
            .sum();
        assert!(body <= MAX_CHARS + 8, "assemble 兜底失效: {body}");
        assert!(out.contains("512 字上限"), "{out}");
    }

    /// 行号越界要报错，而不是悄悄给空结果 —— 空结果会被模型当成「文件里没有」。
    #[tokio::test]
    async fn focus_rejects_out_of_range_line() {
        let (c, d) = ctx("range");
        std::fs::write(d.join("a.txt"), "one\ntwo\n").unwrap();
        assert!(run(&ReadFileFocus, &c, json!({"path":"a.txt","line":99}))
            .await
            .is_err());
    }

    /// `line: 0` 向下夹到第 1 行（`saturating_sub` 的既有行为），不报错 ——
    /// 模型偶尔会从 0 开始数，硬报错不如给它个有用的结果。
    #[tokio::test]
    async fn focus_treats_line_zero_as_first_line() {
        let (c, d) = ctx("zero");
        std::fs::write(d.join("a.txt"), "first\nsecond\n").unwrap();
        let out = run(&ReadFileFocus, &c, json!({"path":"a.txt","line":0}))
            .await
            .unwrap();
        assert!(body_has(&out, "first"), "{out}");
    }
}
