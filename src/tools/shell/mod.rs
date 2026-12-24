//! 本机工具：文件 / 命令 / 搜索。
//!
//! # 这些工具从哪来
//!
//! 它们原本是主系统的内置工具（`src/tools/fs/`），后来下沉到一个独立进程
//! （`clients/host-tools`，通过 WebSocket 连回来注册成 `host` 插件），现在整份
//! 搬回主系统 —— 这个项目定位是个人桌面版 agent，默认就该同一个进程里什么都
//! 能干，不该要求用户先开一个客户端才能读文件。
//!
//! **名字一个都没改**：`fs.read_file` 还是老名字，sop.yaml 的 `tools` 里存的白名单
//! 一个字都不用动。
//!
//! # 工作目录从哪来
//!
//! 没有「启动目录」了。沙箱根来自会话的实时开关（`SessionLive.workspace_root`），
//! 由 `ToolContext` 一路带下来。没设 = 工具不可用，报一句人话让用户去设。
//! 这样同一个进程能同时服务多个会话，各干各的目录。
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

pub mod diff;
pub mod sandbox;
pub mod tools;

pub use sandbox::Sandbox;
pub use tools::{Staging};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// `run_command` 的默认超时。
///
/// 原来是 25 秒（要明显小于主系统下发 `invoke` 的 30 秒）。现在内置了，没有那道
/// RPC 超时，25 秒对 `cargo build`、`pnpm install` 这类命令太容易踩线，放宽到 10 分钟。
pub const COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

/// 沙箱缓存。同一个根只 `canonicalize` 一次。
///
/// 一次 `execute_with` 里可能做几十个路径判定，每个都去 canonicalize 就是几十次
/// 系统调用 —— 而工作目录在会话生命周期内几乎不变，缓存是稳赚的。
fn cache() -> &'static Mutex<HashMap<PathBuf, Sandbox>> {
    static C: std::sync::OnceLock<Mutex<HashMap<PathBuf, Sandbox>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 把工作目录字符串变成能用的沙箱（带缓存）。
///
/// 目录不存在 / 不可读时返回一句人话 —— 这是用户能自己修的状态，不是系统故障。
pub fn sandbox_of_path(root: &str) -> Result<Sandbox, String> {
    let key = PathBuf::from(root);
    let mut guard = cache().lock().unwrap();
    if let Some(s) = guard.get(&key) {
        return Ok(s.clone());
    }
    let built = Sandbox::new(&key)
        .map_err(|e| format!("工作目录 `{root}` 不可用：{e}。请在会话里重新选择一个目录。"))?;
    guard.insert(key, built.clone());
    Ok(built)
}

/// 内置 **diff 预览**的模板（jinja2 子集：`{% for %}` / `{{ a.b }}`）。
///
/// 前端拿它渲染 `tpl.preview` 的数据，产物进沙箱 iframe —— 所以样式必须内联、
/// 不许有任何外链（CSP `default-src 'none'`）。四个写工具共用这一份。
///
/// 注意 `{{ row.cls }}`：行类型（ctx / del / ins / gap）已经是**类名**，
/// 模板里不做比较运算 —— 那套引擎只认 `{% if %}` / `{% for %}`。
pub const DIFF_PREVIEW_TPL: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
:root { color-scheme: light dark; }
body { margin:0; font:13px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        background:#fff; color:#1f2328; }
.hd { padding:8px 12px; border-bottom:1px solid #d0d7de; background:#f6f8fa;
       display:flex; gap:10px; align-items:baseline; flex-wrap:wrap; }
.path { font-weight:600; word-break:break-all; }
.add { color:#1a7f37; } .rm { color:#cf222e; }
/* width:max-content 让容器长到「最宽那行的内容宽度」，行盒随之变宽，
   否则行背景只画到可视宽度 —— 横向滚出去的部分没有底色。 */
.diff { padding:6px 0 10px; width:max-content; min-width:100%; }
.row { display:flex; white-space:pre; }
.row .ln { flex:0 0 3.2em; text-align:right; padding-right:.6em; color:#8c959f;
           user-select:none; }
.row .mk { flex:0 0 1.4em; text-align:center; color:#8c959f; user-select:none; }
.row .tx { flex:1 1 auto; padding-right:12px; }
.row.del { background:#ffebe9; } .row.del .tx { color:#82071e; }
.row.ins { background:#e6ffec; } .row.ins .tx { color:#0a3622; }
.row.del .mk { color:#cf222e; } .row.ins .mk { color:#1a7f37; }
.row.gap { background:#f6f8fa; color:#8c959f; font-style:italic; }
.row.gap .tx { padding-left:12px; }
@media (prefers-color-scheme: dark) {
  body { background:#0d1117; color:#e6edf3; }
  .hd { background:#161b22; border-color:#30363d; }
  .row.del { background:#4c1d1d; } .row.del .tx { color:#ffdcd7; }
  .row.ins { background:#12261e; } .row.ins .tx { color:#aff5b4; }
  .row.gap { background:#161b22; }
}
</style></head>
<body>
<div class="hd">
    <span class="path">{{ path }}</span>
    <span class="add">+{{ ins }}</span>
    <span class="rm">-{{ del }}</span>
</div>
<div class="diff">
{% for row in lines %}
    <div class="row {{ row.cls }}">
        <span class="ln">{{ row.ln1 }}</span>
        <span class="ln">{{ row.ln2 }}</span>
        <span class="mk">{{ row.mk }}</span>
        <span class="tx">{{ row.text }}</span>
    </div>
{% endfor %}
</div>
</body></html>"#;

/// 把全部本机工具装进注册表。由 `tools::create_registry` 调用。
pub fn register_all(registry: &crate::tools::ToolRegistry) {
    for tool in tools::all() {
        let name = tool.def().name.clone();
        if let Err(e) = registry.register(tool) {
            eprintln!("⚠️ 注册本机工具 `{name}` 失败：{e}");
        }
    }
}
