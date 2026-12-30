//! 写工具：写入、编辑、创建、删除。**这四个是全系统「预览」机制的主要用户。**
//!
//! # 两阶段怎么写
//!
//! 每个工具都实现 `preview`（算出变更、不落盘）和 `execute_with`（落盘）。
//! 两阶段之间的桥是 [`Staging`]：`preview` 把算出的 [`Change`] 按 `tool_use_id`
//! 存起来，`execute_with` 取出来直接用。
//!
//! `execute_with` 的三种情形，对应三件不同的事：
//!
//! | 情形 | 处理 | 为什么 |
//! |---|---|---|
//! | 暂存里有，且基线没变 | 直接用 | 预览给用户看的就是这个，落盘必须是同一个东西 |
//! | 暂存里有，但基线变了 | **报错** | 预览期间文件被人改了，落盘等于盲写 |
//! | 暂存里没有 | 按当前磁盘重新算 | 进程重启过 / 没走审批（`auto_run`），无从对齐也无从失效 |
//!
//! 「暂存里没有」这条容易被误当成异常，其实它是**正常路径**：`auto_run: true` 的
//! 工具根本不调 `preview`（系统设计如此，见 `Tool::preview` 的说明），所以直接
//! 执行时暂存里必然是空的。

use super::{delta, read_optional, require_bool, require_str, Change, Preview};
use crate::plugins::protocol::ToolTpl;
use crate::tools::shell::Sandbox;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::{json, Value};

/// 写工具的公共骨架：`preview` 算出变更 → `execute_with` 校验基线后落盘。
///
/// 四个工具的差别只在「怎么算出 [`Change`]」，落盘和失效判定一模一样 ——
/// 这段逻辑写四遍的话，迟早有一个漏掉基线校验，而漏掉的那个就是「盲写」。
async fn apply_change(
    input: Value,
    ctx: &ToolContext,
    sandbox: &Sandbox,
    plan: PlanFn,
) -> Result<String, String> {
    let staged = ctx.staging.take(&ctx.tool_use_id);

    let change = match staged {
        Some(c) => {
            // 预览给人看过，就必须落盘成同一个东西。这里比对的是**整个文件内容**，
            // 不是时间戳或大小：预览期间被写入等长内容也要能查出来。
            let now = read_optional(&c.abs)?;
            if now != c.before {
                return Err(format!(
                    "预览已失效：`{}` 在你确认之前被改动过。为避免覆盖别人的修改，\
                     这次执行已中止。请重新发起这次修改。",
                    c.display
                ));
            }
            c
        }
        // 没有暂存：可能是 auto_run（从没预览过），也可能是进程重启过。
        // 两种情况下「按当前磁盘重新算一遍」都是对的 —— 没有一份给人看过的预览
        // 需要对上，也就无所谓失效。
        None => match plan(sandbox, &input)? {
            Some(Preview::Change(c)) => c,
            // plan 为 None 说明这个工具根本不该走这条路（四个写工具都有 plan）
            _ => return Err("这个工具没能算出要做什么，已中止（不会盲写）".to_string()),
        },
    };

    change.apply().map_err(|e| format!("写入失败: {e}"))?;
    Ok(change.summary)
}

/// 一个写工具的「算出变更」函数。四个工具各实现一份，语义与 `preview` 一致。
type PlanFn = fn(&Sandbox, &Value) -> Result<Option<Preview>, String>;

// ── write_file ────────────────────────────────────────────────────────────

pub struct WriteFile;

