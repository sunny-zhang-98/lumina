
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::plugins::protocol::ApprovalMode;

pub mod exp;
pub mod default;
pub mod lua;
pub mod luatool;
pub mod meta;
pub mod policy;
pub mod sopctx;

// ── 工具名称转换 ──────────────────────────────────────────────────────────
// Anthropic API 要求工具名用下划线（fs_read_file），内部使用点号（fs.read_file）

/// 内部名称 "fs.read_file" → API 名称 "fs_read_file"
///
/// 该转换在 `register` 的命名约束保证下是单射的：命名空间不允许含 `_`，
/// 因此 API 名里第一个 `_` 必然是点号的位置，可以唯一还原。
///
/// `pub(crate)` 是为了让 `/api/tools` 能把这个映射直接告诉前端 —— 前端拿到的
/// 是历史消息里存的 API 名，要显示成内部名就得有这个映射。让后端给出权威值，
/// 好过前端复刻这条命名规则（规则一变前端会静默出错），也好过反向还原
/// （`gitlab.create_issue` → `gitlab_create_issue`，把 `_` 换回 `.` 会拼错）。
pub(crate) fn to_api_name(internal: &str) -> String {
    internal.replace('.', "_")
}

// 三条命名约束住在协议 crate 里（`crates/plugin-protocol/src/names.rs`），
// 因为**客户端也要用同一份**：插件作者照着它写工具名，客户端照着它做本地校验，
// 两边不一致会出现「客户端以为注册成功了、hub 回一个 rejected」这种最难查的错。
//
// 这里再导出，让 `crate::tools::is_valid_namespace` 这些既有路径继续成立。
pub use plugin_protocol::{is_valid_local_name, is_valid_namespace};

/// 校验内部名 `"<ns>.<name>"`。保证 `to_api_name` 单射是这里存在的全部理由。
fn validate_tool_name(name: &str) -> Result<(), RegisterError> {
    let (ns, local) = name.split_once('.').ok_or_else(|| {
        RegisterError::InvalidName(format!("`{name}` 缺少命名空间，应形如 `ns.tool_name`"))
    })?;
    if local.contains('.') {
        return Err(RegisterError::InvalidName(format!(
            "`{name}` 含多余的点号，只能有一个命名空间分隔符"
        )));
    }
    if !is_valid_namespace(ns) {
        return Err(RegisterError::InvalidName(format!(
            "`{name}` 的命名空间 `{ns}` 非法：只能是 ^[a-z0-9][a-z0-9-]*$（不允许下划线或点号）"
        )));
    }
    if !is_valid_local_name(local) {
        return Err(RegisterError::InvalidName(format!(
            "`{name}` 的工具名 `{local}` 非法：只能是 ^[a-zA-Z0-9_-]+$（不允许点号）"
        )));
    }
    Ok(())
}

// ── 渲染描述符 ────────────────────────────────────────────────────────────
// 贯穿 DB → SSE → 前端的工具渲染协议。前端按 `kind` 分发到不同的渲染器。

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ToolRender {
    /// 插件自定义视图。`html` 来自外部、不可信，前端必须塞进沙箱 iframe 渲染。
    #[serde(rename = "view")]
    View {
        html: String,
        /// 注入给 HTML 的数据，插件自己决定怎么用
        #[serde(default)]
        data: Value,
        /// 期望高度（px），未提供时由 iframe 内部通过 postMessage 上报
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
    },
}

/// 工具执行的完整产物：给 LLM 看的文本 + 给前端看的渲染描述符。
#[derive(Debug, Clone)]
pub struct ToolOutcome {
    /// 回给 LLM 的文本（tool_result 的 content）
    pub content: String,
    /// 可选的富渲染描述符，挂在 DB/SSE 的 tool_result block 上
    pub render: Option<ToolRender>,
    /// 真正干活的工具名。**只有元工具会填**，普通工具恒为 `None`。
    ///
    /// 为什么需要：`tool.invoke` 的卡片名字永远是 `tool.invoke`，前端拿它去查
    /// 参数模板 / 插件自定义视图必然查不到。填上内层工具名，前端就能按内层
    /// 工具的样子渲染那张卡 —— 否则用户只看到一张「执行工具」卡里的一坨文字。
    pub display_name: Option<String>,
}

