//! 写工具：写入、编辑、创建、删除。**这四个是全系统「预览」机制的主要用户。**
//!
//! # 两阶段怎么写
//!
//! 每个工具都实现 [`plan`](LocalTool::plan)（算出变更、不落盘）和
//! [`invoke`](LocalTool::invoke)（落盘）。两阶段之间的桥是 [`Staging`]：
//! `plan` 把算出的 [`Change`] 按 `tool_use_id` 存起来，`invoke` 取出来直接用。
//!
//! `invoke` 的三种情形，对应三件不同的事：
//!
//! | 情形 | 处理 | 为什么 |
//! |---|---|---|
//! | 暂存里有，且基线没变 | 直接用 | 预览给用户看的就是这个，落盘必须是同一个东西 |
//! | 暂存里有，但基线变了 | **报错** | 预览期间文件被人改了，落盘等于盲写 |
//! | 暂存里没有 | 按当前磁盘重新算 | 客户端重启过 / 没走审批（`auto_run`），无从对齐也无从失效 |
//!
//! 「暂存里没有」这条容易被误当成异常，其实它是**正常路径**：`auto_run: true` 的
//! 工具根本不调 `preview`（系统设计如此，见 `Tool::preview` 的说明），所以直接
//! 执行时暂存里必然是空的。

use super::{
    delta, read_optional, require_bool, require_str, Change, Env, LocalTool, Preview, ToolCtx,
    ToolError, ToolMeta,
};
use async_trait::async_trait;
use serde_json::{json, Value};
#[cfg(test)]
use std::path::PathBuf;

/// 写工具的公共骨架：`plan` 算出变更 → `invoke` 校验基线后落盘。
///
/// 四个工具的差别只在「怎么算出 [`Change`]」，落盘和失效判定一模一样 ——
/// 这段逻辑写四遍的话，迟早有一个漏掉基线校验，而漏掉的那个就是「盲写」。
async fn execute(
    tool: &dyn LocalTool,
    env: &Env,
    ctx: &ToolCtx,
    input: Value,
) -> Result<String, ToolError> {
    let staged = env.staging.take(&ctx.tool_use_id);

    let change = match staged {
        Some(c) => {
            // 预览给人看过，就必须落盘成同一个东西。这里比对的是**整个文件内容**，
            // 不是时间戳或大小：预览期间被写入等长内容也要能查出来。
            let now = read_optional(&c.abs)?;
            if now != c.before {
                return Err(ToolError::new(
                    "STALE_PREVIEW",
                    format!(
                        "预览已失效：`{}` 在你确认之前被改动过。为避免覆盖别人的修改，\
                         这次执行已中止。请重新发起这次修改。",
                        c.display
                    ),
                ));
            }
            c
        }
        // 没有暂存：可能是 auto_run（从没预览过），也可能是客户端重启过。
        // 两种情况下「按当前磁盘重新算一遍」都是对的 —— 没有一份给人看过的预览
        // 需要对上，也就无所谓失效。
        None => match tool.plan(env, ctx, input).await? {
            Some(Preview::Change(c)) => c,
            // plan 为 None 说明这个工具根本不该走这条路（四个写工具都有 plan）
            _ => {
                return Err(ToolError::new(
                    "INTERNAL",
                    "这个工具没能算出要做什么，已中止（不会盲写）",
                ))
            }
        },
    };

    change
        .apply()
        .map_err(|e| ToolError::new("IO", format!("写入失败: {e}")))?;
    Ok(change.summary)
}

/// 落盘前校验基线、然后写入。四个写工具共用。
///
/// 返回的字符串是**给模型看的**结果 —— 它要能判断这次到底成没成、改了什么。
pub(crate) async fn run_write_tool(
    tool: &dyn LocalTool,
    env: &Env,
    ctx: &ToolCtx,
    input: Value,
) -> Result<String, ToolError> {
    execute(tool, env, ctx, input).await
}

// ── write_file ────────────────────────────────────────────────────────────

pub struct WriteFile;

