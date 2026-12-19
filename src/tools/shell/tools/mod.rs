//! 本机工具集：文件 / 命令 / 搜索。
//!
//! # 这些工具搬过来之前在哪
//!
//! 它们原本是 hub 的内置工具（`src/tools/fs/`），后来下沉到一个独立进程
//! （`clients/host-tools`），再后来整份搬回来。**名字一个都没改**：`fs.read_file`
//! 还是老名字，所以 `roles.tools` 里存的白名单一个字都不用动。
//!
//! # 工作目录从哪来
//!
//! 没有「启动目录」了。沙箱根来自会话的实时开关（`SessionLive.workspace_root`），
//! 由 `ToolContext` 一路带下来。没设 = 工具不可用，报一句人话让用户去设。
//!
//! # 写操作的两阶段
//!
//! 写文件的工具（`write_file` / `edit_file` / `create_file` / `delete_file`）
//! 都实现 `preview`：算出「假如执行会怎样」但**不落盘**。审批卡片拿它渲染 diff；
//! 用户批准后才走 `execute_with` 真正落盘。
//!
//! 连接这两段的是 [`Staging`]：`preview` 把结果按 `tool_use_id` 存进去，
//! `execute_with` 取出来用。取不到（进程重启过）就按当前磁盘状态重新推导 ——
//! 那是安全的，因为没有「之前给人看过什么」需要对齐。取到但基线变了
//! （预览期间文件被人改了）则报错，**不盲写**。

pub mod gaze;
pub mod image;
pub mod move_lines;
pub mod read;
pub mod run;
pub mod search;
pub mod split;
pub mod write;

use crate::tools::ToolContext;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 从调用上下文取出本会话的沙箱。
///
/// 14 个工具都要做这件事，所以只写一遍。它是**普通函数**，不包装任何工具：
/// 输入工作目录字符串，输出能用的沙箱；没有工作目录就返回一句人话。
pub fn sandbox_of(ctx: &ToolContext) -> Result<crate::tools::shell::Sandbox, String> {
    let root = ctx.workspace_root.as_deref().ok_or_else(|| {
        "本会话还没有设置工作目录，文件与命令工具暂时不可用。\
         请在输入框上方选择一个目录后再试。"
            .to_string()
    })?;
    crate::tools::shell::sandbox_of_path(root)
}

/// 一次「假如执行会怎样」的完整描述。
///
/// 它**只带数据**：怎么渲染是 `tpl.preview` 的事，渲染在前端做。
/// 预览不参与审批结论 —— 审批是独立一步，宿主与插件两条通道并行。
pub enum Preview {
    /// 文件变更 —— 预览数据里带逐行 diff。
    Change(Change),
    /// 非文件变更（如即将执行的命令）—— 数据就是这块 JSON 本身。
    ///
    /// 它**不进** [`Staging`]：没有「落盘」这一步要对齐，也就无所谓失效。
    Note(Note),
}

impl Preview {
    /// 预览数据（纯 JSON），交给 `tpl.preview` 渲染。
    pub fn to_json(&self) -> Value {
        match self {
            Preview::Change(c) => c.to_json(),
            Preview::Note(n) => n.data.clone(),
        }
    }
}

/// 一次文件变更。`before` / `after` 为 `None` 分别表示「原本不存在」与「将被删除」。
#[derive(Debug, Clone)]
pub struct Change {
    /// 绝对路径（已过沙箱校验）。
    pub abs: std::path::PathBuf,
    /// 相对工作目录的展示路径 —— diff 头部和日志用它，别把用户的绝对路径满世界播。
    pub display: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// 一行摘要，如 `已修改 a.txt (+3 -1)`。
    pub summary: String,
}