fn plan_write_file(sandbox: &Sandbox, input: &Value) -> Result<Option<Preview>, String> {
    let raw = require_str(input, "path")?;
    let content = require_str(input, "content")?;
    let mkdir = require_bool(input, "mkdir")?;

    let abs = sandbox.resolve_for_write(raw, mkdir)?;
    let before = read_optional(&abs)?;
    let display = sandbox.display(&abs);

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

#[async_trait]
impl Tool for WriteFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.write_file".into(),
            chinese_name: "写入文件".into(),
            group: "文件.写入".into(),
            description: "创建或覆盖一个文件并写入内容。可通过 mkdir 参数自动创建父目录。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作目录）" },
                    "content": { "type": "string", "description": "要写入的完整内容" },
                    "mkdir": { "type": "boolean", "description": "是否自动创建父目录，默认 false" }
                },
                "required": ["path", "content"]
            }),
            tpl: ToolTpl {
                preview: Some(crate::tools::shell::DIFF_PREVIEW_TPL.to_string()),
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">写入</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("写入 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Update,
            }],
            write: true,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let text = apply_change(input, ctx, &sandbox, plan_write_file).await?;
        Ok(ToolOutcome::text(text))
    }

    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<Value> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let pv = plan_write_file(&sandbox, &input).ok()??;
        ctx.staging.put(&ctx.tool_use_id, change_of(&pv));
        Some(pv.to_json())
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
    fn splice(content: &str, old: &str, new: &str) -> Result<String, String> {
        if old.is_empty() {
            return Ok(format!("{new}{content}"));
        }

        let hits: Vec<usize> = content.match_indices(old).map(|(p, _)| p).collect();
        if hits.is_empty() {
            return Err("未找到匹配内容。old_string 在文件中不存在，请确认是否与原始文本完全一致（包括缩进和换行）。".to_string());
        }
        if hits.len() > 1 {
            let lines: Vec<String> = hits
                .iter()
                .map(|&p| (content[..p].lines().count() + 1).to_string())
                .collect();
            return Err(format!(
                "old_string 匹配到 {} 处（第 {} 行）。请提供更多上下文使匹配唯一，或分次逐一替换。",
                hits.len(),
                lines.join(", ")
            ));
        }

        let p = hits[0];
        Ok(format!(
            "{}{}{}",
            &content[..p],
            new,
            &content[p + old.len()..]
        ))
    }
}

fn plan_edit_file(sandbox: &Sandbox, input: &Value) -> Result<Option<Preview>, String> {
    let raw = require_str(input, "path")?;
    let old = require_str(input, "old_string")?;
    let new = require_str(input, "new_string")?;

    let abs = sandbox.resolve(raw)?;
    let before = read_optional(&abs)?
        .ok_or_else(|| format!("文件不存在: {raw}（新建文件请用 create_file 或 write_file）"))?;
    let display = sandbox.display(&abs);

    // 匹配错误在这里就冒出来 —— 用户在预览时就知道这次改动落地不了，
    // 而不是点完「确认」才被拒。`execute_with` 会再算一遍，两条路的判定完全一致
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

#[async_trait]
impl Tool for EditFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.edit_file".into(),
            chinese_name: "编辑文件".into(),
            group: "文件.写入".into(),
            description: "在文件中精确查找 old_string 并替换为 new_string。old_string 必须在文件中唯一匹配（恰好出现一次）；如需替换多处请逐一调用。old_string 为空字符串时，将 new_string 插入文件开头。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作目录）" },
                    "old_string": { "type": "string", "description": "要被替换的原始字符串，必须与文件内容精确匹配且唯一" },
                    "new_string": { "type": "string", "description": "用于替换的新字符串" }
                },
                "required": ["path", "old_string", "new_string"]
            }),
            tpl: ToolTpl {
                preview: Some(crate::tools::shell::DIFF_PREVIEW_TPL.to_string()),
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem">
  <span style="color:var(--ds-text-dim)">编辑</span>
  <code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code>
</div>"#
                        .into(),
                ),
                args_label: Some("编辑 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Update,
            }],
            write: true,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let text = apply_change(input, ctx, &sandbox, plan_edit_file).await?;
        Ok(ToolOutcome::text(text))
    }

    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<Value> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let pv = plan_edit_file(&sandbox, &input).ok()??;
        ctx.staging.put(&ctx.tool_use_id, change_of(&pv));
        Some(pv.to_json())
    }
}

// ── create_file ───────────────────────────────────────────────────────────

pub struct CreateFile;

fn plan_create_file(sandbox: &Sandbox, input: &Value) -> Result<Option<Preview>, String> {
    let raw = require_str(input, "path")?;
    let mkdir = require_bool(input, "mkdir")?;

    let abs = sandbox.resolve_for_write(raw, mkdir)?;
    let display = sandbox.display(&abs);

    // 已存在就当场报错 —— 这是 `create_file` 与 `write_file` 的全部区别，
    // 也是唯一能防住「以为在新建、其实在覆盖」的地方。
    if abs.exists() {
        return Err(format!("文件已存在: {display}"));
    }

    Ok(Some(Preview::Change(Change {
        abs,
        display: display.clone(),
        before: None,
        after: Some(String::new()),
        summary: format!("新建空文件 {display}"),
    })))
}

