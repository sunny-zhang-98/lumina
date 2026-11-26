//! 本地工具集：文件 / 命令 / 搜索。
//!
//! # 这些工具搬过来之前在哪
//!
//! 它们原本是 hub 的内置工具（`src/tools/fs/`、`src/tools/web/`），只能操作 hub
//! 所在机器的文件系统。搬到客户端之后**名字一个都没改**：`fs.read_file`、
//! `web.search` 还是老名字，所以 `roles.tools` 里存的白名单一个字都不用动。
//!
//! 改的只有两处：
//! - 身份从「内置」变成「插件 `host` 提供，占用命名空间 `fs` / `web`」
//! - 所有路径都相对**启动目录**解析，而不是进程的当前目录
//!
//! # 写操作的两阶段
//!
//! 写文件的工具（`write_file` / `edit_file` / `create_file` / `delete_file`）
//! 都实现 [`LocalTool::plan`]：算出「假如执行会怎样」但**不落盘**。审批卡片拿它
//! 渲染 diff；用户批准后才走 `invoke` 真正落盘。
//!
//! 连接这两段的是 [`Staging`]：`plan` 把结果按 `tool_use_id` 存进去，`invoke`
//! 取出来用。取不到（客户端重启过）就按当前磁盘状态重新推导 —— 那是安全的，
//! 因为没有「之前给人看过什么」需要对齐。取到但基线变了（预览期间文件被人改了）
//! 则报错，**不盲写**。

pub mod read;
pub mod gaze;
pub mod run;
pub mod search;
pub mod split;
pub mod move_lines;
pub mod web;
pub mod write;

use crate::sandbox::Sandbox;
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 工具在系统里的身份。`namespace` 与 `name` 一起拼成对外的完整名。
///
/// **与 `plugin_id` 无关**：整条连接的 `plugin_id` 是 `host`，但它同时提供
/// `fs.*` 和 `web.*`。这正是协议里把这两个键分开的原因。
pub struct ToolMeta {
    pub namespace: &'static str,
    pub name: &'static str,
    pub chinese_name: &'static str,
    /// 面板分组，形如 `"文件.读取"`。空串 = 未声明。
    pub group: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

impl ToolMeta {
    /// `fs.read_file`。与 hub 侧 `PluginTool::new` 的拼法一致。
    pub fn full_name(&self) -> String {
        format!("{}.{}", self.namespace, self.name)
    }
}

/// 工具的业务失败。
///
/// **这是业务失败，不是协议故障**：它会被装进 `{ok: false, error: {…}}` 回给 hub，
/// 最终作为 tool_result 交给模型，模型据此可以换个参数重试。协议故障（连不上、
/// 帧不合法）走的是另一条路（`Failure` 帧），两者的区别在协议文档里有明确说明。
#[derive(Debug, Clone)]
pub struct ToolError {
    pub code: &'static str,
    pub message: String,
}

impl ToolError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl From<crate::sandbox::Denied> for ToolError {
    fn from(d: crate::sandbox::Denied) -> Self {
        ToolError::new("PATH_DENIED", d.to_string())
    }
}

/// 一次「假如执行会怎样」的完整描述。
#[derive(Debug)]
pub enum Preview {
    /// 文件变更 —— 渲染成 diff。
    Change(Change),
    /// 非文件变更（如即将执行的命令）—— 渲染成说明卡片。
    ///
    /// 它**不进** [`Staging`]：没有「落盘」这一步要对齐，也就无所谓失效。
    Note(Note),
}

impl Preview {
    /// 给审批卡片看的一行摘要。
    pub fn summary(&self) -> String {
        match self {
            Preview::Change(c) => c.summary.clone(),
            Preview::Note(n) => n.summary.clone(),
        }
    }

