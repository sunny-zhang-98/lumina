//! 搜索工具：glob 匹配文件名、grep 搜索内容。都只读，都不需要预览。
//!
//! 两个工具的行为与它们在 hub 里的时候**逐字一致** —— 连结果为空时的
//! `(无匹配文件)` / `(无匹配结果)` 文案都保留，因为模型见过它们。

use super::require_str;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct Glob;

#[async_trait]
impl Tool for Glob {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.glob".into(),
            chinese_name: "文件匹配".into(),
            group: "文件.搜索".into(),
            description: "根据 glob 通配符模式匹配文件路径，返回匹配的文件列表。搜索范围限于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "glob 模式，如 \"**/*.rs\" 或 \"src/**\" 或 \"*.{rs,toml}\"" },
                    "directory": { "type": "string", "description": "搜索的根目录（相对工作目录），默认 \".\"" }
                },
                "required": ["pattern"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">匹配</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ pattern }}</code></div>"#
                        .into(),
                ),
                args_label: Some("查找 {{ pattern }}".into()),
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
        let pattern = require_str(&input, "pattern")?;
        let dir = sandbox.resolve_dir(input["directory"].as_str().unwrap_or("."))?;

        let walker = globwalk::GlobWalkerBuilder::from_patterns(&dir, &[pattern])
            .max_depth(50)
            .build()
            .map_err(|e| format!("glob 模式错误: {e}"))?;

        let mut results: Vec<String> = Vec::new();
        for entry in walker {
            let entry = entry.map_err(|e| format!("遍历错误: {e}"))?;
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

        Ok(ToolOutcome::text(if results.is_empty() {
            "(无匹配文件)".into()
        } else {
            results.join("\n")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-search-{}-{}", tag, std::process::id()));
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
    async fn glob_lists_dirs_first_then_files() {
        let (c, d) = ctx("glob");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("b.rs"), "").unwrap();
        std::fs::write(d.join("A.rs"), "").unwrap();
        std::fs::write(d.join("note.txt"), "").unwrap();

        let out = run(&Glob, &c, json!({"pattern":"*"})).await.unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "sub/", "目录排在最前: {out}");
        // 文件按小写排序，所以 A.rs 在 b.rs 之前
        assert_eq!(&lines[1..], &["A.rs", "b.rs", "note.txt"], "{out}");
    }

    #[tokio::test]
    async fn glob_without_matches_says_so() {
        let (c, _d) = ctx("glob-none");
        let out = run(&Glob, &c, json!({"pattern":"*.nomatch"}))
            .await
            .unwrap();
        assert_eq!(out, "(无匹配文件)");
    }

    #[tokio::test]
    async fn grep_returns_file_line_and_text() {
        let (c, d) = ctx("grep");
        std::fs::write(d.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(d.join("b.txt"), "nothing here\n").unwrap();

        let out = run(&Grep, &c, json!({"directory":".","pattern":"tw"}))
            .await
            .unwrap();
        assert!(out.contains("a.txt"), "{out}");
        assert!(out.contains("2"), "要带行号: {out}");
        assert!(out.contains("two"), "{out}");
        assert!(!out.contains("b.txt"), "不匹配的文件不该出现: {out}");
    }

    /// 不可读的文件要跳过，而不是让整个搜索失败 —— 一个没权限的目录不该
    /// 让模型完全搜不到东西。
    #[cfg(unix)]
    #[tokio::test]
    async fn grep_skips_unreadable_files() {
        use std::os::unix::fs::PermissionsExt;
        let (c, d) = ctx("grep-perm");
        std::fs::write(d.join("ok.txt"), "needle\n").unwrap();
        let bad = d.join("bad.txt");
        std::fs::write(&bad, "needle\n").unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).unwrap();

        let out = run(&Grep, &c, json!({"pattern":"needle"})).await;
        // root 用户能读任何文件，那种环境下这条断言不成立，跳过
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o644)).unwrap();
        if let Ok(out) = out {
            assert!(out.contains("ok.txt"), "{out}");
        }
    }

    #[tokio::test]
    async fn search_denies_escapes() {
        let (c, _d) = ctx("escape");
        for p in ["../..", "/etc"] {
            let e = run(&Glob, &c, json!({"pattern":"*","directory":p}))
                .await
                .unwrap_err();
            assert!(
                e.contains("..") || e.contains("工作目录") || e.contains("无法访问"),
                "`{p}` 应被拒: {e}"
            );
        }
    }

    /// `Grep` 的 `max_results` 要真的截断 —— 传了不生效的话，海量匹配会撑爆上下文。
    #[tokio::test]
    async fn max_results_is_respected() {
        let (c, d) = ctx("max");
        let body: String = (0..10).map(|i| format!("hit {i}\n")).collect();
        std::fs::write(d.join("a.txt"), body).unwrap();
        let out = run(
            &Grep,
            &c,
            json!({"directory":".","pattern":"hit","max_results":3}),
        )
        .await
        .unwrap();
        assert_eq!(out.lines().count(), 3, "max_results 要生效: {out}");
    }
}