#[async_trait]
impl Tool for CreateFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.create_file".into(),
            chinese_name: "创建文件".into(),
            group: "文件.写入".into(),
            description: "创建一个新的空文件。如果文件已存在则报错。可通过 mkdir 参数自动创建父目录。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要创建的文件路径（相对工作目录）" },
                    "mkdir": { "type": "boolean", "description": "是否自动创建父目录，默认 false" }
                },
                "required": ["path"]
            }),
            tpl: ToolTpl {
                preview: Some(crate::tools::shell::DIFF_PREVIEW_TPL.to_string()),
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">新建</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("新建 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Create,
            }],
            write: true,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let text = apply_change(input, ctx, &sandbox, plan_create_file).await?;
        Ok(ToolOutcome::text(text))
    }

    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<Value> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let pv = plan_create_file(&sandbox, &input).ok()??;
        ctx.staging.put(&ctx.tool_use_id, change_of(&pv));
        Some(pv.to_json())
    }

}

// ── delete_file ───────────────────────────────────────────────────────────

pub struct DeleteFile;

fn plan_delete_file(sandbox: &Sandbox, input: &Value) -> Result<Option<Preview>, String> {
    let raw = require_str(input, "path")?;
    let abs = sandbox.resolve(raw)?;
    let display = sandbox.display(&abs);

    if !abs.is_file() {
        return Err(format!("路径不是文件: {display}"));
    }
    let before = read_optional(&abs)?.ok_or_else(|| format!("文件不存在: {display}"))?;

    Ok(Some(Preview::Change(Change {
        abs,
        display: display.clone(),
        before: Some(before),
        after: None,
        summary: format!("删除 {display}"),
    })))
}

#[async_trait]
impl Tool for DeleteFile {
    fn def(&self) -> &ToolDef {
        static D: std::sync::LazyLock<ToolDef> = std::sync::LazyLock::new(|| {
            ToolDef {
            name: "fs.delete_file".into(),
            chinese_name: "删除文件".into(),
            group: "文件.删除".into(),
            description: "删除指定路径的文件。文件不存在则报错。路径相对于工作目录。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要删除的文件路径（相对工作目录）" }
                },
                "required": ["path"]
            }),
            tpl: ToolTpl {
                preview: Some(crate::tools::shell::DIFF_PREVIEW_TPL.to_string()),
                args: Some(
                    r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">删除</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ path }}</code></div>"#
                        .into(),
                ),
                args_label: Some("删除 {{ path }}".into()),
                ..Default::default()
            },
            resources: vec![crate::sop::spec::ResourceDecl {
                param: "path".into(),
                kind: "path".into(),
                access: crate::sop::spec::ResourceAccess::Delete,
            }],
            write: true,
        }
        });
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("本机工具需要会话上下文（工作目录），不能直接执行。".to_string())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let sandbox = super::sandbox_of(ctx)?;
        let text = apply_change(input, ctx, &sandbox, plan_delete_file).await?;
        Ok(ToolOutcome::text(text))
    }

    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<Value> {
        let sandbox = super::sandbox_of(ctx).ok()?;
        let pv = plan_delete_file(&sandbox, &input).ok()??;
        ctx.staging.put(&ctx.tool_use_id, change_of(&pv));
        Some(pv.to_json())
    }

}

