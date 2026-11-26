//! 只读工具：读文件、批量读、列目录。三个都不需要预览。

use super::{require_str, Env, LocalTool, ToolCtx, ToolError, ToolMeta};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct ReadFile;

#[async_trait]
impl LocalTool for ReadFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "read_file",
            chinese_name: "读取文件",
            group: "文件.读取",
            description: "读取指定路径的文件内容。路径相对于客户端启动目录。可选 start_line / end_line 读取行范围（1-based，inclusive）。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对启动目录）" },
                    "start_line": { "type": "integer", "description": "起始行号（1-based），不传则从第 1 行开始" },
                    "end_line": { "type": "integer", "description": "结束行号（1-based，inclusive），不传则读到文件末尾" }
                },
                "required": ["path"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let abs = env.sandbox.resolve(require_str(&input, "path")?)?;
        // 用字节读 + 容错 UTF-8：读到坏编码就替换成 U+FFFD，而不是让工具直接崩。
        let bytes = std::fs::read(&abs)
            .map_err(|e| ToolError::new("IO", format!("读取文件失败: {e}")))?;
        let content = String::from_utf8_lossy(&bytes).into_owned();

        let start = input["start_line"].as_u64();
        let end = input["end_line"].as_u64();

        match (start, end) {
            (None, None) => Ok(content),
            (Some(s), Some(e)) => {
                let (s, e) = (s as usize, e as usize);
                if s < 1 {
                    return Err(ToolError::new("INVALID_ARGS", "start_line 必须 >= 1"));
                }
                if e < s {
                    return Err(ToolError::new("INVALID_ARGS", "end_line 必须 >= start_line"));
                }
                let lines: Vec<&str> = content.lines().collect();
                let total = lines.len();
                if total == 0 {
                    return Err(ToolError::new("INVALID_ARGS", "文件为空，无法按行范围读取"));
                }
                if s > total {
                    return Err(ToolError::new(
                        "INVALID_ARGS",
                        format!("start_line {s} 超出文件总行数 {total}"),
                    ));
                }
                if e > total {
                    return Err(ToolError::new(
                        "INVALID_ARGS",
                        format!("end_line {e} 超出文件总行数 {total}"),
                    ));
                }
                Ok(lines[s - 1..e].join("\n"))
            }
            _ => Err(ToolError::new(
                "INVALID_ARGS",
                "start_line 和 end_line 必须同时提供或同时省略",
            )),
        }
    }
}

pub struct ReadMany;

#[async_trait]
impl LocalTool for ReadMany {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "read_many",
            chinese_name: "批量读取",
            group: "文件.读取",
            description: "一次性读取多个文件的内容，减少 tool call 往返。每个文件用 `--- 文件: path ---` 分隔。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "paths": {
                        "type": "array",
                        "description": "要读取的文件路径列表（相对启动目录）",
                        "items": { "type": "string" }
                    }
                },
                "required": ["paths"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let paths: Vec<&str> = input["paths"]
            .as_array()
            .ok_or_else(|| {
                ToolError::new("INVALID_ARGS", "缺少 paths 参数，或它不是数组")
            })?
            .iter()
            .filter_map(|v| v.as_str())
            .collect();

        if paths.is_empty() {
            return Err(ToolError::new("INVALID_ARGS", "paths 不能为空"));
        }

        let mut output = String::new();
        for (i, path) in paths.iter().enumerate() {
            if i > 0 {
                output.push('\n');
            }
            // 单个文件被拒（越界、不存在）不该让整批失败 —— 批量读的意义就是
            // 一次拿到大部分内容，把失败的那个标在它的段落里就够模型用了。
            let content = match env.sandbox.resolve(path) {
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
        Ok(output)
    }
}

pub struct ListDir;

#[async_trait]
impl LocalTool for ListDir {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "list_dir",
            chinese_name: "列出目录",
            group: "文件.浏览",
            description: "列出指定目录下的文件和子目录。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "目录路径（相对启动目录），\".\" 表示启动目录本身" }
                },
                "required": ["path"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let abs = env.sandbox.resolve_dir(require_str(&input, "path")?)?;
        let entries = std::fs::read_dir(&abs)
            .map_err(|e| ToolError::new("IO", format!("读取目录失败: {e}")))?;

        let mut out: Vec<String> = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(if is_dir { format!("{name}/") } else { name });
        }
        out.sort();
        Ok(out.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::Staging;
    use std::path::PathBuf;
    use std::time::Duration;

    fn env(tag: &str) -> (Env, PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-read-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let env = Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        (env, std::fs::canonicalize(&d).unwrap())
    }

    #[tokio::test]
    async fn reads_whole_file_and_line_ranges() {
        let (e, d) = env("ranges");
        std::fs::write(d.join("a.txt"), "l1\nl2\nl3\nl4\n").unwrap();
        let ctx = ToolCtx::default();

        let all = ReadFile.invoke(&e, &ctx, json!({"path":"a.txt"})).await.unwrap();
        assert_eq!(all, "l1\nl2\nl3\nl4\n");

        let mid = ReadFile
            .invoke(&e, &ctx, json!({"path":"a.txt","start_line":2,"end_line":3}))
            .await
            .unwrap();
        assert_eq!(mid, "l2\nl3");

        // 越界 / 半开区间都要报错，而不是悄悄给个截断的结果
        assert!(ReadFile.invoke(&e, &ctx, json!({"path":"a.txt","start_line":9,"end_line":9})).await.is_err());
        assert!(ReadFile.invoke(&e, &ctx, json!({"path":"a.txt","start_line":2})).await.is_err());
        assert!(ReadFile.invoke(&e, &ctx, json!({"path":"a.txt","start_line":3,"end_line":2})).await.is_err());
    }

    #[tokio::test]
    async fn read_escapes_are_denied() {
        let (e, _d) = env("escape");
        let ctx = ToolCtx::default();
        for p in ["../../etc/passwd", "/etc/passwd", "../"] {
            let err = ReadFile.invoke(&e, &ctx, json!({"path": p})).await.unwrap_err();
            assert_eq!(err.code, "PATH_DENIED", "`{p}` 应被沙箱拒绝");
        }
    }

    /// 批量读里单个文件失败不该让整批崩掉 —— 那正是「批量」要避免的往返。
    #[tokio::test]
    async fn read_many_keeps_going_after_one_failure() {
        let (e, d) = env("many");
        std::fs::write(d.join("ok.txt"), "fine\n").unwrap();
        let out = ReadMany
            .invoke(&e, &ToolCtx::default(), json!({"paths":["ok.txt","missing.txt","../etc/passwd"]}))
            .await
            .unwrap();
        assert!(out.contains("--- 文件: ok.txt ---"), "{out}");
        assert!(out.contains("fine"));
        assert!(out.contains("missing.txt"), "失败的文件也要出现在结果里");
        assert!(out.contains("启动目录"), "越界的文件要说明原因: {out}");
    }

    #[tokio::test]
    async fn list_dir_marks_directories_with_a_slash() {
        let (e, d) = env("list");
        std::fs::write(d.join("b.txt"), "").unwrap();
        std::fs::create_dir(d.join("a")).unwrap();
        let out = ListDir.invoke(&e, &ToolCtx::default(), json!({"path":"."})).await.unwrap();
        assert_eq!(out, "a/\nb.txt", "目录带斜杠，且排序稳定");
    }
}
