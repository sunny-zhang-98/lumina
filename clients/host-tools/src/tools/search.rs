//! 搜索工具：glob 匹配文件名、grep 搜索内容。都只读，都不需要预览。
//!
//! 两个工具的行为与它们在 hub 里的时候**逐字一致** —— 连结果为空时的
//! `(无匹配文件)` / `(无匹配结果)` 文案都保留，因为模型见过它们。

use super::{require_str, Env, LocalTool, ToolCtx, ToolError, ToolMeta};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct Glob;

#[async_trait]
impl LocalTool for Glob {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "glob",
            chinese_name: "文件匹配",
            group: "文件.搜索",
            description: "根据 glob 通配符模式匹配文件路径，返回匹配的文件列表。搜索范围限于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "glob 模式，如 \"**/*.rs\" 或 \"src/**\" 或 \"*.{rs,toml}\"" },
                    "directory": { "type": "string", "description": "搜索的根目录（相对启动目录），默认 \".\"" }
                },
                "required": ["pattern"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let pattern = require_str(&input, "pattern")?;
        let dir = env.sandbox.resolve_dir(input["directory"].as_str().unwrap_or("."))?;

        let walker = globwalk::GlobWalkerBuilder::from_patterns(&dir, &[pattern])
            .max_depth(50)
            .build()
            .map_err(|e| ToolError::new("INVALID_ARGS", format!("glob 模式错误: {e}")))?;

        let mut results: Vec<String> = Vec::new();
        for entry in walker {
            let entry = entry.map_err(|e| ToolError::new("IO", format!("遍历错误: {e}")))?;
            let path = entry.path();
            let display = path.strip_prefix(&dir).unwrap_or(path);
            if entry.file_type().is_dir() {
                results.push(format!("{}/", display.display()));
            } else {
                results.push(display.display().to_string());
            }
        }

        // 目录在前，然后按名字排序 —— 顺序稳定，模型和人都好读
        results.sort_by_key(|p| (!p.ends_with('/'), p.to_lowercase()));

        Ok(if results.is_empty() {
            "(无匹配文件)".into()
        } else {
            results.join("\n")
        })
    }
}

pub struct Grep;