/// 从一次 `Preview` 里取出 `Change` 存进暂存区。
fn change_of(pv: &Preview) -> Change {
    match pv {
        Preview::Change(c) => c.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::tools::ToolContext;
    use std::path::PathBuf;

    /// 一个指向临时目录的 ToolContext。沙箱根就是它。
    ///
    /// 目录不删：这些测试各自用不同的 tag，互不干扰，而清理失败（Windows 上文件
    /// 还被占着）会让本来通过的测试变红，得不偿失。
    fn ctx(tag: &str, tool_use_id: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-write-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        (
            ToolContext {
                session_id: "s".into(),
                tool_use_id: tool_use_id.into(),
                workspace_root: Some(d.to_string_lossy().into_owned()),
                staging: Default::default(),
                ..Default::default()
            },
            d,
        )
    }

    async fn run<T: Tool>(tool: &T, ctx: &ToolContext, input: Value) -> Result<String, String> {
        run_with(tool, ctx, input).await.map(|o| o.content)
    }

    async fn run_with<T: Tool>(
        tool: &T,
        ctx: &ToolContext,
        input: Value,
    ) -> Result<ToolOutcome, String> {
        tool.execute_with(input, ctx).await
    }

    /// 这些工具都不会用 runner（它们不调别的工具）。
    // ── 两阶段的核心 ──────────────────────────────────────────────────────

    /// **预览不许写盘，执行必须写盘。** 这是整个审批机制的地基：
    /// 预览写了盘，用户拒绝也来不及；执行不写，用户批准了却没生效。
    #[tokio::test]
    async fn preview_does_not_write_but_execute_does() {
        let (c, d) = ctx("two-phase", "t1");
        let input = json!({"path":"a.txt","content":"hello\n"});

        let pv = WriteFile.preview(input.clone(), &c).await;
        assert!(pv.is_some(), "写工具必须有预览");
        assert!(!d.join("a.txt").exists(), "预览阶段不该创建文件");

        run(&WriteFile, &c, input).await.unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "hello\n");
    }

    /// 预览之后文件被别人改了 → 拒绝写入，不许盲写覆盖。
    ///
    /// 这是「暂存」这个机制存在的全部理由。
    #[tokio::test]
    async fn execute_refuses_when_the_base_changed_after_preview() {
        let (c, d) = ctx("stale", "t1");
        let f = d.join("a.txt");
        std::fs::write(&f, "original\n").unwrap();

        // 预览：准备把 original 改成 mine
        WriteFile
            .preview(json!({"path":"a.txt","content":"mine\n"}), &c)
            .await
            .unwrap();

        // 用户还没点确认，别人改了文件
        std::fs::write(&f, "someone else\n").unwrap();

        let err = run(&WriteFile, &c, json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap_err();
        assert!(err.contains("预览已失效"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "someone else\n",
            "被拒绝时绝不能动那个文件"
        );
    }

    /// 失效判定按**内容**比对，不是大小 —— 预览期间被写入一个等长但不同的内容，
    /// 也必须查得出来。按大小比的话这种情况会静默通过，然后覆盖掉别人的修改。
    #[tokio::test]
    async fn staleness_detection_is_content_based_not_size_based() {
        let (c, d) = ctx("content-based", "t1");
        let f = d.join("a.txt");
        std::fs::write(&f, "aaaaaaaa\n").unwrap(); // 9 字节

        WriteFile
            .preview(json!({"path":"a.txt","content":"mine\n"}), &c)
            .await
            .unwrap();

        std::fs::write(&f, "bbbbbbbb\n").unwrap(); // 同样 9 字节
        let err = run(&WriteFile, &c, json!({"path":"a.txt","content":"mine\n"}))
            .await
            .unwrap_err();
        assert!(err.contains("预览已失效"), "{err}");
    }

    /// 没走过预览（`auto_run: true` 的工具就是这样）也要能直接执行。
    /// 这是**正常路径**，不是异常 —— 暂存里空着，按当前磁盘重算即可。
    #[tokio::test]
    async fn execute_works_without_any_preview() {
        let (c, d) = ctx("no-preview", "t1");
        run(&WriteFile, &c, json!({"path":"a.txt","content":"direct\n"}))
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "direct\n"
        );
    }

    /// 暂存用一次就该消失。否则同一个 tool_use_id 第二次执行会拿着已经过期的
    /// 变更去写盘，而那次写盘完全没经过审批。
    #[tokio::test]
    async fn staging_entry_is_consumed_once() {
        let (c, d) = ctx("consume", "t1");
        WriteFile
            .preview(json!({"path":"a.txt","content":"one\n"}), &c)
            .await
            .unwrap();
        run(&WriteFile, &c, json!({"path":"a.txt","content":"one\n"}))
            .await
            .unwrap();

        // 第二次：暂存已空，且文件内容已经是 one，按当前磁盘重算也得到 one
        assert!(c.staging.take("t1").is_none(), "暂存应当已被取走");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "one\n");
    }

    // ── edit_file ─────────────────────────────────────────────────────────

    #[tokio::test]
    async fn edit_file_replaces_a_unique_match() {
        let (c, d) = ctx("edit", "t1");
        std::fs::write(d.join("a.txt"), "alpha\nbeta\ngamma\n").unwrap();
        run(
            &EditFile,
            &c,
            json!({"path":"a.txt","old_string":"beta","new_string":"BETA"}),
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "alpha\nBETA\ngamma\n"
        );
    }

    /// 匹配到多处 / 匹配不到，都要在**预览阶段**就报出来 ——
    /// 用户在确认前就该知道这次改动落地不了，而不是点完确认才被拒。
    #[tokio::test]
    async fn edit_file_reports_match_problems_at_preview_time() {
        let (c, d) = ctx("edit-bad", "t1");
        std::fs::write(d.join("a.txt"), "dup\ndup\n").unwrap();

        let many = run(
            &EditFile,
            &c,
            json!({"path":"a.txt","old_string":"dup","new_string":"x"}),
        )
        .await
        .unwrap_err();
        assert!(many.contains("2 处"), "多处匹配要报出数量: {many}");
        assert!(
            many.contains("第 1, 2 行") || many.contains("第 1"),
            "要列出每一处的行号: {many}"
        );

        let none = run(
            &EditFile,
            &c,
            json!({"path":"a.txt","old_string":"nope","new_string":"x"}),
        )
        .await
        .unwrap_err();
        assert!(none.contains("未找到匹配内容"), "{none}");

        // 而且都没动文件
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "dup\ndup\n"
        );
    }

    /// 空 old_string = 插到文件开头。这是 `edit_file` 的一个约定用法。
    #[tokio::test]
    async fn edit_file_with_empty_old_inserts_at_the_top() {
        let (c, d) = ctx("edit-empty", "t1");
        std::fs::write(d.join("a.txt"), "body\n").unwrap();
        run(
            &EditFile,
            &c,
            json!({"path":"a.txt","old_string":"","new_string":"head\n"}),
        )
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "head\nbody\n"
        );
    }

    // ── create / delete ───────────────────────────────────────────────────

    /// `create_file` 与 `write_file` 的**全部区别**就在这一条：
    /// 已存在必须报错，否则「以为在新建、其实在覆盖」的事故就拦不住。
    #[tokio::test]
    async fn create_file_refuses_to_overwrite() {
        let (c, d) = ctx("create", "t1");
        std::fs::write(d.join("a.txt"), "keep me\n").unwrap();
        let err = run(&CreateFile, &c, json!({"path":"a.txt"}))
            .await
            .unwrap_err();
        assert!(err.contains("已存在"), "{err}");
        assert_eq!(
            std::fs::read_to_string(d.join("a.txt")).unwrap(),
            "keep me\n"
        );

        // 预览阶段同样要拒
        assert!(CreateFile
            .preview(json!({"path":"a.txt"}), &c)
            .await
            .is_none());
    }

    #[tokio::test]
    async fn delete_file_removes_it_and_preview_shows_whole_file() {
        let (c, d) = ctx("delete", "t1");
        std::fs::write(d.join("a.txt"), "bye\n").unwrap();

        let pv = DeleteFile
            .preview(json!({"path":"a.txt"}), &c)
            .await
            .expect("删除也要有预览");
        assert!(
            pv["lines"].as_array().is_some_and(|l| !l.is_empty()),
            "预览要能渲染出被删的内容: {pv}"
        );

        run(&DeleteFile, &c, json!({"path":"a.txt"})).await.unwrap();
        assert!(!d.join("a.txt").exists());
    }

    // ── 沙箱 ──────────────────────────────────────────────────────────────

    /// 四个写工具**全部**都要拒绝越界路径。
    ///
    /// 这里刻意不挑一个代表 —— 每个工具各写一遍路径解析，漏掉一处就是一个洞。
    #[tokio::test]
    async fn write_tools_all_deny_escapes() {
        let (c, _d) = ctx("escape", "t1");
        // 沙箱的拒绝文案有两种：含 `..` 的说「不允许」，绝对路径的说「不在工作目录内」。
        // 这里只认「被拒了」这个事实，不绑死文案用词 —— 文案是给人看的，会变。
        fn denied(e: &str) -> bool {
            e.contains("..") || e.contains("工作目录") || e.contains("无法访问")
        }
        for p in ["../outside.txt", "/etc/passwd", "sub/../../up.txt"] {
            let e = run(&WriteFile, &c, json!({"path":p,"content":"x"}))
                .await
                .unwrap_err();
            assert!(denied(&e), "write_file 放过了 `{p}`: {e}");

            let e = run(&CreateFile, &c, json!({"path":p})).await.unwrap_err();
            assert!(denied(&e), "create_file 放过了 `{p}`: {e}");

            let e = run(
                &EditFile,
                &c,
                json!({"path":p,"old_string":"a","new_string":"b"}),
            )
            .await
            .unwrap_err();
            assert!(denied(&e), "edit_file 放过了 `{p}`: {e}");

            let e = run(&DeleteFile, &c, json!({"path":p})).await.unwrap_err();
            assert!(denied(&e), "delete_file 放过了 `{p}`: {e}");
        }
    }

    /// 嵌套的 `..`（`a/b/../../..`）同样要拒 —— 只看第一段的话会漏。
    #[tokio::test]
    async fn nested_parent_escape_is_denied() {
        let (c, d) = ctx("nested", "t1");
        std::fs::create_dir(d.join("a")).unwrap();
        let e = run(
            &WriteFile,
            &c,
            json!({"path":"a/../../x.txt","content":"x"}),
        )
        .await
        .unwrap_err();
        assert!(e.contains("..") || e.contains("启动目录"), "{e}");
    }

    // ── 预览数据 / 模板 ────────────────────────────────────────────────────

    /// 预览数据里是 **diff 行**，不是 HTML；HTML 交给模板去拼。
    #[tokio::test]
    async fn preview_data_is_diff_rows_not_html() {
        let (c, _d) = ctx("rows", "t1");
        let root = std::path::Path::new(c.workspace_root.as_ref().unwrap());
        std::fs::write(root.join("a.txt"), "old\n").unwrap();

        let pv = WriteFile
            .preview(json!({"path":"a.txt","content":"new\n"}), &c)
            .await
            .unwrap();
        assert_eq!(pv["kind"], "change");
        assert_eq!(pv["path"], "a.txt");
        assert_eq!(pv["ins"], 1);
        assert_eq!(pv["del"], 1);
        let lines = pv["lines"].as_array().unwrap();
        assert!(lines
            .iter()
            .any(|l| l["cls"] == "del" && l["text"] == "old"));
        assert!(lines
            .iter()
            .any(|l| l["cls"] == "ins" && l["text"] == "new"));
        assert!(pv.get("html").is_none(), "预览数据里不该有 HTML");
    }

    /// diff 模板要自包含（沙箱 `default-src 'none'`：不许外链、样式内联），
    /// 而且要真的用得上 `{% for %}` 遍历行。
    #[test]
    fn diff_template_is_self_contained_and_iterates_rows() {
        let t = WriteFile
            .def()
            .tpl
            .preview
            .as_deref()
            .expect("写工具必须有 diff 模板");
        assert!(t.contains("<style>"), "样式必须内联");
        for bad in ["src=\"http", "href=\"http", "<script"] {
            assert!(!t.contains(bad), "不该出现 `{bad}`");
        }
        assert!(t.contains("{% for row in lines %}"), "要遍历 diff 行");
        assert!(t.contains("{{ row.cls }}"), "行类型直接当类名用");
    }

    // ── 元信息 ────────────────────────────────────────────────────────────

    /// 每个写工具都要有预览模板与单行参数模板 —— 缺了卡片就只剩一坨 JSON。
    #[test]
    fn write_tools_declare_preview_tpl_and_params_text() {
        fn assert_ok<T: Tool>(t: &T) {
            assert!(
                t.def().tpl.preview.is_some(),
                "{} 缺 tpl.preview",
                t.def().name
            );
            assert!(
                t.def().tpl.args_label.is_some(),
                "{} 缺 tpl.args_label",
                t.def().name
            );
        }
        assert_ok(&WriteFile);
        assert_ok(&EditFile);
        assert_ok(&CreateFile);
        assert_ok(&DeleteFile);
    }
}