/// 调用上下文。让工具知道自己在哪个会话、哪次调用里执行，
/// 外部插件会把它透传给插件进程。
#[derive(Debug, Clone, Default)]
pub struct ToolContext {
    pub session_id: String,
    pub tool_use_id: String,
}

impl ToolOutcome {
    /// 纯文本结果，无富渲染
    pub fn text(content: impl Into<String>) -> Self {
        Self { content: content.into(), render: None, display_name: None }
    }
}

// ── 元工具的执行者 ────────────────────────────────────────────────────────

/// 「请帮我执行一个工具」的能力，由 agent loop 注入给元工具（`tool.invoke`）。
///
/// 为什么必须有这个东西：`Tool::execute(&self, input)` 只拿到模型给的参数，
/// 拿不到 db、白名单、策略链、审批通道。元工具想调别的工具，如果自己
/// `registry.get(name).execute(input)`，被调的工具有没有审批、有没有过策略
/// 就全凭调用方自觉 —— 那等于开了一个绕过审批的后门。
///
/// 所以把「执行」反过来注入：实现方就是 `resolve_tool_uses` 本身，元工具只要
/// 把目标工具和参数交给它，白名单 / 策略 / 审批 / 落库一样不少。
#[async_trait]
pub trait ToolRunner: Send + Sync {
    /// 列出现在可用的工具：内部名 + 中文名 + 一句话说明。
    ///
    /// 给 `tool.list` 用。返回 `(内部名, 中文名, 描述)` 三元组，不带参数 schema
    /// —— schema 走 `detail`，省上下文。
    async fn list(&self) -> Vec<(String, String, String)>;

    /// 当前授权表：工具名 → 是否免审。**key 集合即白名单**。
    /// 默认空表：没实现的实现方，`tool.list` 就退化成全部标 false。
    fn whitelist(&self) -> std::collections::HashMap<String, bool> {
        std::collections::HashMap::new()
    }

    /// 查一个工具的完整定义（含参数 schema）。不存在返回 `None`。
    async fn detail(&self, name: &str) -> Option<Value>;

    /// 按内部名执行一个工具，走完整的路径 B（工作模式放行策略）。
    ///
    /// 返回**内层工具自己的产物**而不是一段字符串：它可能带着富渲染描述符
    /// （插件自定义视图 / 结果模板），压成字符串就丢了，前端只剩一坨文字。
    /// 失败（未授权 / 拒绝 / 执行出错）仍走 `Err`。
    async fn invoke(&self, name: &str, params: Value) -> Result<ToolOutcome, String>;
}

#[derive(Debug, Clone)]
pub struct ToolDef {
    /// 内部层级名称，如 "fs.read_file"
    pub name: String,
    /// 中文显示名称，如 "读取文件"
    pub chinese_name: String,
    /// **仅供面板分组**，形如 `"文件.读取"`。空字符串 = 未声明。
    ///
    /// 它**不参与身份**：不进 `to_api_name`、不进 `api_to_internal`、不进发给 LLM
    /// 的请求、也不影响 `roles.tools` 里存的那个名字。所以重新分组永远不等于改名。
    /// 面板取第一段作标题（见 `is_valid_group`）。
    pub group: String,
    /// 发给 LLM 的工具描述（Anthropic tool description）
    pub description: String,
    /// 工具参数的 JSON Schema
    pub parameters: Value,
    /// 前端渲染工具调用参数的 HTML 模板
    pub params_html: String,
    /// 前端渲染工具调用参数的**单行纯文本**模板，插值语法与 `params_html` 相同。
    ///
    /// 用在消息历史里工具卡**收起**时：一行灰色小字，让人不展开也知道这次干了什么。
    /// 与 `params_html` 的分工是「一句话 vs 完整参数」—— 因此它是纯文本，前端用
    /// 文本插值展示（Vue 自动转义），不走 `v-html`。空串 = 未声明，前端只显示工具名。
    pub params_text: String,
    /// 前端渲染工具结果的 HTML 模板（未提供 ToolRender 时的默认渲染）
    pub result_html: String,
}

// ── Tool trait ────────────────────────────────────────────────────────────────

/// 所有工具必须实现此 trait：提供定义 + 执行逻辑
#[async_trait]
pub trait Tool: Send + Sync {
    fn def(&self) -> &ToolDef;

    /// 执行工具，只返回回给 LLM 的文本
    async fn execute(&self, input: Value) -> Result<String, String>;

