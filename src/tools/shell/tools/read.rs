//! 只读工具：读文件、批量读、列目录。三个都不需要预览。

use super::require_str;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct ReadFile;

#[async_trait]
impl Tool for ReadFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.read_file".into(),
            chinese_name: "读取文件".into(),
            group: "文件.读取".into(),
            description: "读取指定路径的文件内容。路径相对于工作目录。可选 start_line / end_line 读取行范围（1-based，inclusive）。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作目录）" },
                    "start_line": { "type": "integer", "description": "起始行号（1-based），不传则从第 1 行开始" },
                    "end_line": { "type": "integer", "description": "结束行号（1-based，inclusive），不传则读到文件末尾" }
                },
                "required": ["path"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">读取</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("读取 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Read,
            }],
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
        let abs = sandbox.resolve(require_str(&input, "path")?)?;

        let start = input["start_line"].as_u64();
        let end = input["end_line"].as_u64();

        let text = match (start, end) {
            (None, None) => {
                // 用字节读 + 容错 UTF-8：读到坏编码就替换成 U+FFFD，而不是让工具直接崩。
                let bytes = std::fs::read(&abs).map_err(|e| format!("读取文件失败: {e}"))?;
                String::from_utf8_lossy(&bytes).into_owned()
            }
            (Some(s), Some(e)) => {
                let bytes = std::fs::read(&abs).map_err(|e| format!("读取文件失败: {e}"))?;
                let content = String::from_utf8_lossy(&bytes).into_owned();
                let (s, e) = (s as usize, e as usize);
                if s < 1 {
                    return Err("start_line 必须 >= 1".to_string());
                }
                if e < s {
                    return Err("end_line 必须 >= start_line".to_string());
                }
                let lines: Vec<&str> = content.lines().collect();
                let total = lines.len();
                if total == 0 {
                    return Err("文件为空，无法按行范围读取".to_string());
                }
                if s > total {
                    return Err(format!("start_line {s} 超出文件总行数 {total}"));
                }
                if e > total {
                    return Err(format!("end_line {e} 超出文件总行数 {total}"));
                }
                lines[s - 1..e].join("\n")
            }
            _ => return Err("start_line 和 end_line 必须同时提供或同时省略".to_string()),
        };

        Ok(ToolOutcome::text(text))
    }
}

pub struct ReadMany;

#[async_trait]
impl Tool for ReadMany {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.read_many".into(),
            chinese_name: "批量读取".into(),
            group: "文件.读取".into(),
            description: "一次性读取多个文件的内容，减少 tool call 往返。每个文件用 `--- 文件: path ---` 分隔。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "paths": {
                        "type": "array",
                        "description": "要读取的文件路径列表（相对工作目录）",
                        "items": { "type": "string" }
                    }
                },
                "required": ["paths"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">批量读取</span><span>{{ paths }}</span></div>"#
                        .into(),
                ),
                args_label: Some("批量读取 {{ paths }}".into()),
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

        let paths: Vec<&str> = input["paths"]
            .as_array()
            .ok_or_else(|| "缺少 paths 参数，或它不是数组".to_string())?
            .iter()
            .filter_map(|v| v.as_str())
            .collect();

        if paths.is_empty() {
            return Err("paths 不能为空".to_string());
        }

        let mut output = String::new();
        for (i, path) in paths.iter().enumerate() {
            if i > 0 {
                output.push('\n');
            }
            // 单个文件被拒（越界、不存在）不该让整批失败 —— 批量读的意义就是
            // 一次拿到大部分内容，把失败的那个标在它的段落里就够模型用了。
            let content = match sandbox.resolve(path) {
                Ok(abs) => std::fs::read(&abs)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .map_err(|e| format!("读取失败: {e}")),
                Err(denied) => Err(denied.to_string()),
            };
            match content {
                Ok(c) => {
                    output.push_str(&format!("--- 文件: {path} ---\n"));
                    output.push_str(&c);
                    if !c.ends_with('\n') {
                        output.push('\n');
                    }
                }
                Err(e) => output.push_str(&format!("--- 文件: {path} ({e}) ---\n")),
            }
        }
        Ok(ToolOutcome::text(output))
    }
}

pub struct ListDir;