    /// 给沙箱 iframe 渲染的 HTML。
    pub fn html(&self) -> String {
        match self {
            Preview::Change(c) => c.render(),
            Preview::Note(n) => n.html.clone(),
        }
    }
}

/// 一次文件变更。`before` / `after` 为 `None` 分别表示「原本不存在」与「将被删除」。
#[derive(Debug, Clone)]
pub struct Change {
    /// 绝对路径（已过沙箱校验）。
    pub abs: PathBuf,
    /// 相对启动目录的展示路径 —— diff 头部和日志用它，别把用户的绝对路径满世界播。
    pub display: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// 一行摘要，如 `已修改 a.txt (+3 -1)`。
    pub summary: String,
}

impl Change {
    pub fn render(&self) -> String {
        let path = &self.display;
        match (&self.before, &self.after) {
            // 新建
            (None, Some(after)) => crate::diff::render_whole(path, after, true),
            // 删除
            (Some(before), None) => crate::diff::render_whole(path, before, false),
            (Some(before), Some(after)) => {
                crate::diff::render_html(path, &crate::diff::lines(before, after), None)
            }
            // 两侧都没有：没有内容可看（比如 create_file 建了个空文件）
            (None, None) => crate::diff::render_html(
                path,
                &[],
                Some("将创建一个空文件（内容不变，无 diff 可显示）"),
            ),
        }
    }

    /// 把变更落到磁盘上。
    pub fn apply(&self) -> std::io::Result<()> {
        match &self.after {
            Some(content) => std::fs::write(&self.abs, content),
            // after 为 None = 删除
            None => std::fs::remove_file(&self.abs),
        }
    }
}

/// 不涉及文件变更的预览。
#[derive(Debug, Clone)]
pub struct Note {
    pub summary: String,
    pub html: String,
}

/// 一次预览的暂存：`tool_use_id` → 当时算出的变更。
///
/// 键是 `tool_use_id` 而不是路径，理由是**审批的粒度就是一次调用**：同一个文件被
/// 连续改两次是两个不同的 `tool_use_id`，各自的预览互不覆盖。
#[derive(Default)]
pub struct Staging {
    inner: Mutex<HashMap<String, Change>>,
}

impl Staging {
    pub fn put(&self, tool_use_id: &str, change: Change) {
        if tool_use_id.is_empty() {
            // 没有 id 就没法在 invoke 时对上 —— 存进去只会白白占内存
            return;
        }
        self.inner.lock().unwrap().insert(tool_use_id.to_string(), change);
    }

    pub fn take(&self, tool_use_id: &str) -> Option<Change> {
        if tool_use_id.is_empty() {
            return None;
        }
        self.inner.lock().unwrap().remove(tool_use_id)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }
}

/// 工具运行时要的东西。所有工具都只通过它接触外部世界。
pub struct Env {
    pub sandbox: Sandbox,
    pub staging: Staging,
    /// `run_command` 的超时。原来的内置工具写死 30 秒，这里保留同一个默认值，
    /// 但允许用环境变量覆盖 —— 搬到了客户端，用户自己的机器上跑构建可能不止 30 秒。
    pub command_timeout: Duration,
}

impl Env {
    /// 跑一次完整的预览：算变更 → **登记暂存** → 交给调用方渲染。
    ///
    /// 「登记暂存」这一步只在这里做，是刻意的：它是 `plan` 与 `invoke` 之间唯一的
    /// 耦合点，散到各个调用方的话，漏掉一处就会出现「批准后按当前磁盘重算」——
    /// 那会悄悄放弃失效检测（重算路径不校验基线，因为无从对齐）。
    ///
    /// 只读工具的 `plan` 返回 `None`，什么也不会登记。
    pub async fn preview(
        &self,
        tool: &dyn LocalTool,
        ctx: &ToolCtx,
        input: Value,
    ) -> Result<Option<Preview>, ToolError> {
        let pv = tool.plan(self, ctx, input).await?;
        if let Some(Preview::Change(c)) = &pv {
            self.staging.put(&ctx.tool_use_id, c.clone());
        }
        Ok(pv)
    }
}

/// 一条工具调用的上下文，原样来自 hub 的 `invoke.context`。
#[derive(Debug, Clone, Default)]
pub struct ToolCtx {
    /// 目前**没有工具读它** —— 工具自己就是按会话隔离的，日志里也直接打
    /// `InvokeParams`。留着是因为它照抄协议的 `InvokeContext`：将来要做
    /// 按会话的配额或审计时，在这里加一行就够，不必再改一遍所有签名。
    #[allow(dead_code)]
    pub session_id: String,
    /// 暂存键。`plan` 与 `invoke` 靠它对齐同一次调用。
    pub tool_use_id: String,
}

#[async_trait]
pub trait LocalTool: Send + Sync {
    fn meta(&self) -> ToolMeta;