    /// 执行工具并返回富渲染描述符。默认实现退化为 `execute`，即无富渲染。
    /// 只有需要自定义前端视图的工具（如外部插件）才需要覆写。
    async fn execute_rich(&self, input: Value, _ctx: &ToolContext) -> Result<ToolOutcome, String> {
        self.execute(input).await.map(ToolOutcome::text)
    }

    /// 带执行者的执行。**只有元工具需要覆写**。
    ///
    /// 默认实现完全不碰 `runner`，直接退回 `execute_rich` —— 于是除了
    /// `tool.invoke` 之外的所有工具，行为和给 `execute_with` 之前一模一样。
    ///
    /// 覆写者不该自己 `registry.get(..).execute(..)`：那样被调的工具有没有
    /// 过审批、有没有过放行策略，就取决于调用者自觉。请把目标交给 `runner`。
    async fn execute_with(
        &self,
        input: Value,
        ctx: &ToolContext,
        _runner: &(dyn ToolRunner),
    ) -> Result<ToolOutcome, String> {
        self.execute_rich(input, ctx).await
    }

    /// 工具**参数**的沙箱视图 HTML 模板，供前端在调用卡片里渲染。
    ///
    /// 返回值会被前端塞进沙箱 iframe，因此可以放心来自外部（如插件）。
    /// 内置工具返回 `None`，走 `params_html` 模板或通用 JSON 展示。
    fn view_html(&self) -> Option<&str> {
        None
    }

    /// 问工具「假如执行会怎样」，但**不执行**。默认无预览。
    ///
    /// 只在工具需要人工审批（角色里 `auto_run: false`）时被调用，用来在确认卡片上
    /// 渲染效果 —— 文件编辑的 diff 是它的第一个实例。
    ///
    /// 契约（与 `view_html` 的「默认无」同构，但更严）：
    /// - **必须无副作用。** 用户可能最终拒绝；系统也可能调用完预览后再也不调 `execute`。
    /// - **调用方永远容忍失败。** 返回 `None` 就是「没有预览」，卡片退回显示原始参数，
    ///   审批完全不受影响 —— 所以这里不该有「失败」这个概念，也别让预览成为新的故障点。
    /// - 因此返回 `Option` 而非 `Result`：没有可 `?` 的失败路径，就没有「顺手把预览的
    ///   失败升级成执行的失败」的机会。
    async fn preview(&self, _input: Value, _ctx: &ToolContext) -> Option<ToolOutcome> {
        None
    }

    /// 审批权归谁：宿主弹卡片，还是把审批整个交给工具自己（在 `execute` 内部完成）。
    ///
    /// 与 `preview` 的关系：`Plugin` 模式不调用 `preview` —— 展示由工具自己做。
    /// 策略链仍然先行，`Deny` 不会走到这里。
    fn approval_mode(&self) -> ApprovalMode {
        ApprovalMode::Host
    }

    /// 本工具来自谁：`(namespace, plugin_id)`。内置工具返回 `None`。
    /// 两个值必须分开报，因为**它们不再是同一个东西**：一条连接可以同时拥有
    /// `fs.*` 和 `web.*`（一个本地环境客户端），而「谁在提供服务」始终只有那一个
    /// `plugin_id` —— 断线摘工具、会话绑定实例、状态快照，全都按 `plugin_id` 走。
    ///
    /// 注册表拿这个建「命名空间 → 提供者」的归属表，因此摘除可以按提供者做，
    /// 而不是按名字前缀猜。
    fn plugin_origin(&self) -> Option<(&str, &str)> {
        None
    }

    /// 若这是一个 Lua 组合工具，返回它自己。
    ///
    /// 给 `luatool::sync_spec` 用：它得知道「registry 里哪些 `lua.*` 属于
    /// 这份 SOP」，才能在脚本被删 / 改名后把陈旧的注册摘掉。用 downcast 而不是
    /// 在注册表里另存一张归属表 —— 工具本来就该能说出自己是谁。
    fn as_lua(&self) -> Option<&crate::tools::luatool::tool::LuaTool> {
        None
    }
}