#[async_trait]
impl LocalTool for WriteFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "write_file",
            chinese_name: "写入文件",
            group: "文件.写入",
            description: "创建或覆盖一个文件并写入内容。可通过 mkdir 参数自动创建父目录。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对启动目录）" },
                    "content": { "type": "string", "description": "要写入的完整内容" },
                    "mkdir": { "type": "boolean", "description": "是否自动创建父目录，默认 false" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    fn previews(&self) -> bool {
        true
    }

    async fn invoke(&self, env: &Env, ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        run_write_tool(self, env, ctx, input).await
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let raw = require_str(&input, "path")?;
        let content = require_str(&input, "content")?;
        let mkdir = require_bool(&input, "mkdir")?;

        let abs = env.sandbox.resolve_for_write(raw, mkdir)?;
        let before = read_optional(&abs)?;
        let display = env.sandbox.display(&abs);

        let summary = match &before {
            None => format!("新建 {display}（{} 行）", content.lines().count()),
            Some(b) => format!("覆盖 {display}（{}）", delta(b, content)),
        };
        Ok(Some(Preview::Change(Change {
            abs,
            display,
            before,
            after: Some(content.to_string()),
            summary,
        })))
    }
}

// ── edit_file ─────────────────────────────────────────────────────────────

pub struct EditFile;

impl EditFile {
    /// 在 `content` 里把 `old` 换成 `new`，返回新内容。
    ///
    /// 匹配规则（与原来内置工具**逐字一致**，因为这些文案模型已经见惯了）：
    /// - `old` 为空 → 插到文件开头
    /// - 找不到 → 报错，提示可能是缩进/换行不一致
    /// - 找到多处 → 报错并**列出每一处的行号**，让模型补上下文后重试
    fn splice(content: &str, old: &str, new: &str) -> Result<String, ToolError> {
        if old.is_empty() {
            return Ok(format!("{new}{content}"));
        }

        let hits: Vec<usize> = content.match_indices(old).map(|(p, _)| p).collect();
        if hits.is_empty() {
            return Err(ToolError::new(
                "NO_MATCH",
                "未找到匹配内容。old_string 在文件中不存在，请确认是否与原始文本完全一致（包括缩进和换行）。",
            ));
        }
        if hits.len() > 1 {
            let lines: Vec<String> = hits
                .iter()
                .map(|&p| (content[..p].lines().count() + 1).to_string())
                .collect();
            return Err(ToolError::new(
                "AMBIGUOUS_MATCH",
                format!(
                    "old_string 匹配到 {} 处（第 {} 行）。请提供更多上下文使匹配唯一，或分次逐一替换。",
                    hits.len(),
                    lines.join(", ")
                ),
            ));
        }

        let p = hits[0];
        Ok(format!("{}{}{}", &content[..p], new, &content[p + old.len()..]))
    }
}

#[async_trait]
impl LocalTool for EditFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "edit_file",
            chinese_name: "编辑文件",
            group: "文件.写入",
            description: "在文件中精确查找 old_string 并替换为 new_string。old_string 必须在文件中唯一匹配（恰好出现一次）；如需替换多处请逐一调用。old_string 为空字符串时，将 new_string 插入文件开头。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对启动目录）" },
                    "old_string": { "type": "string", "description": "要被替换的原始字符串，必须与文件内容精确匹配且唯一" },
                    "new_string": { "type": "string", "description": "用于替换的新字符串" }
                },
                "required": ["path", "old_string", "new_string"]
            }),
        }
    }

    fn previews(&self) -> bool {
        true
    }

    async fn invoke(&self, env: &Env, ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        run_write_tool(self, env, ctx, input).await
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let raw = require_str(&input, "path")?;
        let old = require_str(&input, "old_string")?;
        let new = require_str(&input, "new_string")?;

        let abs = env.sandbox.resolve(raw)?;
        let before = read_optional(&abs)?.ok_or_else(|| {
            ToolError::new("NOT_FOUND", format!("文件不存在: {raw}（新建文件请用 create_file 或 write_file）"))
        })?;
        let display = env.sandbox.display(&abs);

        // 匹配错误在这里就冒出来 —— 用户在预览时就知道这次改动落地不了，
        // 而不是点完「确认」才被拒。`invoke` 会再算一遍，两条路的判定完全一致
        // （同一份代码），所以不存在「预览说行、执行说不行」。
        let after = EditFile::splice(&before, old, new)?;
        let summary = format!("编辑 {display}（{}）", delta(&before, &after));

        Ok(Some(Preview::Change(Change {
            abs,
            display,
            before: Some(before),
            after: Some(after),
            summary,
        })))
    }
}

// ── create_file ───────────────────────────────────────────────────────────

pub struct CreateFile;