    /// 本工具是否实现了 `preview`。注册时据此上报 `preview: true`。
    ///
    /// 声明和实现**同源**（都由 [`plan`](Self::plan) 决定），不会出现「声明了支持
    /// 预览但实现里没有」这种对不上的情况。
    fn previews(&self) -> bool {
        false
    }

    /// 执行。返回给模型看的文本。
    async fn invoke(&self, env: &Env, ctx: &ToolCtx, input: Value)
        -> Result<String, ToolError>;

    /// 算出「假如执行会怎样」，但**不产生任何副作用**。
    ///
    /// 默认没有预览。只读工具不需要实现它。
    ///
    /// 契约（协议文档里对插件作者的要求，这里同样适用）：
    /// - 用户可能最终拒绝，系统也可能预览完再也不调 `invoke`。
    /// - 调用方（hub）**永远容忍失败** —— 这里返回错误只会让卡片没有预览，
    ///   审批照常进行。所以别怕报错，但更别在这里做任何写操作。
    async fn plan(&self, _env: &Env, _ctx: &ToolCtx, _input: Value)
        -> Result<Option<Preview>, ToolError> {
        Ok(None)
    }
}

/// 全部工具，顺序即注册顺序（也是面板里的默认顺序）。
pub fn all() -> Vec<Arc<dyn LocalTool>> {
    vec![
        Arc::new(read::ReadFile),
        Arc::new(gaze::ReadFileFocus),
        Arc::new(gaze::ReadFileGlance),
        Arc::new(read::ReadMany),
        Arc::new(read::ListDir),
        Arc::new(write::WriteFile),
        Arc::new(write::EditFile),
        Arc::new(write::CreateFile),
        Arc::new(write::DeleteFile),
        Arc::new(search::Glob),
        Arc::new(search::Grep),
        Arc::new(split::SplitFile),
        Arc::new(move_lines::MoveLines),
        Arc::new(run::RunCommand),
        Arc::new(web::WebSearch),
    ]
}

// ── 给写工具用的共用小件 ──────────────────────────────────────────────────

/// 读一个文件；不存在时返回 `None`（而不是错误）。
///
/// 「不存在」在很多地方是**正常输入**而不是失败：`write_file` 新建文件、
/// `create_file` 要求它不存在、diff 要区分「新建」和「修改」。把它们塞进
/// `Result` 的错误分支会让每个调用点都要去分辨「是 IO 错了还是文件不在」。
pub(crate) fn read_optional(path: &std::path::Path) -> Result<Option<String>, ToolError> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ToolError::new("IO", format!("读取 {} 失败: {e}", path.display()))),
    }
}

/// `+N -M` 形式的一行统计，给摘要用。
pub(crate) fn delta(before: &str, after: &str) -> String {
    let (ins, del) = crate::diff::stat(&crate::diff::lines(before, after));
    format!("+{ins} -{del}")
}

pub(crate) fn require_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    input[key]
        .as_str()
        .ok_or_else(|| ToolError::new("INVALID_ARGS", format!("缺少 `{key}` 参数，或它不是字符串")))
}

