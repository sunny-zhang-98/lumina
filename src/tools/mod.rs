use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

pub use crate::plugins::protocol::ToolTpl;

pub mod default;
pub mod exp;
pub mod lua;
pub mod luatool;
pub mod meta;
pub mod shell;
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
    /// jinja2 模板 + 数据。前端渲染出 HTML 后同样进沙箱 iframe 渲染。
    ///
    /// 与 `View` 的区别只在谁渲染：`View` 是插件给现成的 HTML，`Tpl` 是插件给模板、
    /// 由 Lumina 拿数据渲染。模板来自插件，所以产物一样不可信 → 一样进沙箱。
    #[serde(rename = "tpl")]
    Tpl {
        template: String,
        #[serde(default)]
        data: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
    },
}

/// 工具执行的完整产物：给 LLM 看的文本 + 可选的图片 + 给前端看的渲染描述符。
#[derive(Debug, Clone)]
pub struct ToolOutcome {
    /// 回给 LLM 的文本（tool_result 的 content）。有图时它是图的文字说明。
    pub content: String,
    /// 回给 LLM 的图片。空 = 纯文本结果。
    ///
    /// 直接复用 [`crate::assets::PreparedImage`] —— 工具产出的图**已经解码校验过**，
    /// 存盘时不该再解一遍。上限由工具自己控制（见 `fs.read_image` 的单张限制）：
    /// 一张 1568px 的图约 3300 token，多张会瞬间吃掉上下文。
    pub images: Vec<crate::assets::PreparedImage>,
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
/// 构造一个调用的上下文。
///
/// 只有 `session_id` 和 `tool_use_id` 是调用方决定的；工作目录、暂存区、
/// 工具表都是「现取」：工作目录随用户在界面上改目录而变，暂存区是全进程
/// 一份，工具表来自注册表。
///
/// 收成一个构造函数，是因为**多个调用点必须填得完全一样** —— 少填一处，
/// 那个入口的工具就会报「没有设置工作目录」，而错误现场离漏填的地方很远。
impl ToolContext {
    pub fn new(
        session_id: impl Into<String>,
        tool_use_id: impl Into<String>,
        live: std::sync::Arc<crate::agent::hub::SessionLive>,
        staging: std::sync::Arc<crate::tools::shell::Staging>,
        registry: ToolRegistry,
        whitelist: std::collections::HashMap<String, bool>,
        vision: bool,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            tool_use_id: tool_use_id.into(),
            workspace_root: live.workspace_root(),
            live,
            staging,
            registry,
            whitelist,
            sops: None,
            vision,
        }
    }

    /// 注入 SOP 表（给 `flow.get_scene` 查场景 persona）。
    pub fn with_sops(mut self, sops: std::sync::Arc<crate::sop::SopRegistry>) -> Self {
        self.sops = Some(sops);
        self
    }
}

#[derive(Clone, Default)]
pub struct ToolContext {
    pub session_id: String,
    pub tool_use_id: String,
    /// 本会话的工作目录（绝对路径）。`None` = 没设，本机工具一律不可用。
    ///
    /// 从 `SessionLive.workspace_root` 现读一次填进来。工具只读它，不自己去查
    /// 全局状态 —— 那样工具就得知道 `SessionTable` 在哪，而它本来只该知道自己
    /// 「在哪个目录里干活」。
    pub workspace_root: Option<String>,
    /// 所属会话的实时状态。**模式等「会话级的当前值」从这里读**，不另存一份。
    ///
    /// 小作用域持有大作用域：一次工具调用是小作用域，会话是大作用域。要问
    /// 「现在是什么模式」，答案在会话身上 —— 抄一份只会变成两份会不同步的数据。
    pub live: std::sync::Arc<crate::agent::hub::SessionLive>,
    /// 预览暂存区。全进程共用一张表（键是 `tool_use_id`，全局唯一），
    /// 所以是 `Arc` 而不是每个上下文一份 —— 写工具的 `plan` 存进去，
    /// `execute` 得取回同一份。
    pub staging: std::sync::Arc<crate::tools::shell::Staging>,
    /// 工具注册表。给**元工具**查清单 / 查参数用（`tool.list` / `tool.detail`）。
    ///
    /// 业务工具不该碰它：它们只需要自己的工作目录，看得见全表就意味着
    /// 能绕开白名单去调别的工具。所以它在这里只是「元工具的数据源」，
    /// 不是「人人都能用的全局服务」。
    ///
    /// `Default` 下是空表 —— 测试和不需要元工具的地方不必构造真表。
    pub registry: ToolRegistry,
    /// 本次生效的授权表：内部名 → 是否免审。**key 集合即白名单**。
    ///
    /// `tool.list` 靠它过滤，让模型只看到本角色真正被授权的工具。
    /// 与 `registry` 一样只服务元工具；业务工具不读它。
    pub whitelist: std::collections::HashMap<String, bool>,
    /// 已加载的 SOP 表。给 `flow.get_scene` 查场景 persona 用。
    ///
    /// 与 `registry` 一样只服务元工具；业务工具不读它。
    /// `None` = 没注入（测试 / 不需要元工具的场合）。
    pub sops: Option<std::sync::Arc<crate::sop::SopRegistry>>,
    /// 本轮所用模型是否接受图片输入。
    ///
    /// 工具靠它决定「该不该把图回给模型」：`fs.read_image` 在不支持视觉的模型上
    /// 会把图退化成一句文字说明，而不是发出去让请求 400 —— 那样用户看到的是
    /// 「工具成功但对话崩了」，最难排查。
    ///
    /// 缺省 `false`：宁可少给一张图，也不要发一个必然被拒的请求。
    pub vision: bool,
}