#[async_trait]
impl Tool for ListDir {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.list_dir".into(),
            chinese_name: "列出目录".into(),
            group: "文件.浏览".into(),
            description: "列出指定目录下的文件和子目录。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "目录路径（相对工作目录），\".\" 表示工作目录本身" }
                },
                "required": ["path"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">列出</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("列出 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Read,
            }],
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
        let abs = sandbox.resolve_dir(require_str(&input, "path")?)?;
        let entries = std::fs::read_dir(&abs).map_err(|e| format!("读取目录失败: {e}"))?;

        let mut out: Vec<String> = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(if is_dir { format!("{name}/") } else { name });
        }
        out.sort();
        Ok(ToolOutcome::text(out.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-read-{}-{}", tag, std::process::id()));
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

    #[tokio::test]
    async fn reads_whole_file_and_line_ranges() {
        let (c, d) = ctx("ranges");
        std::fs::write(d.join("a.txt"), "l1\nl2\nl3\nl4\n").unwrap();

        let all = run(&ReadFile, &c, json!({"path":"a.txt"})).await.unwrap();
        assert_eq!(all, "l1\nl2\nl3\nl4\n");

        let mid = run(
            &ReadFile,
            &c,
            json!({"path":"a.txt","start_line":2,"end_line":3}),
        )
        .await
        .unwrap();
        assert_eq!(mid, "l2\nl3");

        // 越界 / 半开区间都要报错，而不是悄悄给个截断的结果
        for bad in [
            json!({"path":"a.txt","start_line":9,"end_line":9}),
            json!({"path":"a.txt","start_line":2}),
            json!({"path":"a.txt","start_line":3,"end_line":2}),
            json!({"path":"a.txt","start_line":0,"end_line":1}),
        ] {
            assert!(
                run(&ReadFile, &c, bad.clone()).await.is_err(),
                "{bad} 应当报错"
            );
        }
    }

    #[tokio::test]
    async fn read_escapes_are_denied() {
        let (c, _d) = ctx("escape");
        for p in ["../../etc/passwd", "/etc/passwd", "../"] {
            let err = run(&ReadFile, &c, json!({"path": p})).await.unwrap_err();
            assert!(
                err.contains("..") || err.contains("工作目录") || err.contains("无法访问"),
                "`{p}` 应被沙箱拒绝: {err}"
            );
        }
    }

    /// 批量读里单个文件失败不该让整批崩掉 —— 那正是「批量」要避免的往返。
    #[tokio::test]
    async fn read_many_keeps_going_after_one_failure() {
        let (c, d) = ctx("many");
        std::fs::write(d.join("ok.txt"), "fine\n").unwrap();
        let out = run(
            &ReadMany,
            &c,
            json!({"paths":["ok.txt","missing.txt","../etc/passwd"]}),
        )
        .await
        .unwrap();
        assert!(out.contains("--- 文件: ok.txt ---"), "{out}");
        assert!(out.contains("fine"));
        assert!(out.contains("missing.txt"), "失败的文件也要出现在结果里");
        assert!(out.contains("工作目录"), "越界的文件要说明原因: {out}");
    }

    #[tokio::test]
    async fn list_dir_marks_directories_with_a_slash() {
        let (c, d) = ctx("list");
        std::fs::write(d.join("b.txt"), "").unwrap();
        std::fs::create_dir(d.join("a")).unwrap();
        let out = run(&ListDir, &c, json!({"path":"."})).await.unwrap();
        assert_eq!(out, "a/\nb.txt", "目录带斜杠，且排序稳定");
    }

    /// 没设工作目录 = 工具不可用，而且要说清是为什么。
    /// 不能让模型看到一个含糊的 IO 错误，那会引它去乱试路径。
    #[tokio::test]
    async fn no_workspace_means_unavailable() {
        let c = ToolContext {
            session_id: "s".into(),
            tool_use_id: "t1".into(),
            workspace_root: None,
            staging: Default::default(),
            ..Default::default()
        };
        let err = run(&ReadFile, &c, json!({"path":"a.txt"}))
            .await
            .unwrap_err();
        assert!(err.contains("工作目录"), "{err}");
    }

    /// 直接 `execute` 必须报错，不能悄悄成功 —— 它拿不到会话，也就没有工作目录。
    /// 忘记走 `execute_with` 的调用点会立刻暴露，而不是读错目录。
    #[tokio::test]
    async fn plain_execute_refuses_without_session() {
        assert!(ReadFile.execute(json!({"path":"a.txt"})).await.is_err());
    }
}