/// 参数里带了但类型不对的情形统一报这个，免得每个工具各写一遍文案。
pub(crate) fn require_bool(input: &Value, key: &str) -> Result<bool, ToolError> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ToolError::new("INVALID_ARGS", format!("`{key}` 必须是布尔值"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_name_matches_hub_convention() {
        let m = read::ReadFile.meta();
        assert_eq!(m.full_name(), "fs.read_file");
        let m = web::WebSearch.meta();
        assert_eq!(m.full_name(), "web.search");
    }

    /// 每条注册的名字都要合法 —— hub 那边会逐条校验，非法条目会被整条拒掉。
    /// 自己的名字自己先验一遍，比等 hub 回 `rejected` 再查要快得多。
    #[test]
    fn every_tool_name_and_group_is_valid() {
        for t in all() {
            let m = t.meta();
            assert!(
                plugin_protocol::is_valid_namespace(m.namespace),
                "命名空间非法: {}",
                m.namespace
            );
            assert!(
                plugin_protocol::is_valid_local_name(m.name),
                "工具名非法: {}",
                m.name
            );
            assert!(plugin_protocol::is_valid_group(m.group), "分组非法: {}", m.group);
            assert!(!m.description.is_empty(), "{} 没有描述，模型会用错", m.full_name());
            assert_eq!(m.parameters["type"], "object", "{} 的参数必须是 object", m.full_name());
        }
    }

    /// 工具名不能重复 —— 重复的话 hub 那边是幂等覆盖，会静默少一个工具。
    #[test]
    fn tool_names_are_unique() {
        let mut names: Vec<String> = all().iter().map(|t| t.meta().full_name()).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "有重名工具");
    }

    /// **声明支持预览的工具必须真的能算出预览。**
    ///
    /// 声明了 `preview: true` 却永远返回 `None`，症状是审批卡片上永远没有预览，
    /// 而日志里看不出任何异常 —— hub 只会安静地把 `None` 当成「这工具没有预览」。
    #[tokio::test]
    async fn declared_preview_support_is_actually_implemented() {
        let dir = std::env::temp_dir().join(format!("host-tools-pv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello\nworld\n").unwrap();

        let env = Env {
            sandbox: Sandbox::new(&dir).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        let ctx = ToolCtx { session_id: "s".into(), tool_use_id: "t1".into() };

        // 每个声明了预览的工具，各喂一份能跑通的参数
        let cases: Vec<(&str, Value)> = vec![
            ("fs.write_file", serde_json::json!({"path":"a.txt","content":"bye\n"})),
            ("fs.edit_file", serde_json::json!({"path":"a.txt","old_string":"hello","new_string":"hi"})),
            ("fs.create_file", serde_json::json!({"path":"brand-new.txt"})),
            ("fs.delete_file", serde_json::json!({"path":"a.txt"})),
            ("fs.run_command", serde_json::json!({"command":"echo hi"})),
        ];

        for (name, input) in cases {
            let tool = all()
                .into_iter()
                .find(|t| t.meta().full_name() == name)
                .unwrap_or_else(|| panic!("没有 {name}"));
            assert!(tool.previews(), "{name} 应声明支持预览");
            let pv = tool
                .plan(&env, &ctx, input)
                .await
                .unwrap_or_else(|e| panic!("{name} 的 plan 不该失败: {e}"));
            let pv = pv.unwrap_or_else(|| panic!("{name} 声明了预览却算出 None"));
            assert!(!pv.summary().is_empty(), "{name} 的摘要不能为空");
            assert!(pv.html().contains("<style>"), "{name} 的 HTML 必须自包含");
        }

        // 只读工具**不能**声明预览：声明了 hub 就会在每张审批卡片上白等一次
        for t in all() {
            let n = t.meta().full_name();
            let read_only = matches!(
                n.as_str(),
                "fs.read_file" | "fs.read_many" | "fs.list_dir" | "fs.glob" | "fs.grep" | "web.search"
            );
            if read_only {
                assert!(!t.previews(), "{n} 是只读工具，不该声明预览");
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `plan` 绝对不能碰磁盘。这条用一个「预览之后文件必须原封不动」的断言来钉住。
    #[tokio::test]
    async fn planning_never_touches_the_disk() {
        let dir = std::env::temp_dir().join(format!("host-tools-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello\n").unwrap();

        let env = Env {
            sandbox: Sandbox::new(&dir).unwrap(),
            staging: Staging::default(),
            command_timeout: Duration::from_secs(30),
        };
        let ctx = ToolCtx { session_id: "s".into(), tool_use_id: "t1".into() };

        let before: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())
            })
            .collect();

        for t in all() {
            // 挨个喂一份「看起来像要写」的参数，跑 plan
            for input in [
                serde_json::json!({"path":"a.txt","content":"nope\n"}),
                serde_json::json!({"path":"a.txt","old_string":"hello","new_string":"nope"}),
                serde_json::json!({"path":"new.txt"}),
                serde_json::json!({"path":"a.txt"}),
                serde_json::json!({"command":"rm -rf ."}),
            ] {
                let _ = t.plan(&env, &ctx, input).await;
            }
        }

        let after: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())
            })
            .collect();
        assert_eq!(before, after, "plan 期间磁盘上不该有任何变化");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