impl Change {
    /// 预览数据：路径、摘要、逐行 diff（行已经是渲染用的形状，模板直接遍历）。
    ///
    /// diff 的计算留在后端 —— 前端只做插值，不做 LCS。
    pub fn to_json(&self) -> Value {
        use crate::tools::shell::diff;
        let (ins, del, rows) = match (&self.before, &self.after) {
            // 新建：整份内容按「全加」铺开
            (None, Some(after)) => {
                let rows = diff::preview_whole_rows(after, true);
                let ins = rows.len();
                (ins, 0, rows)
            }
            // 删除：整份内容按「全减」铺开
            (Some(before), None) => {
                let rows = diff::preview_whole_rows(before, false);
                let del = rows.len();
                (0, del, rows)
            }
            (Some(before), Some(after)) => {
                let l = diff::lines(before, after);
                let (ins, del) = diff::stat(&l);
                (ins, del, diff::preview_rows(&l))
            }
            // 两侧都没有：没有内容可看（比如 create_file 建了个空文件）
            (None, None) => (
                0,
                0,
                vec![diff::PreviewRow {
                    cls: "gap",
                    ln1: String::new(),
                    ln2: String::new(),
                    mk: "",
                    text: "将创建一个空文件（内容不变，无 diff 可显示）".to_string(),
                }],
            ),
        };
        serde_json::json!({
            "kind": "change",
            "path": self.display,
            "summary": self.summary,
            "ins": ins,
            "del": del,
            "lines": rows,
        })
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

/// 不涉及文件变更的预览：只有摘要 + 这块 JSON 数据（模板自己决定怎么画）。
#[derive(Debug, Clone)]
pub struct Note {
    pub summary: String,
    pub data: Value,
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
            // 没有 id 就没法在 execute 时对上 —— 存进去只会白白占内存
            return;
        }
        self.inner
            .lock()
            .unwrap()
            .insert(tool_use_id.to_string(), change);
    }

    pub fn take(&self, tool_use_id: &str) -> Option<Change> {
        if tool_use_id.is_empty() {
            return None;
        }
        self.inner.lock().unwrap().remove(tool_use_id)
    }
}

/// 全部工具，顺序即注册顺序（也是面板里的默认顺序）。
pub fn all() -> Vec<Arc<dyn crate::tools::Tool>> {
    vec![
        Arc::new(read::ReadFile),
        Arc::new(gaze::ReadFileFocus),
        Arc::new(gaze::ReadFileGlance),
        Arc::new(read::ReadMany),
        Arc::new(image::ReadImage),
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
    ]
}

// ── 给写工具用的共用小件 ──────────────────────────────────────────────────

/// 读一个文件；不存在时返回 `None`（而不是错误）。
///
/// 「不存在」在很多地方是**正常输入**而不是失败：`write_file` 新建文件、
/// `create_file` 要求它不存在、diff 要区分「新建」和「修改」。把它们塞进
/// `Result` 的错误分支会让每个调用点都要去分辨「是 IO 错了还是文件不在」。
pub(crate) fn read_optional(path: &std::path::Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取 {} 失败: {e}", path.display())),
    }
}

/// `+N -M` 形式的一行统计，给摘要用。
pub(crate) fn delta(before: &str, after: &str) -> String {
    let (ins, del) =
        crate::tools::shell::diff::stat(&crate::tools::shell::diff::lines(before, after));
    format!("+{ins} -{del}")
}

pub(crate) fn require_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key]
        .as_str()
        .ok_or_else(|| format!("缺少 `{key}` 参数，或它不是字符串"))
}