// ── 注册错误 ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum RegisterError {
    /// 内部名不满足命名约束
    InvalidName(String),
    /// 两个不同的内部名会映射到同一个 API 名，导致反向查表互相覆盖
    ApiNameConflict {
        api_name: String,
        existing: String,
        incoming: String,
    },
    /// 两个**不同的**提供者想要同一个命名空间。
    ///
    /// 只在跨提供者时才是错 —— 同一个 `plugin_id` 重新报备自己的命名空间是正常的
    /// （重连即重新注册）。但两个提供者抢 `fs` 会让「`fs.*` 归谁」变得无解，
    /// 而摘除必须知道归谁。
    NamespaceConflict {
        namespace: String,
        existing: String,
        incoming: String,
    },
}

impl std::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegisterError::InvalidName(msg) => write!(f, "工具名非法：{msg}"),
            RegisterError::ApiNameConflict { api_name, existing, incoming } => write!(
                f,
                "API 名冲突：`{existing}` 与 `{incoming}` 都会映射到 `{api_name}`"
            ),
            RegisterError::NamespaceConflict { namespace, existing, incoming } => write!(
                f,
                "命名空间冲突：`{namespace}` 已被 `{existing}` 占用，`{incoming}` 不能再用"
            ),
        }
    }
}

// ── 工具注册表 ────────────────────────────────────────────────────────────

struct RegistryInner {
    /// 内部名称 → 工具实例
    tools: HashMap<String, Arc<dyn Tool>>,
    /// 反向映射：API 名称（"fs_read_file"）→ 内部名称（"fs.read_file"）
    api_to_internal: HashMap<String, String>,
    /// 命名空间 → 提供它的 `plugin_id`。内置工具不入表。
    ///
    /// 存在的理由：**工具名里的点和提供者不再是同一个东西**。一条连接可以同时
    /// 提供 `fs.*` 和 `web.*`，于是「`fs.read_file` 归谁」没法再从名字里读出来
    /// —— 只能记。摘除、以及判定「这个工具是不是插件提供的」，都要问它。
    namespace_owners: HashMap<String, String>,
}