#[async_trait]
impl LocalTool for CreateFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "create_file",
            chinese_name: "创建文件",
            group: "文件.写入",
            description: "创建一个新的空文件。如果文件已存在则报错。可通过 mkdir 参数自动创建父目录。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要创建的文件路径（相对启动目录）" },
                    "mkdir": { "type": "boolean", "description": "是否自动创建父目录，默认 false" }
                },
                "required": ["path"]
            }),
        }
    }

    fn previews(&self) -> bool {
        true
    }

    async fn invoke(&self, env: &Env, ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        run_write_tool(self, env, ctx, input).await
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let raw = require_str(&input, "path")?;
        let mkdir = require_bool(&input, "mkdir")?;

        let abs = env.sandbox.resolve_for_write(raw, mkdir)?;
        let display = env.sandbox.display(&abs);

        // 已存在就当场报错 —— 这是 `create_file` 与 `write_file` 的全部区别，
        // 也是唯一能防住「以为在新建、其实在覆盖」的地方。
        if abs.exists() {
            return Err(ToolError::new("ALREADY_EXISTS", format!("文件已存在: {display}")));
        }

        Ok(Some(Preview::Change(Change {
            abs,
            display: display.clone(),
            before: None,
            after: Some(String::new()),
            summary: format!("新建空文件 {display}"),
        })))
    }
}

// ── delete_file ───────────────────────────────────────────────────────────

pub struct DeleteFile;

#[async_trait]
impl LocalTool for DeleteFile {
    fn meta(&self) -> ToolMeta {
        ToolMeta {
            namespace: "fs",
            name: "delete_file",
            chinese_name: "删除文件",
            group: "文件.删除",
            description: "删除指定路径的文件。文件不存在则报错。路径相对于客户端启动目录。",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要删除的文件路径（相对启动目录）" }
                },
                "required": ["path"]
            }),
        }
    }

    fn previews(&self) -> bool {
        true
    }

    async fn invoke(&self, env: &Env, ctx: &ToolCtx, input: Value) -> Result<String, ToolError> {
        run_write_tool(self, env, ctx, input).await
    }

    async fn plan(&self, env: &Env, _ctx: &ToolCtx, input: Value) -> Result<Option<Preview>, ToolError> {
        let raw = require_str(&input, "path")?;
        let abs = env.sandbox.resolve(raw)?;
        let display = env.sandbox.display(&abs);

        if !abs.is_file() {
            return Err(ToolError::new("NOT_FILE", format!("路径不是文件: {display}")));
        }
        let before = read_optional(&abs)?
            .ok_or_else(|| ToolError::new("NOT_FOUND", format!("文件不存在: {display}")))?;

        Ok(Some(Preview::Change(Change {
            abs,
            display: display.clone(),
            before: Some(before),
            after: None,
            summary: format!("删除 {display}"),
        })))
    }
}

/// 目录里全部文件的快照。测试用来断言「预览没碰磁盘」。
#[cfg(test)]
pub(crate) fn snapshot_dir(dir: &std::path::Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut v: Vec<(String, Option<Vec<u8>>)> = walk(dir)
        .into_iter()
        .map(|p| {
            let rel = p.strip_prefix(dir).unwrap().display().to_string();
            (rel, std::fs::read(&p).ok())
        })
        .collect();
    v.sort();
    v
}