/// 参数里带了但类型不对的情形统一报这个，免得每个工具各写一遍文案。
pub(crate) fn require_bool(input: &Value, key: &str) -> Result<bool, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}` 必须是布尔值")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolContext;
    use std::path::PathBuf;

    /// 造一个临时工作目录 + 指向它的 ctx。目录不删：清理失败会让本来过的测试变红。
    fn ctx(tag: &str) -> (ToolContext, PathBuf) {
        let d = std::env::temp_dir().join(format!("shell-all-{}-{}", tag, std::process::id()));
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

    /// 每条注册的名字都要合法 —— 注册表会逐条校验，非法条目会被整条拒掉。
    /// 自己的名字自己先验一遍，比等注册失败再查快得多。
    #[test]
    fn every_tool_name_and_group_is_valid() {
        for t in all() {
            let d = t.def();
            let (ns, local) = d
                .name
                .split_once('.')
                .unwrap_or_else(|| panic!("{} 缺少命名空间", d.name));
            assert!(
                plugin_protocol::is_valid_namespace(ns),
                "命名空间非法: {ns}"
            );
            assert!(
                plugin_protocol::is_valid_local_name(local),
                "工具名非法: {local}"
            );
            assert!(
                plugin_protocol::is_valid_group(&d.group),
                "分组非法: {}",
                d.group
            );
            assert!(!d.description.is_empty(), "{} 没有描述，模型会用错", d.name);
            assert_eq!(
                d.parameters["type"], "object",
                "{} 的参数必须是 object",
                d.name
            );
            // 前端靠它渲染工具卡收起时的那行字
            assert!(
                d.tpl.args_label.as_deref().is_some_and(|s| !s.is_empty()),
                "{} 缺 tpl.args_label",
                d.name
            );
        }
    }

    /// 名字不能重复 —— 注册表对重名是幂等覆盖，会静默少一个工具。
    #[test]
    fn tool_names_are_unique() {
        let mut names: Vec<String> = all().iter().map(|t| t.def().name.clone()).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "有重名工具");
    }

    /// **声明了预览的工具必须真的能算出预览。**
    ///
    /// 声明了却永远返回 `None`，症状是审批卡片上永远没有预览、日志里看不出异常
    /// —— 只能靠这条测试钉住。
    #[tokio::test]
    async fn declared_preview_support_is_actually_implemented() {
        let (c, d) = ctx("preview");
        std::fs::write(d.join("a.txt"), "hello\nworld\n").unwrap();

        let cases: Vec<(&str, Value)> = vec![
            (
                "fs.write_file",
                serde_json::json!({"path":"a.txt","content":"bye\n"}),
            ),
            (
                "fs.edit_file",
                serde_json::json!({"path":"a.txt","old_string":"hello","new_string":"hi"}),
            ),
            (
                "fs.create_file",
                serde_json::json!({"path":"brand-new.txt"}),
            ),
            ("fs.delete_file", serde_json::json!({"path":"a.txt"})),
            ("fs.run_command", serde_json::json!({"command":"echo hi"})),
            ("fs.split_file", serde_json::json!({"path":"a.txt"})),
            (
                "fs.move_lines",
                serde_json::json!({"from":"a.txt","to":"a.txt","start_line":1,"end_line":1,"insert_after":0}),
            ),
        ];

        for (name, input) in cases {
            let tool = all()
                .into_iter()
                .find(|t| t.def().name == name)
                .unwrap_or_else(|| panic!("没有 {name}"));
            let pv = tool
                .preview(input.clone(), &c)
                .await
                .unwrap_or_else(|| panic!("{name} 声明了预览却算出 None"));
            assert!(pv.is_object(), "{name} 的预览数据必须是 JSON 对象: {pv}");
            assert!(
                pv["summary"].as_str().is_some_and(|s| !s.is_empty()),
                "{name} 的摘要不能为空: {pv}"
            );
            // 预览只给数据，不给 HTML —— 渲染是模板（tpl.preview）的事
            assert!(
                pv.get("html").is_none() && pv.get("render").is_none(),
                "{name} 的预览不该自带 HTML / render: {pv}"
            );
            // 声明了预览就必须有对应的模板，否则前端只能退化成 JSON 展示
            assert!(
                tool.def().tpl.preview.is_some(),
                "{name} 声明了预览却缺 tpl.preview"
            );
        }
    }

    /// 只读工具**不能**给预览：给了的话审批卡片会白等一次。
    #[tokio::test]
    async fn read_only_tools_have_no_preview() {
        let (c, d) = ctx("readonly");
        std::fs::write(d.join("a.txt"), "x\n").unwrap();
        for name in [
            "fs.read_file",
            "fs.read_many",
            "fs.list_dir",
            "fs.glob",
            "fs.grep",
            "fs.read_file_focus",
            "fs.read_file_glance",
        ] {
            let tool = all()
                .into_iter()
                .find(|t| t.def().name == name)
                .unwrap_or_else(|| panic!("没有 {name}"));
            let input = match name {
                "fs.read_many" => serde_json::json!({"paths":["a.txt"]}),
                "fs.glob" => serde_json::json!({"pattern":"*"}),
                "fs.grep" => serde_json::json!({"directory":".","pattern":"x"}),
                "fs.list_dir" => serde_json::json!({"path":"."}),
                _ => serde_json::json!({"path":"a.txt"}),
            };
            assert!(
                tool.preview(input, &c).await.is_none(),
                "{name} 是只读工具，不该有预览"
            );
        }
    }

    /// `preview` 绝对不能碰磁盘。这条用「预览一圈之后目录内容必须原封不动」钉住。
    #[tokio::test]
    async fn previewing_never_touches_the_disk() {
        let (c, d) = ctx("pure");
        std::fs::write(d.join("a.txt"), "hello\n").unwrap();

        let snapshot = |dir: &std::path::Path| -> Vec<(String, Vec<u8>)> {
            let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| {
                    let e = e.unwrap();
                    let name = e.file_name().to_string_lossy().into_owned();
                    let body = std::fs::read(e.path()).unwrap_or_default();
                    (name, body)
                })
                .collect();
            v.sort();
            v
        };
        let before = snapshot(&d);

        // 挨个喂一份「看起来像要写」的参数，把每个工具的 preview 都跑一遍
        for t in all() {
            for input in [
                serde_json::json!({"path":"a.txt","content":"nope\n"}),
                serde_json::json!({"path":"a.txt","old_string":"hello","new_string":"nope"}),
                serde_json::json!({"path":"new.txt"}),
                serde_json::json!({"path":"a.txt"}),
                serde_json::json!({"command":"rm -rf ."}),
                serde_json::json!({"from":"a.txt","to":"a.txt","start_line":1,"end_line":1,"insert_after":0}),
            ] {
                let _ = t.preview(input, &c).await;
            }
        }

        assert_eq!(before, snapshot(&d), "preview 期间磁盘上不该有任何变化");
    }

    /// 没设工作目录时，**所有**工具都要明确报「不可用」，
    /// 而不是退回到进程当前目录去读写 —— 那会动到不该动的文件。
    ///
    /// 参数给一份「过得了 schema 校验」的，否则会先撞上参数校验错误，
    /// 测到的就不是工作目录这件事了。
    #[tokio::test]
    async fn no_workspace_makes_every_tool_unavailable() {
        let c = ToolContext {
            session_id: "s".into(),
            tool_use_id: "t1".into(),
            workspace_root: None,
            staging: Default::default(),
            ..Default::default()
        };
        for t in all() {
            let input = match t.def().name.as_str() {
                "fs.read_many" => serde_json::json!({"paths": ["a.txt"]}),
                "fs.glob" => serde_json::json!({"pattern": "*"}),
                "fs.grep" => serde_json::json!({"directory": ".", "pattern": "x"}),
                "fs.split_file" | "fs.move_lines" => {
                    serde_json::json!({"path": "a.txt", "from": "a.txt", "to": "b.txt"})
                }
                "fs.run_command" => serde_json::json!({"command": "echo hi"}),
                _ => serde_json::json!({"path": "a.txt", "content": "x"}),
            };
            let err = t.execute_with(input, &c).await.unwrap_err();
            assert!(
                err.contains("工作目录"),
                "{} 在没设工作目录时应当明确报不可用: {err}",
                t.def().name
            );
        }
    }

    /// 每个工具直接调 `execute` 都得报错。它拿不到会话，也就没有工作目录，
    /// 悄悄成功的话（比如用进程 cwd）就是读错目录的 bug。
    #[tokio::test]
    async fn plain_execute_always_refuses() {
        for t in all() {
            assert!(
                t.execute(serde_json::json!({})).await.is_err(),
                "{} 不该能在没有会话的情况下直接执行",
                t.def().name
            );
        }
    }
}