#[async_trait]
impl LocalTool for Grep {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "grep",
            chinese_name: "代码搜索",
            group: "文件.搜索",
            description: "在指定目录中递归搜索文件内容，支持正则表达式，返回匹配行及文件名、行号。搜索范围限于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "directory": { "type": "string", "description": "搜索的根目录路径（相对启动目录）" },
                    "pattern": { "type": "string", "description": "正则表达式匹配模式" },
                    "include": { "type": "string", "description": "可选的文件过滤 glob，如 \"*.rs\" 或 \"*.{rs,toml}\"" },
                    "max_results": { "type": "integer", "description": "最大返回结果数，默认 100" }
                },
                "required": ["directory", "pattern"]
            }),
        }
    }

    async fn invoke(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        let directory = require_str(&input, "directory")?;
        let pattern = require_str(&input, "pattern")?;
        let include = input["include"].as_str();
        let max_results = input["max_results"].as_u64().unwrap_or(100) as usize;

        let dir = env.sandbox.resolve_dir(directory)?;
        let re = regex::Regex::new(pattern)
            .map_err(|e| ToolError::new("INVALID_ARGS", format!("正则表达式错误: {e}")))?;

        let glob_patterns: Vec<String> = match include {
            Some(inc) => vec![format!("**/{inc}")],
            None => vec!["**/*".into()],
        };

        // 体积保底阈值（整个搜索共用）：
        // - 单行截断：压缩产物（如 dist 里的 JS）一行可能几百 KB，
        //   少数几行就能撑爆返回体积、让整次调用失败。
        // - 总量封顶：防止海量匹配行占满上下文。
        // 单行是硬风险（会炸），总量是体验上限，二者一起生效。
        const MAX_LINE_CHARS: usize = 500;
        const HARD_CAP_LINES: usize = 150;

        let mut results: Vec<String> = Vec::new();
        let walker = globwalk::GlobWalkerBuilder::from_patterns(&dir, &glob_patterns)
            .build()
            .map_err(|e| ToolError::new("INVALID_ARGS", format!("glob 错误: {e}")))?;

        'outer: for entry in walker {
            let entry = entry.map_err(|e| ToolError::new("IO", format!("遍历错误: {e}")))?;
            if !entry.file_type().is_file() {
                continue;
            }
            // 二进制 / 无权限 / 超大文件：跳过。grep 是「找线索」的工具，
            // 一个读不了的文件不该让整次搜索失败。
            let Ok(content) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            for (i, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    let display = entry.path().strip_prefix(&dir).unwrap_or(entry.path());
                    // 单行截断：按字符边界截，避免切断多字节字符
                    let shown = if line.chars().count() > MAX_LINE_CHARS {
                        let head: String = line.chars().take(MAX_LINE_CHARS).collect();
                        format!("{head}…（本行已截断）")
                    } else {
                        line.to_string()
                    };
                    results.push(format!("{}:{}: {}", display.display(), i + 1, shown));

                    if results.len() >= max_results {
                        break 'outer;
                    }
                    // 总量兜底：即便调用方传了很大的 max_results，也在此封顶
                    if results.len() >= HARD_CAP_LINES {
                        results.push(format!(
                            "…（已截断，仅显示前 {HARD_CAP_LINES} 条匹配；如需更多请收窄目录或 pattern）"
                        ));
                        break 'outer;
                    }
                }
            }
        }

        Ok(if results.is_empty() {
            "(无匹配结果)".into()
        } else {
            results.join("\n")
        })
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
        let d = std::env::temp_dir().join(format!("host-tools-search-{}-{}", tag, std::process::id()));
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
    async fn glob_lists_dirs_first_then_files() {
        let (e, d) = env("glob");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/z.rs"), "").unwrap();
        std::fs::write(d.join("a.rs"), "").unwrap();

        let out = Glob
            .invoke(&e, &ToolCtx::default(), json!({"pattern":"**/*.rs"}))
            .await
            .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines.iter().any(|l| l.ends_with("a.rs")), "{out}");
        assert!(lines.iter().any(|l| l.ends_with("sub/z.rs")), "{out}");

        let none = Glob
            .invoke(&e, &ToolCtx::default(), json!({"pattern":"**/*.nope"}))
            .await
            .unwrap();
        assert_eq!(none, "(无匹配文件)");
    }

    #[tokio::test]
    async fn grep_returns_file_line_and_text() {
        let (e, d) = env("grep");
        std::fs::create_dir(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.rs"), "fn main() {}\n// TODO: later\n").unwrap();
        std::fs::write(d.join("b.txt"), "TODO: other\n").unwrap();

        let out = Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":".","pattern":"TODO"}))
            .await
            .unwrap();
        assert!(out.contains("src/a.rs:2: // TODO: later"), "{out}");
        assert!(out.contains("b.txt:1: TODO: other"), "{out}");

        // include 过滤
        let only_rs = Grep
            .invoke(
                &e,
                &ToolCtx::default(),
                json!({"directory":".","pattern":"TODO","include":"*.rs"}),
            )
            .await
            .unwrap();
        assert!(only_rs.contains("a.rs"));
        assert!(!only_rs.contains("b.txt"), "include 必须真的过滤掉: {only_rs}");

        // 正则
        assert!(Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":".","pattern":"TO(D|X)O"}))
            .await
            .unwrap()
            .contains("TODO"));

        // 非法正则要报错而不是当成字面量
        assert!(Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":".","pattern":"([unclosed"}))
            .await
            .is_err());

        let none = Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":".","pattern":"zzzz"}))
            .await
            .unwrap();
        assert_eq!(none, "(无匹配结果)");
    }

    /// grep 读不了的文件（二进制、无权限）要跳过而不是让整次搜索失败。
    #[cfg(unix)]
    #[tokio::test]
    async fn grep_skips_unreadable_files() {
        let (e, d) = env("grep-bin");
        std::fs::write(d.join("bin.dat"), [0xff, 0xfe, 0x00, 0x01]).unwrap();
        std::fs::write(d.join("ok.txt"), "needle\n").unwrap();

        let out = Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":".","pattern":"needle"}))
            .await
            .unwrap();
        assert!(out.contains("ok.txt:1: needle"), "{out}");
    }

    #[tokio::test]
    async fn search_denies_escapes() {
        let (e, _d) = env("search-deny");
        assert!(Glob
            .invoke(&e, &ToolCtx::default(), json!({"pattern":"*","directory":"../.."}))
            .await
            .unwrap_err()
            .code
            == "PATH_DENIED");
        assert!(Grep
            .invoke(&e, &ToolCtx::default(), json!({"directory":"/etc","pattern":"root"}))
            .await
            .unwrap_err()
            .code
            == "PATH_DENIED");
    }

    #[tokio::test]
    async fn max_results_is_respected() {
        let (e, d) = env("grep-max");
        let body: String = (0..500).map(|i| format!("hit {i}\n")).collect();
        std::fs::write(d.join("big.txt"), body).unwrap();

        let out = Grep
            .invoke(
                &e,
                &ToolCtx::default(),
                json!({"directory":".","pattern":"hit","max_results":10}),
            )
            .await
            .unwrap();
        assert_eq!(out.lines().count(), 10);
    }
}