/// 工具注册表。内部持锁，因此可以在运行期（插件注册时）增删工具，
/// 而 `AppState` 里存的仍然是值类型、各处仍以 `&ToolRegistry` 借用。
///
/// **锁的纪律**：所有查询方法都在函数内部取锁、克隆出 `Arc<dyn Tool>`、随即释放锁。
/// 绝不让 `RwLock` 守卫跨越 `.await`，否则会死锁或无法编译。
#[derive(Clone)]
pub struct ToolRegistry {
    inner: Arc<RwLock<RegistryInner>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(RegistryInner {
                tools: HashMap::new(),
                api_to_internal: HashMap::new(),
                namespace_owners: HashMap::new(),
            })),
        }
    }

    /// 注册工具：校验命名并建立 内部名→实例 与 API名→内部名 的映射。
    /// 同名重复注册为幂等覆盖（插件重新报备的场景）。
    pub fn register(&self, tool: Arc<dyn Tool>) -> Result<(), RegisterError> {
        let name = tool.def().name.clone();
        validate_tool_name(&name)?;
        let api_name = to_api_name(&name);

        let mut inner = self.inner.write().unwrap();

        // 先登记命名空间归属。这一步**必须在插入工具之前**：归属冲突就不该留下
        // 半个已注册的工具。
        if let Some((namespace, plugin_id)) = tool.plugin_origin() {
            match inner.namespace_owners.get(namespace) {
                // 同一个提供者重新报备自己的命名空间 = 重连后的重新注册，放行
                Some(owner) if owner == plugin_id => {}
                Some(owner) => {
                    return Err(RegisterError::NamespaceConflict {
                        namespace: namespace.to_string(),
                        existing: owner.clone(),
                        incoming: plugin_id.to_string(),
                    })
                }
                None => {
                    inner
                        .namespace_owners
                        .insert(namespace.to_string(), plugin_id.to_string());
                }
            }
        }

        if let Some(existing) = inner.api_to_internal.get(&api_name) {
            if existing != &name {
                return Err(RegisterError::ApiNameConflict {
                    api_name,
                    existing: existing.clone(),
                    incoming: name,
                });
            }
        }
        inner.api_to_internal.insert(api_name, name.clone());
        inner.tools.insert(name, tool);
        Ok(())
    }

    /// 移除单个工具（内部名）。返回是否删到。
    ///
    /// 只摘这一个：同命名空间的其他工具原样留下。命名空间若还有人在用，
    /// `namespace_owners` 也保留 —— 否则插件的其他工具会被误判成「无主」。
    pub fn unregister(&self, name: &str) -> bool {
        let mut inner = self.inner.write().unwrap();
        if inner.tools.remove(name).is_none() {
            return false;
        }
        inner.api_to_internal.remove(&to_api_name(name));
        let namespace = name.split('.').next();
        let still_used = namespace
            .map(|ns| {
                let prefix = format!("{ns}.");
                inner.tools.keys().any(|k| k.starts_with(&prefix))
            })
            .unwrap_or(false);
        if !still_used {
            if let Some(ns) = namespace {
                inner.namespace_owners.remove(ns);
            }
        }
        true
    }

    /// 移除某个命名空间下的全部工具。返回移除数量。
    ///
    /// 名字里带点不代表归谁 —— 想按提供者摘工具请用 [`unregister_plugin`]。
    /// 这个方法只适合「我明确知道要拿掉哪个命名空间」的场合。
    ///
    /// [`unregister_plugin`]: Self::unregister_plugin
    pub fn unregister_namespace(&self, ns: &str) -> usize {
        let prefix = format!("{ns}.");
        let mut inner = self.inner.write().unwrap();
        let names: Vec<String> = inner
            .tools
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        for name in &names {
            inner.tools.remove(name);
            inner.api_to_internal.remove(&to_api_name(name));
        }
        // 命名空间没人用了就把归属也忘掉，否则提供者走了又回来会被自己挡住
        let still_used = inner
            .tools
            .keys()
            .any(|k| k.starts_with(&prefix));
        if !still_used {
            inner.namespace_owners.remove(ns);
        }
        names.len()
    }

    /// 移除**某个插件**拥有的全部工具（插件下线）。返回移除数量。
    ///
    /// 这是下线该走的入口。按名字前缀摘是错的：`plugin_id` 为 `host` 的连接
    /// 拥有的是 `fs.*` 和 `web.*`，`host.` 这个前缀**匹配不到任何东西** ——
    /// 断线时工具会留在注册表里，模型继续看到一个已经没人能执行的工具。
    pub fn unregister_plugin(&self, plugin_id: &str) -> usize {
        let namespaces: Vec<String> = {
            let inner = self.inner.read().unwrap();
            inner
                .namespace_owners
                .iter()
                .filter(|(_, owner)| owner.as_str() == plugin_id)
                .map(|(ns, _)| ns.clone())
                .collect()
        };
        namespaces
            .iter()
            .map(|ns| self.unregister_namespace(ns))
            .sum()
    }

    /// 提供某个工具（内部名）的 `plugin_id`；内置工具返回 `None`。
    ///
    /// 以前这是个静态规则 ——「工具名里第一个点之前就是插件」。多命名空间之后
    /// 那条规则不成立了，只能查表。
    pub fn plugin_id_of(&self, name: &str) -> Option<String> {
        let namespace = name.split('.').next()?;
        self.inner
            .read()
            .unwrap()
            .namespace_owners
            .get(namespace)
            .cloned()
    }

    /// 通过内部名称查找工具，如 "fs.read_file"
    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.inner.read().unwrap().tools.get(name).cloned()
    }

    /// 通过 API 名称查找工具（LLM 返回的是下划线格式，如 "fs_read_file"）
    pub fn lookup_by_api_name(&self, api_name: &str) -> Option<Arc<dyn Tool>> {
        let inner = self.inner.read().unwrap();
        let internal = inner.api_to_internal.get(api_name)?;
        inner.tools.get(internal).cloned()
    }

    /// 返回所有已注册工具的内部名称列表（排序，保证前端展示顺序稳定）
    pub fn all_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.inner.read().unwrap().tools.keys().cloned().collect();
        names.sort();
        names
    }

    /// 当前已注册的工具总数
    pub fn len(&self) -> usize {
        self.inner.read().unwrap().tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 在锁内取出全部工具句柄，供序列化时在锁外遍历
    fn snapshot(&self) -> Vec<Arc<dyn Tool>> {
        self.inner.read().unwrap().tools.values().cloned().collect()
    }

    /// 将所有工具序列化为 Anthropic API 格式（名称转为下划线格式）
    pub fn to_anthropic_tools(&self) -> Vec<Value> {
        self.snapshot()
            .iter()
            .map(|t| {
                let def = t.def();
                serde_json::json!({
                    "name": to_api_name(&def.name),
                    "description": def.description,
                    "input_schema": def.parameters,
                })
            })
            .collect()
    }

    /// 仅序列化角色配置中的工具（通过 tool_auto_run 的 key 集合过滤）
    pub fn to_anthropic_tools_filtered(&self, tool_auto_run: &HashMap<String, bool>) -> Vec<Value> {
        self.snapshot()
            .iter()
            .filter(|t| tool_auto_run.contains_key(&t.def().name))
            .map(|t| {
                let def = t.def();
                serde_json::json!({
                    "name": to_api_name(&def.name),
                    "description": def.description,
                    "input_schema": def.parameters,
                })
            })
            .collect()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ── 注册表工厂 ────────────────────────────────────────────────────────────

/// 创建一个**空的**注册表。
///
/// 它曾经在这里注册 `fs.*` / `web.*` 这些内置工具，现在没有了 —— 那些工具
/// 全部下沉到了客户端（`clients/host-tools`），由它作为 `host` 插件注册进来。
///
/// 保留这个函数而不是删掉：调用点（`main.rs`）拿到的仍然是一个可用的注册表，
/// 只是启动时是空的，工具随客户端上线而出现。将来面向角色、聊天记录等内容
/// 的**内部**工具会注册在这里 —— 那些工具作用于主系统自己的数据，不该下发到
/// 客户端，所以这个入口还有用。
/// 创建一个注册表，并把经验系统内置工具装进去。
///
/// 它曾经在这里注册 `fs.*` / `web.*` 这些内置工具，现在没有了 —— 那些工具
/// 全部下沉到了客户端（`clients/host-tools`），由它作为 `host` 插件注册进来。
///
/// 但**面向主系统自身数据**的内部工具仍注册在这里 —— 经验系统就是第一个：
/// 它的表存在主系统的 PG 里，不该下发到客户端，所以是内置工具。
/// 需要 `sea_db` 正是因为这些工具要读写主系统自己的库（经验系统已全走 SeaORM）。
pub fn create_registry(
    sea_db: &sea_orm::DatabaseConnection,
    sops: &crate::sop::SopRegistry,
) -> ToolRegistry {
    let registry = ToolRegistry::new();
    exp::register_all(&registry, sea_db);
    default::register_all(&registry, sea_db);
    meta::register_all(&registry, sea_db);
    policy::register_all(&registry, sea_db, sops);
    // 组合工具管理工具 + SOP 里已有的 scripts
    luatool::register_all(&registry, sops, sea_db);
    luatool::register_all_scripts(&registry, sops);
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str) -> ToolDef {
        ToolDef {
            name: name.into(),
            chinese_name: name.into(),
            group: String::new(),
            description: String::new(),
            parameters: serde_json::json!({"type": "object"}),
            params_html: String::new(),
            params_text: String::new(),
            result_html: String::new(),
        }
    }

    struct Stub(ToolDef);

    #[async_trait]
    impl Tool for Stub {
        fn def(&self) -> &ToolDef {
            &self.0
        }
        async fn execute(&self, _input: Value) -> Result<String, String> {
            Ok(String::new())
        }
    }

    fn reg(r: &ToolRegistry, name: &str) -> Result<(), RegisterError> {
        r.register(Arc::new(Stub(def(name))))
    }

    /// 声明了归属的桩：`(namespace, plugin_id)` 是两个**不同**的键，
    /// 多命名空间的场景（一条连接同时提供 `fs.*` 和 `web.*`）全靠它模拟。
    struct OwnedStub {
        def: ToolDef,
        namespace: String,
        plugin_id: String,
    }

    #[async_trait]
    impl Tool for OwnedStub {
        fn def(&self) -> &ToolDef {
            &self.def
        }
        async fn execute(&self, _input: Value) -> Result<String, String> {
            Ok(String::new())
        }
        fn plugin_origin(&self) -> Option<(&str, &str)> {
            Some((&self.namespace, &self.plugin_id))
        }
    }

    /// 注册一个「名字 `ns.local`、归 `plugin_id` 所有」的工具
    fn reg_owned(
        r: &ToolRegistry,
        ns: &str,
        local: &str,
        plugin_id: &str,
    ) -> Result<(), RegisterError> {
        r.register(Arc::new(OwnedStub {
            def: def(&format!("{ns}.{local}")),
            namespace: ns.to_string(),
            plugin_id: plugin_id.to_string(),
        }))
    }

    #[test]
    fn rejects_malformed_names() {
        let r = ToolRegistry::new();
        assert!(matches!(reg(&r, "nodot"), Err(RegisterError::InvalidName(_))));
        assert!(matches!(reg(&r, "a.b.c"), Err(RegisterError::InvalidName(_))));
        // 命名空间含下划线 → 会让 API 名单射性失效
        assert!(matches!(reg(&r, "a_b.c"), Err(RegisterError::InvalidName(_))));
        // 命名空间含大写
        assert!(matches!(reg(&r, "Fs.read_file"), Err(RegisterError::InvalidName(_))));
        // 局部名为空
        assert!(matches!(reg(&r, "fs."), Err(RegisterError::InvalidName(_))));
        assert_eq!(r.len(), 0);
    }

    /// `replace('.', "_")` 在**任意字符串**上确实会撞车，
    /// 命名约束的全部作用就是把撞车的那一半判为非法名。
    ///
    /// 撞车对：`x.y_z`（合法）与 `x_y.z`（命名空间含下划线 → 非法）
    /// 二者都编码成 `x_y_z`。合法名里 `ns` 不含 `_`，所以 API 名里第一个 `_`
    /// 的位置必然就是 `len(ns)`，据此可唯一还原 —— 编码在**合法名集合上**是单射的。
    #[test]
    fn api_name_encoding_is_injective_on_valid_names() {
        // 先确认这对确实会撞车（否则下面的约束就没意义了）
        assert_eq!(to_api_name("x.y_z"), to_api_name("x_y.z"));
        assert_eq!(to_api_name("x.y_z"), "x_y_z");

        // 约束把撞车的一方拒之门外，于是碰撞不可达
        let r = ToolRegistry::new();
        assert!(matches!(reg(&r, "x_y.z"), Err(RegisterError::InvalidName(_))));
        assert!(reg(&r, "x.y_z").is_ok());

        // 合法名可无损还原：第一个下划线即分隔符
        assert_eq!(to_api_name("fs.read_file"), "fs_read_file");
        let api = to_api_name("gitlab.create_issue");
        let (ns, local) = api.split_once('_').unwrap();
        assert_eq!(ns, "gitlab");
        assert_eq!(local, "create_issue");
    }

    /// 分组**绝不参与身份** —— 这条钉住的是本设计的全部价值：
    /// 重新分组不必改名，`roles.tools` 里的白名单因此永远不受影响。
    ///
    /// 如果以后有人顺手把 `group` 拼进 `name` 或 `to_api_name`，这里会红。
    #[test]
    fn group_does_not_affect_identity() {
        let r = ToolRegistry::new();
        let mut d = def("fs.read_file");
        d.group = "文件.读取".into();
        r.register(Arc::new(Stub(d.clone()))).unwrap();

        // 组名不同、工具名相同 → 同一个工具，注册是幂等覆盖而不是新增
        let mut d2 = def("fs.read_file");
        d2.group = "换了个组".into();
        r.register(Arc::new(Stub(d2))).unwrap();
        assert_eq!(r.len(), 1, "组名不该让同一个工具变成两个");

        // API 名只由工具名决定
        assert_eq!(to_api_name(&d.name), "fs_read_file");
        assert!(r.lookup_by_api_name("fs_read_file").is_some());
    }

    #[test]
    fn re_register_same_name_is_idempotent() {
        let r = ToolRegistry::new();
        assert!(reg(&r, "fs.read_file").is_ok());
        assert!(reg(&r, "fs.read_file").is_ok());
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn unregister_namespace_removes_only_that_plugin() {
        let r = ToolRegistry::new();
        reg(&r, "fs.read_file").unwrap();
        reg(&r, "gitlab.create_issue").unwrap();
        reg(&r, "gitlab.list_mrs").unwrap();
        assert_eq!(r.unregister_namespace("gitlab"), 2);
        assert_eq!(r.len(), 1);
        assert!(r.lookup_by_api_name("gitlab_create_issue").is_none());
        assert!(r.lookup_by_api_name("fs_read_file").is_some());
    }

    /// 一条连接同时拥有多个命名空间时，摘除必须按**提供者**做。
    ///
    /// 这条钉住的是阶段 3 真正的修复点：`unregister_namespace("host")` 用
    /// `"host."` 前缀去找，而这个插件提供的工具叫 `fs.read_file` / `web.search`
    /// —— 前缀匹配不到任何东西，工具会**留在注册表里**，模型继续看到一个
    /// 已经没人能执行的工具。
    #[test]
    fn unregister_plugin_removes_every_namespace_it_owns() {
        let r = ToolRegistry::new();
        reg_owned(&r, "fs", "read_file", "host").unwrap();
        reg_owned(&r, "fs", "write_file", "host").unwrap();
        reg_owned(&r, "web", "search", "host").unwrap();
        // 另一个插件，用来验证不会误伤
        reg_owned(&r, "disk", "read_file", "other").unwrap();
        reg_owned(&r, "gitlab", "create_issue", "gitlab").unwrap();

        // 名字前缀在这里完全失效 —— 这正是不能用它来摘的原因
        assert_eq!(r.unregister_namespace("host"), 0);
        assert_eq!(r.len(), 5, "前缀摘不掉任何东西，工具全在");

        assert_eq!(r.unregister_plugin("host"), 3);
        assert_eq!(r.len(), 2);
        assert!(r.lookup_by_api_name("fs_read_file").is_none());
        assert!(r.lookup_by_api_name("fs_write_file").is_none());
        assert!(r.lookup_by_api_name("web_search").is_none());
        assert!(r.lookup_by_api_name("gitlab_create_issue").is_some());
        assert!(r.lookup_by_api_name("disk_read_file").is_some());
    }

    /// 归属表要跟着工具一起清干净，否则同一个插件重连时会被自己挡住。
    #[test]
    fn unregister_plugin_clears_ownership_so_reconnect_succeeds() {
        let r = ToolRegistry::new();
        reg_owned(&r, "fs", "read_file", "host").unwrap();
        assert_eq!(r.plugin_id_of("fs.read_file").as_deref(), Some("host"));
        assert_eq!(r.unregister_plugin("host"), 1);
        assert_eq!(r.plugin_id_of("fs.read_file"), None, "归属必须一起忘掉");
        // 重连后重新报备同一个命名空间，不能被自己的残留挡住
        assert!(reg_owned(&r, "fs", "read_file", "host").is_ok());
    }

    /// 跨提供者抢同一个命名空间是错的：`fs.*` 归谁将无解，而摘除必须知道归谁。
    /// 同一个提供者重新报备则完全正常（重连即重新注册）。
    #[test]
    fn namespace_conflict_is_only_across_providers() {
        let r = ToolRegistry::new();
        reg_owned(&r, "fs", "read_file", "host").unwrap();

        // 同一个提供者报备自己的命名空间 → 放行
        assert!(reg_owned(&r, "fs", "write_file", "host").is_ok());

        // 另一个提供者来抢 → 拒绝，且**不能留下半个工具**
        let err = reg_owned(&r, "fs", "list_dir", "intruder").unwrap_err();
        assert!(matches!(
            err,
            RegisterError::NamespaceConflict { ref namespace, ref existing, ref incoming }
                if namespace == "fs" && existing == "host" && incoming == "intruder"
        ));
        assert_eq!(r.len(), 2);
        assert!(r.lookup_by_api_name("fs_list_dir").is_none());
        assert_eq!(r.plugin_id_of("fs.list_dir"), Some("host".into()), "归属没被抢走");
    }

    /// `plugin_id_of` 是按**归属表**查的，不是按名字里第一个点之前猜的。
    #[test]
    fn plugin_id_of_reads_ownership_not_the_name_prefix() {
        let r = ToolRegistry::new();
        reg_owned(&r, "fs", "read_file", "host").unwrap();
        reg_owned(&r, "web", "search", "host").unwrap();

        // 两个不同的命名空间 → 同一个提供者
        assert_eq!(r.plugin_id_of("fs.read_file").as_deref(), Some("host"));
        assert_eq!(r.plugin_id_of("web.search").as_deref(), Some("host"));
        // 内置工具（不入归属表）→ 没有人
        reg(&r, "internal.recall").unwrap();
        assert_eq!(r.plugin_id_of("internal.recall"), None);
        assert_eq!(r.plugin_id_of("nobody.knows"), None);
    }
}