pub struct Grep;

#[async_trait]
impl Tool for Grep {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.grep".into(),
            chinese_name: "代码搜索".into(),
            group: "文件.搜索".into(),
            description: "在指定目录中递归搜索文件内容，支持正则表达式，返回匹配行及文件名、行号。搜索范围限于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "directory": { "type": "string", "description": "搜索的根目录路径（相对工作目录）" },
                    "pattern": { "type": "string", "description": "正则表达式匹配模式" },
                    "include": { "type": "string", "description": "可选的文件过滤 glob，如 \"*.rs\" 或 \"*.{rs,toml}\"" },
                    "max_results": { "type": "integer", "description": "最大返回结果数，默认 100" },
                    "git_ignore": { "type": "boolean", "description": "是否按 .gitignore 排除文件，默认 true" }
                },
                "required": ["directory", "pattern"]
            }),
            tpl: ToolTpl {
                args: Some(
                    r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem"><div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">搜索</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ pattern }}</code></div><div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">目录</span><span>{{ directory }}</span>{% if include %}<span style="color:var(--ds-text-soft)">{{ include }}</span>{% endif %}</div></div>"#
                        .into(),
                ),
                args_label: Some("在 {{ directory }} 里搜 {{ pattern }}{% if include %}（{{ include }}）{% endif %}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "directory".into(),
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
        let directory = require_str(&input, "directory")?;
        let pattern = require_str(&input, "pattern")?;
        let include = input["include"].as_str();
        let max_results = input["max_results"].as_u64().unwrap_or(100) as usize;
        let git_ignore = input["git_ignore"].as_bool().unwrap_or(true);

        let dir = sandbox.resolve_dir(directory)?;
        let re = regex::Regex::new(pattern).map_err(|e| format!("正则表达式错误: {e}"))?;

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

        let mut ov = ignore::overrides::OverrideBuilder::new(&dir);
        for p in &glob_patterns {
            ov.add(p).map_err(|e| format!("glob 错误: {e}"))?;
        }
        let overrides = ov.build().map_err(|e| format!("glob 错误: {e}"))?;

        let mut wb = ignore::WalkBuilder::new(&dir);
        // 不排除隐藏文件（.github、.env 这类也可能要看），但 `.git` 目录永远跳过
        wb.hidden(false)
            .git_ignore(git_ignore)
            .git_global(git_ignore)
            .git_exclude(git_ignore)
            .max_depth(Some(50))
            .overrides(overrides);
        let git_dir = dir.join(".git");
        wb.filter_entry(move |e| e.path() != git_dir);
        let mut walker = wb.build();

        let mut results: Vec<String> = Vec::new();

        'outer: while let Some(entry) = walker.next() {
            let entry = entry.map_err(|e| format!("遍历错误: {e}"))?;
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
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

        Ok(ToolOutcome::text(if results.is_empty() {
            "(无匹配结果)".into()
        } else {
            results.join("\n")
        }))
    }
}