impl ToolContext {
    /// 当前所在场景名（栈顶）。没定位到返回 `None`。
    pub fn scene(&self) -> Option<String> {
        self.live.scene()
    }

    /// 场景栈（底 → 顶）。空 = 没定位到场景。
    pub fn scene_stack(&self) -> Vec<String> {
        self.live.scene_stack()
    }
}

impl ToolOutcome {
    /// 纯文本结果，无富渲染、无图
    pub fn text(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            images: Vec::new(),
            render: None,
            display_name: None,
        }
    }

    /// 文本 + 一组图片。`content` 是图的文字说明（模型先读它再决定要不要看图）。
    pub fn with_images(
        content: impl Into<String>,
        images: Vec<crate::assets::PreparedImage>,
    ) -> Self {
        Self {
            content: content.into(),
            images,
            render: None,
            display_name: None,
        }
    }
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
    /// 的请求、也不影响 sop.yaml 的 `tools` 里存的那个名字。所以重新分组永远不等于改名。
    /// 面板取第一段作标题（见 `is_valid_group`）。
    pub group: String,
    /// 发给 LLM 的工具描述（Anthropic tool description）
    pub description: String,
    /// 工具参数的 JSON Schema
    pub parameters: Value,
    /// 渲染模板组（jinja2：`{% if %}` / `{% for %}` / `{{ a.b }}`）。
    ///
    /// **内置工具、lua 工具、插件工具三处同一套** —— 早先散着的 `params_html` /
    /// `params_text` / `result_html` / `view_html` 已全部并入这里：参数视图 →
    /// `args`、单行参数摘要 → `args_label`、结果模板 → `result`。字段语义见
    /// [`ToolTpl`]。空 = 没声明，前端 / 后端各有回落（JSON / 纯文本）。
    pub tpl: ToolTpl,
    /// 资源声明：哪些参数是「资源」、是什么种类、什么操作（供场景资源规则匹配）。
    pub resources: Vec<crate::sop::spec::ResourceDecl>,
    /// 工具级粗粒度：这个工具是写操作。
    pub write: bool,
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

    /// 带会话上下文的执行 —— **agent loop 执行工具的唯一入口**。
    ///
    /// 默认实现退回 `execute_rich`，于是只关心参数的工具有了工作目录、
    /// 暂存区，不必各自再写一遍。需要用到这些的工具（文件 / 命令类）覆写它。
    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        self.execute_rich(input, ctx).await
    }

    /// 问工具「假如执行会怎样」，但**不执行**。默认无预览。
    ///
    /// 只在工具需要人工审批（角色里 `auto_run: false`）时被调用，用来在确认卡片上
    /// 渲染效果 —— 文件编辑的 diff 是它的第一个实例。
    ///
    /// 返回的就是**预执行的预览数据**（纯 JSON），渲染交给 `ToolDef.tpl.preview`。
    /// 它不参与审批结论：审批是独立的一步，宿主与插件两条通道并行、先到先得。
    ///
    /// 契约：
    /// - **必须无副作用。** 用户可能最终拒绝；系统也可能调用完预览后再也不调 `execute`。
    /// - **调用方永远容忍失败。** 返回 `None` 就是「没有预览」，卡片退回显示原始参数，
    ///   审批完全不受影响 —— 所以这里不该有「失败」这个概念，也别让预览成为新的故障点。
    /// - 因此返回 `Option` 而非 `Result`：没有可 `?` 的失败路径，就没有「顺手把预览的
    ///   失败升级成执行的失败」的机会。
    async fn preview(&self, _input: Value, _ctx: &ToolContext) -> Option<Value> {
        None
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

    /// 若这是一个外部插件工具，返回它自己。
    ///
    /// 审批定了要通知插件（`tool.approval.settled`）时用 —— 只有插件工具才有
    /// 界面要收。
    fn as_plugin(&self) -> Option<&crate::plugins::tool::PluginTool> {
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
            RegisterError::ApiNameConflict {
                api_name,
                existing,
                incoming,
            } => write!(
                f,
                "API 名冲突：`{existing}` 与 `{incoming}` 都会映射到 `{api_name}`"
            ),
            RegisterError::NamespaceConflict {
                namespace,
                existing,
                incoming,
            } => write!(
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
    /// 命名空间 → 提供它的 `plugin_id`。**内置工具也入表**，用 [`BUILTIN_OWNER`] 占位。
    ///
    /// 存在的理由：**工具名里的点和提供者不再是同一个东西**。一条连接可以同时
    /// 提供 `fs.*` 和 `web.*`，于是「`fs.read_file` 归谁」没法再从名字里读出来
    /// —— 只能记。摘除、以及判定「这个工具是不是插件提供的」，都要问它。
    ///
    /// **内置工具必须占位**：`fs` / `web` 这些命名空间一旦被内置工具拿下，
    /// 后来的插件就不能再注册同名命名空间 —— 否则插件的 `register` 会以
    /// 「同名幂等覆盖」的方式把内置工具静默顶掉，而日志里只看到插件注册成功，
    /// 完全看不出主力工具已经换了一份实现。
    namespace_owners: HashMap<String, String>,
}

/// 内置工具在 [`RegistryInner::namespace_owners`] 里的占位名。
///
/// 用 `/` 开头是刻意的：插件 id 的命名约束（`is_valid_namespace` / `plugin_id`
/// 的校验）不允许这个字符，所以它永远不会和一个真实插件 id 撞上。
const BUILTIN_OWNER: &str = "/builtin";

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
        //
        // 内置工具（`plugin_origin()` 为 `None`）也要占位，用 [`BUILTIN_OWNER`]：
        // 不占的话，插件注册同名命名空间时会走「同名幂等覆盖」那条路，把内置的
        // `fs.*` 静默换掉 —— 而日志里只有插件注册成功，看不出任何异常。
        let origin = tool.plugin_origin();
        let (namespace, owner): (String, &str) = match origin {
            Some((ns, pid)) => (ns.to_string(), pid),
            None => {
                let ns = name
                    .split_once('.')
                    .map(|(ns, _)| ns)
                    .ok_or_else(|| RegisterError::InvalidName(name.clone()))?;
                (ns.to_string(), BUILTIN_OWNER)
            }
        };
        match inner.namespace_owners.get(&namespace) {
            // 同一个提供者重新报备自己的命名空间 = 重连后的重新注册，放行
            Some(existing) if existing == owner => {}
            Some(existing) => {
                return Err(RegisterError::NamespaceConflict {
                    namespace,
                    existing: existing.clone(),
                    incoming: owner.to_string(),
                });
            }
            None => {
                inner.namespace_owners.insert(namespace, owner.to_string());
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
        let still_used = inner.tools.keys().any(|k| k.starts_with(&prefix));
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
        // 内置工具的命名空间用 `BUILTIN_OWNER` 占位，它不是一个插件 ——
        // 传进来必须直接拒掉，否则「插件下线」会把内置工具整片摘走。
        if plugin_id == BUILTIN_OWNER {
            return 0;
        }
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
    /// 那条规则不成立了，只能查表。内置工具的命名空间用 [`BUILTIN_OWNER`]
    /// 占位，所以查到的可能是它 —— 那是内置，不是插件，要翻成 `None`。
    pub fn plugin_id_of(&self, name: &str) -> Option<String> {
        let namespace = name.split('.').next()?;
        self.inner
            .read()
            .unwrap()
            .namespace_owners
            .get(namespace)
            .filter(|owner| owner.as_str() != BUILTIN_OWNER)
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

/// 创建注册表并装入全部内置工具。
///
/// 分两类：
///
/// - **本机工具**（`shell`）：读写文件、跑命令、搜索。它们曾经被下沉到一个独立
///   客户端（`clients/host-tools`）以支持「一个服务端接多个客户端」，现在整个项目
///   定位成个人桌面版 agent，那层多进程就没必要了 —— 默认就该同一个进程里什么都能干。
///   工作目录来自会话的实时开关，所以同一个进程仍能同时服务多个会话、各干各的目录。
/// - **面向主系统自身数据的工具**（经验系统、策略、组合工具、通用查询）：这些作用于
///   本系统自己的库和 SOP 文件，跟用户的工作目录无关，因此不需要会话上下文。
///
/// 需要 `sea_db` 是因为前一类之外的工具要读写主系统自己的库（已全走 SeaORM）。
pub fn create_registry(
    sea_db: &sea_orm::DatabaseConnection,
    sops: &crate::sop::SopRegistry,
) -> ToolRegistry {
    let registry = ToolRegistry::new();
    // 本机工具排在最前：它们是这个 agent 的主力，面板顺序也该体现这一点。
    shell::register_all(&registry);
    exp::register_all(&registry, sea_db);
    default::register_all(&registry, sea_db);
    meta::register_all(&registry, sea_db);
    // 工具管理工具 + SOP 里已有的工具脚本
    luatool::register_all_crud(&registry, sops, sea_db);
    luatool::register_all(&registry, sops);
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
            tpl: ToolTpl::default(),
            resources: Vec::new(),
            write: false,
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
        assert!(matches!(
            reg(&r, "nodot"),
            Err(RegisterError::InvalidName(_))
        ));
        assert!(matches!(
            reg(&r, "a.b.c"),
            Err(RegisterError::InvalidName(_))
        ));
        // 命名空间含下划线 → 会让 API 名单射性失效
        assert!(matches!(
            reg(&r, "a_b.c"),
            Err(RegisterError::InvalidName(_))
        ));
        // 命名空间含大写
        assert!(matches!(
            reg(&r, "Fs.read_file"),
            Err(RegisterError::InvalidName(_))
        ));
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
        assert!(matches!(
            reg(&r, "x_y.z"),
            Err(RegisterError::InvalidName(_))
        ));
        assert!(reg(&r, "x.y_z").is_ok());

        // 合法名可无损还原：第一个下划线即分隔符
        assert_eq!(to_api_name("fs.read_file"), "fs_read_file");
        let api = to_api_name("gitlab.create_issue");
        let (ns, local) = api.split_once('_').unwrap();
        assert_eq!(ns, "gitlab");
        assert_eq!(local, "create_issue");
    }

    /// 分组**绝不参与身份** —— 这条钉住的是本设计的全部价值：
    /// 重新分组不必改名，sop.yaml 的 `tools` 里的白名单因此永远不受影响。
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
        assert_eq!(
            r.plugin_id_of("fs.list_dir"),
            Some("host".into()),
            "归属没被抢走"
        );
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
        // 内置工具（用 `BUILTIN_OWNER` 占位）→ 不是插件，返回 None
        reg(&r, "internal.recall").unwrap();
        assert_eq!(r.plugin_id_of("internal.recall"), None);
        assert_eq!(r.plugin_id_of("nobody.knows"), None);
    }

    /// **内置工具不能被插件静默顶掉。**
    ///
    /// 这是真出过的事故：`fs.*` 搬进 hub 之后，`host` 客户端连上来又注册了一遍
    /// 同名的 `fs.*`。因为 `register` 对同名是幂等覆盖，插件版本把内置版本**换掉**，
    /// 而日志里只看到「插件注册成功」，完全看不出主力工具已经换了一份实现。
    ///
    /// 修法是让内置工具也占命名空间归属。这条测试钉住它。
    #[test]
    fn builtin_namespace_cannot_be_taken_over_by_a_plugin() {
        let r = ToolRegistry::new();
        // 内置：`fs.read_file`
        reg(&r, "fs.read_file").unwrap();
        assert_eq!(
            r.plugin_id_of("fs.read_file"),
            None,
            "内置工具不属于任何插件"
        );

        // 插件来抢 `fs` → 必须拒绝，而不是静默覆盖
        let err = reg_owned(&r, "fs", "write_file", "host").unwrap_err();
        assert!(
            matches!(
                err,
                RegisterError::NamespaceConflict { ref namespace, .. } if namespace == "fs"
            ),
            "插件抢内置命名空间必须报冲突，得到 {err:?}"
        );

        // 内置那份原封不动
        assert!(r.get("fs.read_file").is_some());
        assert!(r.get("fs.write_file").is_none(), "插件工具不该被塞进来");
        assert_eq!(r.len(), 1);
    }

    /// 「插件下线」不能把内置工具一起摘走 —— 内置命名空间用 `BUILTIN_OWNER`
    /// 占位，它跟真实的插件 id 长得不一样，但仍要从这条入口上挡住。
    #[test]
    fn unregister_plugin_never_touches_builtins() {
        let r = ToolRegistry::new();
        reg(&r, "fs.read_file").unwrap();
        reg_owned(&r, "web", "search", "host").unwrap();

        // 摘下 `host`：只该带走 `web.*`
        assert_eq!(r.unregister_plugin("host"), 1);
        assert!(r.get("fs.read_file").is_some(), "内置工具必须留下");
        assert!(r.get("web.search").is_none());

        // 就算有人把内置占位名当插件 id 传进来，也什么都摘不掉
        assert_eq!(r.unregister_plugin(BUILTIN_OWNER), 0);
        assert!(r.get("fs.read_file").is_some());
    }
}
