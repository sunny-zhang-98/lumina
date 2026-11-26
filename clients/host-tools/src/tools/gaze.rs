//! 模拟人眼阅读的两个只读工具。
//!
//! - `fs.read_file_focus`  聚焦：以焦点为中心，取固定窗口的**连续**内容。
//! - `fs.read_file_glance` 扫视：视野摊开后均匀取若干小块，块数随视野增长。
//!
//! 两个工具**返回的正文都硬限制在 512 字**：超出就截断并标注。这是给模型的
//! 上下文省空间的约束，不是建议值 —— 所以按字符（不是字节）数，中文一个字算 1。

use super::{require_str, Env, LocalTool, ToolCtx, ToolError, ToolMeta};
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
fn read_lines(env: &Env, path: &str) -> Result<Vec<String>, ToolError> {
    let abs = env.sandbox.resolve(path)?;
    let bytes = std::fs::read(&abs)
        .map_err(|e| ToolError::new("IO", format!("读取文件失败: {e}")))?;
    let content = String::from_utf8_lossy(&bytes).into_owned();
    let lines: Vec<String> = content.lines().map(str::to_string).collect();
    Ok(if lines.is_empty() { vec![String::new()] } else { lines })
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
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .map(|n| (n as usize).max(1))
        .unwrap_or(default)
}

// ── fs.read_file_focus ────────────────────────────────────────────────────

pub struct ReadFileFocus;

#[async_trait]
impl LocalTool for ReadFileFocus {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "read_file_focus",
            chinese_name: "聚焦阅读",
            group: "文件.读取",
            description: "以焦点为中心读一小段连续内容，像盯着某处细看。\
                         返回焦点行上下各 5 行、每行最多 100 字，正文不超过 512 字。"
                ,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对启动目录）" },
                    "line": { "type": "integer", "description": "焦点行号（1-based）" },
                    "col": { "type": "integer", "description": "焦点列号（1-based，按字符算），默认 1" }
                },
                "required": ["path", "line"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let path = require_str(&input, "path")?;
        let lines = read_lines(env, path)?;
        let total = lines.len();
        let line = row_arg(&input, "line", 1);
        if line > total {
            return Err(ToolError::new(
                "INVALID_ARGS",
                format!("line {line} 超出文件总行数 {total}"),
            ));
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
        Ok(out)
    }
}

// ── fs.read_file_glance ───────────────────────────────────────────────────

pub struct ReadFileGlance;

#[async_trait]
impl LocalTool for ReadFileGlance {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "read_file_glance",
            chinese_name: "扫视阅读",
            group: "文件.读取",
            description: "扫一眼某片区域，像人快速扫视。以焦点为中心覆盖 window 行，\
                         在这片区域里均匀取若干小片段（每片是连续的至少 25 字），\
                         窗口越大片段越多。正文不超过 512 字。"
                ,
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对启动目录）" },
                    "line": { "type": "integer", "description": "焦点行号（1-based），窗口以它为中心" },
                    "col": { "type": "integer", "description": "焦点列号（1-based，按字符算），默认 1" },
                    "window": { "type": "integer", "description": "视野覆盖多少行，默认 100。越大小片段越多" }
                },
                "required": ["path", "line"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let path = require_str(&input, "path")?;
        let lines = read_lines(env, path)?;
        let total = lines.len();
        let line = row_arg(&input, "line", 1);
        if line > total {
            return Err(ToolError::new(
                "INVALID_ARGS",
                format!("line {line} 超出文件总行数 {total}"),
            ));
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

        let mut out = format!(
            "【扫视 第 {from}-{to} 行（共 {total} 行），{blocks} 个片段】\n"
        );
        out.push_str(&assemble(pieces));
        if from > 1 || to < total {
            out.push_str(&format!("（视野外还有 {} 行）\n", total - span));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::Staging;
    use std::time::Duration;

    fn env(tag: &str) -> (Env, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-gaze-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let env = Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        (env, std::fs::canonicalize(&d).unwrap())
    }

    /// 生成 200 行、每行 `L{i}-alpha-beta-gamma` 的文件。
    fn make_file(d: &std::path::Path) -> String {
        let body: String = (1..=200)
            .map(|i| format!("L{i}-alpha-beta-gamma-delta-epsilon"))
            .collect::<Vec<_>>()
            .join("\n");
        let p = d.join("big.txt");
        std::fs::write(&p, body).unwrap();
        "big.txt".to_string()
    }

    #[tokio::test]
    async fn focus_reads_around_line() {
        let (e, d) = env("focus");
        let p = make_file(&d);
        let out = ReadFileFocus
            .invoke(&e, &ToolCtx::default(), json!({"path": p, "line": 100}))
            .await
            .unwrap();
        assert!(out.contains("第 95-105 行"), "{out}");
        assert!(out.contains("L100-"), "焦点行必须在结果里: {out}");
        assert!(out.chars().count() < 1200);
    }

    #[tokio::test]
    async fn glance_uses_more_blocks_with_bigger_window() {
        let (e, d) = env("glance");
        let p = make_file(&d);
        let small = ReadFileGlance
            .invoke(&e, &ToolCtx::default(), json!({"path": p, "line": 100, "window": 40}))
            .await
            .unwrap();
        let big = ReadFileGlance
            .invoke(&e, &ToolCtx::default(), json!({"path": p, "line": 100, "window": 200}))
            .await
            .unwrap();
        // 块数写在首行，直接比数字
        let n = |s: &str| -> usize {
            s.lines().next().unwrap().split('，').nth(1).unwrap()
                .trim_end_matches(" 个片段】").parse().unwrap()
        };
        assert!(n(&big) > n(&small), "窗口越大块数越多: {} vs {}", n(&big), n(&small));
    }

    #[tokio::test]
    async fn glance_body_within_limit() {
        let (e, d) = env("limit");
        let p = make_file(&d);
        let out = ReadFileGlance
            .invoke(&e, &ToolCtx::default(), json!({"path": p, "line": 100, "window": 200}))
            .await
            .unwrap();
        // 正文（去掉标注行）不超过 512 字
        let body: usize = out
            .lines()
            .filter(|l| !l.starts_with('[') && !l.starts_with("【") && !l.starts_with('（'))
            .map(|l| l.chars().count())
            .sum();
        assert!(body <= MAX_CHARS, "正文 {body} 字超过上限");
    }
}
