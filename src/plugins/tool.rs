//! 把外部插件的一个工具包装成本系统的 `Tool`。
//!
//! v1 的 `HttpPluginTool` 持有一个 `PluginEndpoint`（base_url + token），每次调用
//! 现发一条 HTTP。v2 的 `PluginTool` 只持有**连接表句柄**：调用的那一刻才去表里
//! 找该会话应该操作的那个实例，因此插件换实例、断线重连都不需要重新注册工具。
//!
//! 工具的**定义**（名字、描述、参数 schema）仍然是类型级的、不随实例变化 ——
//! 这是实例不进入工具命名空间这个决定的直接结果，也是 v2 没有动 `ToolDef`、
//! 没有动 LLM 工具列表、没有动角色白名单的原因。

use crate::plugins::binding::BindingTable;
use crate::plugins::manager::ConnectionTable;
use crate::plugins::protocol::{
    ApprovalMode, PluginToolDef, DEFAULT_INVOKE_TIMEOUT_MS, DEFAULT_PREVIEW_TIMEOUT_MS,
};
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;

pub struct PluginTool {
    plugin_id: String,
    /// 工具名里的命名空间前缀。缺省是 `plugin_id`，但一条连接可以声明多个
    /// （比如同时给 `fs.*` 和 `web.*`）—— 所以它是独立的一个字段。
    namespace: String,
    /// 插件侧声明的局部名（不含命名空间前缀），调用时原样作为 `invoke.tool` 回传
    remote_name: String,
    table: ConnectionTable,
    bindings: BindingTable,
    def: ToolDef,
    view_html: Option<String>,
    /// 插件在 `register` 里声明了支持 `preview`（`preview: true`）才为真。
    /// 没声明就一次 `preview` 都不发 —— 老插件因此完全无感。
    preview_supported: bool,
    timeout_ms: u64,
    approval: ApprovalMode,
}

impl PluginTool {
    pub fn new(
        plugin_id: String,
        tool: PluginToolDef,
        table: ConnectionTable,
        bindings: BindingTable,
    ) -> Self {
        // 名字前缀取声明的 namespace（缺省才回落到 plugin_id）。注意**只有名字**用
        // 它 —— 连接、会话绑定、状态快照仍然全部按 plugin_id 索引。
        let namespace = tool.namespace_or(&plugin_id).to_string();
        let full_name = format!("{}.{}", namespace, tool.name);
        let def = ToolDef {
            name: full_name,
            chinese_name: if tool.chinese_name.is_empty() {
                tool.name.clone()
            } else {
                tool.chinese_name.clone()
            },
            // 分组原样透传：它是**插件作者自己写的展示分组**，系统不翻译也不重写。
            // 空的就留空，前端的回落规则（组名空 → 用命名空间）在那边统一处理。
            group: tool.group.clone(),
            description: tool.description.clone(),
            parameters: tool.parameters.clone(),
            // 插件提供的 HTML 一律不进主文档：params_html/result_html 会被前端
            // 以 v-html 注入本应用的 origin，只有受信的内置工具才允许使用。
            // 插件的自定义展示统一走 ToolRender::View（沙箱 iframe）与 view_html()。
            params_html: String::new(),
            // 插件可以提供参数模板：它是纯文本、前端按文本插值展示（Vue 自动转义），
            // 没有注入面。这与 params_html（走 v-html，插件一律不给）不同。
            params_text: tool.params_text.clone().unwrap_or_default(),
            result_html: String::new(),
        };
        Self {
            plugin_id,
            namespace,
            remote_name: tool.name,
            table,
            bindings,
            def,
            view_html: tool.view_html,
            preview_supported: tool.preview.unwrap_or(false),
            // 超时按工具自己声明的取，缺省回落到协议默认（30s）。
            timeout_ms: tool.invoke_timeout_ms.unwrap_or(DEFAULT_INVOKE_TIMEOUT_MS),
            approval: tool.approval,
        }
    }
}

#[async_trait]
impl Tool for PluginTool {
    fn def(&self) -> &ToolDef {
        &self.def
    }

    fn view_html(&self) -> Option<&str> {
        self.view_html.as_deref()
    }

    fn plugin_origin(&self) -> Option<(&str, &str)> {
        Some((&self.namespace, &self.plugin_id))
    }

    fn approval_mode(&self) -> ApprovalMode {
        self.approval
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        self.execute_rich(input, &ToolContext::default())
            .await
            .map(|o| o.content)
    }

    async fn execute_rich(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        // 目标实例在这里才解析：工具是类型级的，同一个工具会被不同会话
        // 绑定的不同实例执行。授权判定不在这里 —— 角色白名单已经在 agent loop
        // 里按类型级名字查过了，换实例不会改变它。
        let conn = self
            .bindings
            .resolve(&ctx.session_id, &self.plugin_id, &self.table)?;
        conn.invoke(&self.remote_name, input, ctx, self.timeout_ms)
            .await
    }

    /// 预览走的是与执行**完全同一条**实例解析路径（同样要落到会话绑定的那个实例上），
    /// 差别只在拿到连接之后调哪个方法。
    ///
    /// 解析失败（插件离线 / 没有实例 / 多实例未绑定）在这里就是 `None` —— 预览拿不到
    /// 而已，不该让审批卡住。
    async fn preview(&self, input: Value, ctx: &ToolContext) -> Option<ToolOutcome> {
        if !self.preview_supported {
            return None;
        }
        let conn = self
            .bindings
            .resolve(&ctx.session_id, &self.plugin_id, &self.table)
            .ok()?;
        conn.preview(&self.remote_name, input, ctx, DEFAULT_PREVIEW_TIMEOUT_MS)
            .await
    }
}