#[cfg(test)]
fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use crate::tools::{all, Staging};
    use std::time::Duration;

    fn env(tag: &str) -> (Env, PathBuf) {
        let d = std::env::temp_dir().join(format!("host-tools-write-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let env = Env {
            sandbox: Sandbox::new(&d).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        (env, std::fs::canonicalize(&d).unwrap())
    }

    fn tool(name: &str) -> std::sync::Arc<dyn LocalTool> {
        all().into_iter().find(|t| t.meta().full_name() == name).unwrap()
    }

    fn ctx(id: &str) -> ToolCtx {
        ToolCtx { session_id: "s".into(), tool_use_id: id.into() }
    }

    /// 走一遍完整的两阶段：先 `env.preview`（算变更 + 登记暂存），再 `invoke`（落盘）。
    ///
    /// 与 hub 走的路径**完全一致** —— 预览那一步用的就是 `Env::preview`，
    /// 不是测试自己拼的近似物。
    async fn preview_then_run(
        t: &dyn LocalTool,
        env: &Env,
        id: &str,
        input: Value,
    ) -> (Option<Preview>, Result<String, ToolError>) {
        let c = ctx(id);
        let pv = env.preview(t, &c, input.clone()).await.unwrap();
        let r = t.invoke(env, &c, input).await;
        (pv, r)
    }

    #[tokio::test]
    async fn plan_does_not_write_and_invoke_does() {
        let (e, d) = env("basic");
        std::fs::write(d.join("a.txt"), "old\n").unwrap();
        let t = tool("fs.write_file");

        let before = snapshot_dir(&d);
        let pv = e
            .preview(t.as_ref(), &ctx("t1"), json!({"path":"a.txt","content":"new\n"}))
            .await
            .unwrap()
            .unwrap();
        assert!(pv.summary().contains("+1 -1"), "摘要要有增删统计: {}", pv.summary());
        assert_eq!(snapshot_dir(&d), before, "plan 绝不能碰磁盘");

        // 批准：把暂存的变更落盘
        let c = e.staging.take("t1").unwrap();
        c.apply().unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "new\n");
    }

    /// **失效检测**：预览给人看过之后文件被改了，落盘必须被拒。
    /// 少了这条就是「盲写」—— 用预览时看到的旧内容覆盖掉别人刚写的改动。
    #[tokio::test]
    async fn invoke_refuses_when_the_base_changed_after_preview() {
        let (e, d) = env("stale");
        std::fs::write(d.join("a.txt"), "original\n").unwrap();
        let t = tool("fs.write_file");

        // 预览：准备把 original 换成 mine
        e.preview(t.as_ref(), &ctx("t1"), json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap()
            .unwrap();

        // 预览之后，别人（编辑器 / 另一个会话 / 一次 run_command）改了文件
        std::fs::write(d.join("a.txt"), "someone else's work\n").unwrap();

        let err = t
            .invoke(&e, &ctx("t1"), json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "STALE_PREVIEW", "{err}");
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "someone else's work\n",
            "被拒之后磁盘必须原封不动"
        );
    }

    /// 等长内容也算改动 —— 所以比对的是内容而不是大小/时间戳。
    #[tokio::test]
    async fn staleness_detection_is_content_based_not_size_based() {
        let (e, d) = env("stale-eq");
        std::fs::write(d.join("a.txt"), "AAAA\n").unwrap();
        let t = tool("fs.write_file");

        e.preview(t.as_ref(), &ctx("t1"), json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap()
            .unwrap();
        std::fs::write(d.join("a.txt"), "BBBB\n").unwrap(); // 长度一样

        let err = t
            .invoke(&e, &ctx("t1"), json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "STALE_PREVIEW");
    }

    /// `auto_run: true` 的工具从没走过预览 —— 暂存里是空的，这必须能正常落盘。
    /// 这条路径要是被当成异常，所有自动执行的写操作就全废了。
    #[tokio::test]
    async fn invoke_works_without_any_preview() {
        let (e, d) = env("autoran");
        std::fs::write(d.join("a.txt"), "old\n").unwrap();
        let t = tool("fs.write_file");

        let out = t
            .invoke(&e, &ctx("never-previewed"), json!({"path":"a.txt","content":"auto\n"}))
            .await
            .unwrap();
        assert!(out.contains("a.txt"), "{out}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "auto\n");
    }

    /// 暂存被取走一次就没了 —— 同一个 `tool_use_id` 重复执行不该复用已落盘的旧计划。
    #[tokio::test]
    async fn staging_entry_is_consumed_once() {
        let (e, d) = env("once");
        std::fs::write(d.join("a.txt"), "v1\n").unwrap();
        let t = tool("fs.write_file");

        e.preview(t.as_ref(), &ctx("t1"), json!({"path":"a.txt","content":"v2\n"}))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(e.staging.len(), 1);

        t.invoke(&e, &ctx("t1"), json!({"path":"a.txt","content":"v2\n"})).await.unwrap();
        assert_eq!(e.staging.len(), 0, "取走后暂存里不该还留着");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "v2\n");
    }

    #[tokio::test]
    async fn edit_file_replaces_a_unique_match() {
        let (e, d) = env("edit");
        std::fs::write(d.join("a.txt"), "alpha\nbeta\ngamma\n").unwrap();
        let t = tool("fs.edit_file");

        let (pv, r) = preview_then_run(
            t.as_ref(),
            &e,
            "t1",
            json!({"path":"a.txt","old_string":"beta","new_string":"BETA"}),
        )
        .await;
        assert!(pv.is_some());
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "alpha\nBETA\ngamma\n");
    }

    /// 匹配不到 / 匹配多处都要**在预览阶段**就失败 —— 让人当场看到，
    /// 而不是点了「确认」才被拒。
    #[tokio::test]
    async fn edit_file_reports_match_problems_at_preview_time() {
        let (e, d) = env("edit-bad");
        std::fs::write(d.join("a.txt"), "dup\ndup\n").unwrap();
        let t = tool("fs.edit_file");
        let c = ctx("t1");

        let e1 = t
            .plan(&e, &c, json!({"path":"a.txt","old_string":"nope","new_string":"x"}))
            .await
            .unwrap_err();
        assert_eq!(e1.code, "NO_MATCH");

        let e2 = t
            .plan(&e, &c, json!({"path":"a.txt","old_string":"dup","new_string":"x"}))
            .await
            .unwrap_err();
        assert_eq!(e2.code, "AMBIGUOUS_MATCH");
        assert!(e2.message.contains("第 1, 2 行"), "要说清每一处在哪: {}", e2.message);
    }

    #[tokio::test]
    async fn edit_file_with_empty_old_inserts_at_the_top() {
        let (e, d) = env("edit-prefix");
        std::fs::write(d.join("a.txt"), "body\n").unwrap();
        let t = tool("fs.edit_file");
        let (_pv, r) = preview_then_run(
            t.as_ref(),
            &e,
            "t1",
            json!({"path":"a.txt","old_string":"","new_string":"header\n"}),
        )
        .await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "header\nbody\n");
    }

    #[tokio::test]
    async fn create_file_refuses_to_overwrite() {
        let (e, d) = env("create");
        std::fs::write(d.join("exists.txt"), "keep me\n").unwrap();
        let t = tool("fs.create_file");

        let err = t
            .plan(&e, &ctx("t1"), json!({"path":"exists.txt"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_EXISTS");
        assert_eq!(std::fs::read_to_string(d.join("exists.txt")).unwrap(), "keep me\n");

        // 新建（含自动建目录）要成功
        let (_pv, r) = preview_then_run(t.as_ref(), &e, "t2", json!({"path":"sub/new.txt","mkdir":true}))
            .await;
        assert!(r.is_ok(), "{r:?}");
        assert!(d.join("sub/new.txt").is_file());
    }

    #[tokio::test]
    async fn delete_file_removes_it_and_preview_shows_whole_file() {
        let (e, d) = env("delete");
        std::fs::write(d.join("gone.txt"), "line1\nline2\n").unwrap();
        let t = tool("fs.delete_file");

        let (pv, r) = preview_then_run(t.as_ref(), &e, "t1", json!({"path":"gone.txt"})).await;
        let html = pv.unwrap().html();
        assert!(html.contains("-2"), "删除的预览要把删掉的行全列出来: {html}");
        assert!(html.contains("line1"));
        assert!(r.is_ok(), "{r:?}");
        assert!(!d.join("gone.txt").exists());
    }

    #[tokio::test]
    async fn write_tools_all_deny_escapes() {
        let (e, _d) = env("deny");
        for name in ["fs.write_file", "fs.edit_file", "fs.create_file", "fs.delete_file"] {
            let t = tool(name);
            let err = t
                .plan(&e, &ctx("t1"), json!({"path":"../escape.txt","content":"x","old_string":"a","new_string":"b"}))
                .await
                .unwrap_err();
            assert_eq!(err.code, "PATH_DENIED", "{name} 应拒绝越界路径，实际: {err}");
        }
    }

    /// 预览渲染出来的 HTML 必须是自包含的（沙箱 CSP 挡掉一切外链）。
    #[tokio::test]
    async fn preview_html_is_self_contained() {
        let (e, d) = env("html");
        std::fs::write(d.join("a.txt"), "x\n").unwrap();
        let pv = tool("fs.write_file")
            .plan(&e, &ctx("t1"), json!({"path":"a.txt","content":"y\n"}))
            .await
            .unwrap()
            .unwrap();
        let html = pv.html();
        for bad in ["src=\"http", "href=\"http", "<link", "<script"] {
            assert!(!html.contains(bad), "不该出现 {bad}");
        }
    }

    /// `..` 写在中间也不行：`a/../../b` 的词法形式看着正常。
    #[tokio::test]
    async fn nested_parent_escape_is_denied() {
        let (e, d) = env("nested");
        std::fs::create_dir(d.join("a")).unwrap();
        let err = tool("fs.write_file")
            .plan(&e, &ctx("t1"), json!({"path":"a/../../x.txt","content":"x"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, "PATH_DENIED");
    }
}
