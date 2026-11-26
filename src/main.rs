mod agent;
mod api;
mod config;
mod db;
mod experience_api;
mod experience_graph_api;
mod flow;
mod migration;
mod models;
mod plugins;
mod repositories;
mod tools;

use models::agent_types::{LlmClient, RoleConfig};
use axum::{
    extract::Request,
    response::Response,
    routing::{get, patch, put},
    Router,
};
use rust_embed::RustEmbed;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Notify;
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

// ── 错误日志中间件 ───────────────────────────────────────────────────────

/// 所有 4xx/5xx 响应都记一行日志（含路径与响应体）。
///
/// 之前 handler 的错误只通过 `Err(String)` 变成响应体交给前端，服务端一行日志
/// 都不打 —— 跑在容器里就变成「界面报错、docker logs 干净」。这里兵底，不用逐个
/// handler 补 `eprintln!`；需要堆栈/上下文时再在具体位置加更详细的日志。
async fn log_errors(req: Request, next: axum::middleware::Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let resp = next.run(req).await;

    let status = resp.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return resp;
    }

    // 响应体得先读出来才能打日志，读完再包回去。
    let (parts, body) = resp.into_parts();
    let bytes = axum::body::to_bytes(body, 64 * 1024).await.unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    eprintln!("❌ {method} {path} -> {status}: {text}");
    Response::from_parts(parts, axum::body::Body::from(bytes))
}

// ── 前端静态文件嵌入 ─────────────────────────────────────────────────────

#[derive(RustEmbed)]
#[folder = "frontend/dist"]
struct FrontendAssets;

/// 为嵌入的前端文件提供 axum handler
async fn frontend_handler(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match FrontendAssets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream().to_string();
            Response::builder()
                .header("Content-Type", mime)
                .body(axum::body::Body::from(file.data))
                .unwrap()
        }
        None => {
            // SPA fallback: 所有不认识的路由返回 index.html
            match FrontendAssets::get("index.html") {
                Some(file) => Response::builder()
                    .header("Content-Type", "text/html")
                    .body(axum::body::Body::from(file.data))
                    .unwrap(),
                None => Response::builder()
                    .status(404)
                    .body(axum::body::Body::from("Not found"))
                    .unwrap(),
            }
        }
    }
}

// ── 辅助宏 ────────────────────────────────────────────────────────────────

/// `ok_or_sse!(expr, tx, "前缀")` — 解包 Result，失败时发送 SSE Error 并 return
macro_rules! ok_or_sse {
    ($expr:expr, $tx:ident, $msg:expr $(,)?) => {
        match $expr {
            Ok(v) => v,
            Err(e) => {
                let _ = $tx
                    .send($crate::models::agent_types::SseEvent::Error {
                        message: format!("{}: {e}", $msg),
                    })
                    .await;
                return;
            }
        }
    };
}
pub(crate) use ok_or_sse;

// ── 应用全局状态 ──────────────────────────────────────────────────────────
// 所有 handler 通过 Axum State 共享这些资源

pub(crate) struct AppState {
    pub(crate) llm: LlmClient,
    pub(crate) registry: tools::ToolRegistry,
    /// 唯一的数据库句柄（SeaORM）。
    pub(crate) sea_db: sea_orm::DatabaseConnection,
    /// key=tool_use_id, 审批完成后 approve_tool 通过它唤醒 agent loop
    pub(crate) pending_notifies: Arc<std::sync::Mutex<HashMap<String, Arc<Notify>>>>,
    /// **审批决定表**：key = tool_use_id → 用户决定。
    ///
    /// 审批本身**不执行、不落库**，只把决定交回 agent loop —— 执行统一发生在
    /// `resolve_tool_uses` 的自动执行段（带 runner 的标准执行）。这里只过一手：
    /// `approve_tool` 写、loop 读。
    ///
    /// 顶层与内层审批共用这张表：顶层有 message_id、内层没有，但最终都是
    /// 「loop 拿决定 → 自己执行」，所以决定形态也统一。
    pub(crate) approvals: Arc<std::sync::Mutex<HashMap<String, crate::agent::ApprovalDecision>>>,
    /// 活跃对话的 run 表。agent loop 归它管，连接只是订阅者 ——
    /// 见 `agent::hub` 的模块文档。
    pub(crate) runs: agent::hub::RunManager,
    /// 会话运行时状态表 —— 全进程唯一一份，`runs` / `flow_engine` 共用。
    pub(crate) sessions: agent::hub::SessionTable,
    /// 模型提供商解析器。可热替换：设置页保存后直接换里面的值，不必重启。
    pub(crate) model_resolver: Arc<tokio::sync::RwLock<config::ModelResolver>>,
    /// 启动时配置文件的告警（格式错、已备份重建等），前端顶部弹一提示。
    pub(crate) config_warning: Option<String>,
    /// 外部插件管理器（与 `registry` 共享同一份工具注册表）
    pub(crate) plugins: Arc<plugins::PluginManager>,
    /// 会话角色切换广播（连到 `/api/ws` 就能收到）。
    ///
    /// 载荷是 `(session_id, role_id)`：流程里切角色发生在后端，前端必须靠它
    /// 才能把选择器同步过来。连接级广播，前端按 `session_id` 自行过滤。
    pub(crate) role_switch: tokio::sync::broadcast::Sender<(Uuid, Option<Uuid>)>,
    /// 流程运行态变更广播：`(session_id, flow_state_json)`。
    ///
    /// 节点切换 / 流程结束都推一次，前端直接替换本地 `flowState`，摆脱轮询。
    pub(crate) flow_state_tx: tokio::sync::broadcast::Sender<(Uuid, serde_json::Value)>,
    /// 新落库的用户消息广播：`(session_id, role_id, message_json)`。
    ///
    /// 前端自己发消息时会乐观插入气泡，但**流程发指令**没有点击动作 ——
    /// 后端直接以 user 身份落库，前端只能靠这条事件才知道冒出了一句用户话。
    pub(crate) user_message_tx: tokio::sync::broadcast::Sender<UserMessageNotice>,
    /// 插件注册接口的 Bearer 令牌。为 None 时注册接口整体禁用。
    pub(crate) plugin_register_token: Option<String>,
    /// provider 允许的输出上限，用来钳制信任度档位（`LLM_MAX_OUTPUT_TOKENS`）。
    ///
    /// 默认 32768 —— DeepSeek 没公开 `max_tokens` 上限，所以顶档在实测前
    /// 应当是惰性的。见 `crate::models::trust` 的模块文档。
    pub(crate) max_output_ceiling: u32,
    /// 压缩专用客户端（OpenAI 兼容接口，默认本地 Ollama）。未配置则压缩不可用。
    pub(crate) compress_llm: Option<LlmClient>,
    /// 角色配置缓存：改角色 / 改策略时**先更新这里**，loop 每轮直接读它。
    ///
    /// 这样策略调整能在下一次 LLM call 生效，而不必等下一轮对话。
    /// 只有写入口负责保持它正确；读路径不再查库。
    pub(crate) role_cache: Arc<tokio::sync::RwLock<HashMap<Uuid, Arc<RoleConfig>>>>,
    /// 流程引擎（每会话一个队列 + 执行器注册表）。
    pub(crate) flow_engine: flow::FlowEngine,
}

/// 「新落库了一条用户消息」的广播载荷。
///
/// 只带 session_id 和已序列化好的消息 —— 前端拿它直接插气泡，不用再拉一次接口。
#[derive(Debug, Clone, serde::Serialize)]
pub struct UserMessageNotice {
    pub session_id: Uuid,
    pub message: serde_json::Value,
}

impl AppState {
    /// 切会话的工作模式。
    ///
    /// 只写 `SessionLive.mode_id` 并落库到会话：工作模式只影响 `tool.invoke`
    /// 这条路径的放行，不碰 prompt、不碰工具集，所以不需要广播给前端换角色选择器。
    pub(crate) async fn set_session_mode(
        &self,
        session_id: Uuid,
        mode_id: Uuid,
    ) -> Result<(), String> {
        crate::repositories::session::SessionRepository::set_mode(
            &self.sea_db,
            session_id,
            Some(mode_id),
        )
        .await
        .map_err(|e| e.to_string())?;
        *self.runs.live(&session_id).mode_id.write().unwrap() = Some(mode_id);
        Ok(())
    }

    /// 构造执行器运行时依赖（DB + run 能力 + 等待表）。
    ///
    /// `waits` 必须与引擎里那份是同一个，否则 `next` 唤不醒执行器 —— 所以从引擎取。
    pub(crate) fn flow_ctx(self: &Arc<Self>) -> flow::executor::FlowCtx {
        flow::executor::FlowCtx {
            db: self.sea_db.clone(),
            runner: Arc::new(flow::runner::AppRunRunner { state: Arc::clone(self) }),
            flow_state_tx: self.flow_state_tx.clone(),
        }
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────────────

/// 缓存优先的角色配置解析。命中就返回，不查库 —— loop 每轮都调它，
/// 所以热路径必须走缓存。缓存由写入口维护（见 `api::roles` / `api::policies`）。
pub(crate) async fn role_config_cached(
    state: &AppState,
    role_id: &str,
) -> Result<Option<Arc<RoleConfig>>, String> {
    let uuid = Uuid::parse_str(role_id).map_err(|_| format!("Invalid role_id: {role_id}"))?;
    if let Some(hit) = state.role_cache.read().await.get(&uuid).cloned() {
        return Ok(Some(hit));
    }
    let fresh = resolve_role_config(&state.sea_db, Some(role_id)).await?;
    Ok(fresh.map(Arc::new))
}

/// 重新加载某个角色并覆盖缓存。角色 / 策略的任何写操作之后都要调它。
///
/// 重新从库里算一遍而不是就地打补丁：策略链的组装逻辑（分组、排序）只该有
/// 一份，写入口再实现一遍迟早跟 `resolve_role_config` 分叉。
pub(crate) async fn refresh_role_cache(state: &AppState, role_id: Uuid) {
    match resolve_role_config(&state.sea_db, Some(&role_id.to_string())).await {
        Ok(Some(c)) => {
            state.role_cache.write().await.insert(role_id, Arc::new(c));
        }
        // 角色被删了（或查不到）：从缓存里摘掉
        Ok(None) => {
            state.role_cache.write().await.remove(&role_id);
        }
        Err(e) => eprintln!("⚠️ 刷新角色缓存失败（继续用旧的）: {e}"),
    }
}

/// 清空角色缓存。策略改动之后用它 —— 策略被哪些角色引用要遍历才能知道，
/// 与其算那笔账，不如让所有人下次读时都重新组装一遍。代价只是几次查库。
pub(crate) async fn clear_role_cache(state: &AppState) {
    state.role_cache.write().await.clear();
}

/// 根据 role_id 从数据库加载角色配置，并转换为 RoleConfig 运行时结构
pub(crate) async fn resolve_role_config(
    sea: &sea_orm::DatabaseConnection,
    role_id: Option<&str>,
) -> Result<Option<RoleConfig>, String> {
    match role_id {
        None => Ok(None),
        Some(id) => {
            let uuid = Uuid::parse_str(id).map_err(|_| format!("Invalid role_id: {id}"))?;
            let role = repositories::role::RoleRepository::find_by_id(sea, uuid)
                .await
                .map_err(|e| format!("Database error: {e}"))?
                .ok_or_else(|| format!("Role not found: {id}"))?;
            let tool_auto_run: std::collections::HashMap<String, bool> = role
                .tools
                .iter()
                .map(|t| (t.name.clone(), t.auto_run))
                .collect();
            let mut tool_policies: std::collections::HashMap<
                String,
                agent::policy::Chains,
            > = Default::default();
            // 全局危险策略：所有角色、所有工具调用都跑，不按工具绑定
            let all_danger = repositories::policy::find_by_kind(sea, "danger")
                .await
                .map_err(|e| format!("load danger policies: {e}"))?;
            for t in &role.tools {
                if t.policy_ids.is_empty() {
                    continue;
                }
                let all = repositories::policy::find_many(sea, &t.policy_ids)
                    .await
                    .map_err(|e| format!("load policies: {e}"))?;
                let mut chains = agent::policy::Chains::default();
                for p in all {
                    match p.kind.as_str() {
                        "blacklist" => chains.blacklist.push(p),
                        "whitelist" => chains.whitelist.push(p),
                        _ => {}
                    }
                }
                tool_policies.insert(t.name.clone(), chains);
            }
            Ok(Some(RoleConfig {
                system_prompt: role.system_prompt,
                tool_auto_run,
                tool_policies,
                global_danger: all_danger,
                default_model_id: role.default_model_id,
                mode_id: repositories::role_flow::mode_id(sea, role.id)
                    .await
                    .map_err(|e| format!("load role mode: {e}"))?,
                state_selection: role.state_selection,
                meta_tools: role.meta_tools,
            }))
        }
    }
}

// ── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    // 运行时配置：从数据目录的 config.yaml 读，仅启动时读一次。
    // config.yaml 是唯一配置源，不走环境变量（除 AGENT_DATA_DIR 定位数据目录）。
    let config_path = config::config_path();
    let (runtime_config, config_warning) = config::load_or_init_runtime(&config_path);
    if let Some(w) = &config_warning {
        eprintln!("⚠️ {w}");
    }

    // 初始化日志后端：把 sqlx / sea-orm 的 SQL 日志（含参数）打到 stderr。
    // 默认只开 sqlx=debug，避免泛滥；想全开用 RUST_LOG=debug。
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("sqlx=debug"))
        .init();

    // Database
    let database_url = runtime_config.database_url.clone();
    let sea_db = db::connect(&database_url).await;
    // 留一份给退出时关连接池用（`DatabaseConnection` 是 Arc，clone 很轻）。
    let shutdown_db = sea_db.clone();
    db::run_migrations(&sea_db).await;
    repositories::role::seed_default_roles(&sea_db)
        .await
        .expect("Failed to seed default roles");
    println!("✅ 数据库已连接，migration & seed 完成");

    // 加载模型提供商配置：从数据目录的 providers.yaml 读，不存在则用内置模板展开。
    let config_path = config::providers_path();
    let (providers_config, config_warning) = config::load_or_init(&config_path);
    if let Some(w) = &config_warning {
        eprintln!("⚠️ {w}");
    }
    let model_resolver = Arc::new(tokio::sync::RwLock::new(
        config::ModelResolver::from_config(providers_config),
    ));
    {
        let r = model_resolver.read().await;
        println!(
            "✅ 已加载 {} 个提供商，默认模型: {}（配置：{}）",
            r.provider_list.len(),
            r.default_model_id,
            config_path.display()
        );
    }

    // 保留旧的 LlmClient（兼容过渡期，后续逐步移除）
    let api_key =
        std::env::var("LLM_API_KEY").unwrap_or_else(|_| String::new());
    let base_url = std::env::var("LLM_BASE_URL")
        .unwrap_or_else(|_| "https://api.deepseek.com/anthropic".to_string());
    let model = std::env::var("LLM_MODEL").unwrap_or_else(|_| "deepseek-chat".to_string());

    // 内置工具注册表。PluginManager 拿到它的克隆，二者共享同一份内部状态
    let registry = tools::create_registry(&sea_db);

    // 组合工具：库表里已有的行在启动时补注册（create_registry 是同步的，查库在这里做）
    match repositories::lua_tool::list(&sea_db).await {
        Ok(rows) => {
            for row in &rows {
                if let Err(e) = tools::luatool::register_row(&registry, row, &sea_db) {
                    eprintln!("⚠️ 注册组合工具 `{}` 失败：{e}", row.name);
                }
            }
            if !rows.is_empty() {
                println!("✅ 已加载 {} 个组合工具", rows.len());
            }
        }
        Err(e) => eprintln!("⚠️ 读取 lua_tools 失败：{e}"),
    }

    let plugin_manager = Arc::new(plugins::PluginManager::new(registry.clone(), sea_db.clone()));

    // 启动时**不做**任何插件恢复：v2 里工具来自活连接，没有可恢复的东西。
    // v1 的 `restore_from_db` 会按库里的清单凭空重建工具、指向一个可能早已不在的
    // `base_url` —— v2 里插件重连即恢复，重建反而是造一个假的「在线」。

    // 插件接入的令牌。未设置则整个插件接入禁用（安全默认）
    let plugin_register_token = (!runtime_config.plugin_register_token.is_empty())
        .then(|| runtime_config.plugin_register_token.clone());
    if plugin_register_token.is_none() {
        println!("⚠️ 未设置 PLUGIN_REGISTER_TOKEN，插件接入已禁用");
    }

    // provider 的输出上限。DeepSeek 没公开这个值，所以默认取一个保守的 32768：
    // 顶档在实测前是惰性的，宁可它暂时等价于第 4 档，也不拿一个可能 400 的
    // max_tokens 去赌对话能跑通。抬高前先跑 `models::trust` 文档里的探针。
    let max_output_ceiling = std::env::var("LLM_MAX_OUTPUT_TOKENS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(32_768);

    // 压缩专用客户端：OpenAI 兼容接口，默认指向本地 Ollama。
    // 只有配置了 COMPRESS_MODEL 才启用；base_url 默认 Ollama 根地址。
    let compress_llm = std::env::var("COMPRESS_MODEL")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|model| {
            let base_url = std::env::var("COMPRESS_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:11434".to_string());
            let api_key = std::env::var("COMPRESS_API_KEY").unwrap_or_default();
            LlmClient::new(api_key, base_url, model)
        });

    // 角色切换广播：小容量足够，语义是「最新值」。
    let role_switch_tx = tokio::sync::broadcast::channel(64).0;
    // 流程状态广播：同上是「最新值」语义，容量小即可。
    let flow_state_tx = tokio::sync::broadcast::channel(64).0;
    // 用户消息广播：容量稍大，指令密集的流程别丢帧。
    let user_message_tx = tokio::sync::broadcast::channel(128).0;

    // 全进程唯一一份会话运行时状态表：run 和 flow 都挂在同一个 Holder 上。
    let sessions = agent::hub::SessionTable::new();

    let state = Arc::new(AppState {
        llm: LlmClient::new(api_key, base_url, model),
        registry,
        sea_db,
        pending_notifies: Arc::new(std::sync::Mutex::new(HashMap::new())),
        approvals: Arc::new(std::sync::Mutex::new(HashMap::new())),
        runs: agent::hub::RunManager::with_sessions(sessions.clone()),
        sessions: sessions.clone(),
        model_resolver,
        config_warning,
        plugins: plugin_manager,
        role_switch: role_switch_tx,
        flow_state_tx,
        user_message_tx,
        plugin_register_token,
        max_output_ceiling,
        compress_llm,
        role_cache: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
        flow_engine: flow::FlowEngine::new(),
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/api/health", get(api::misc::health))
        .route("/api/providers", get(api::misc::list_providers))
        .route(
            "/api/config/providers",
            get(api::config::get_providers).put(api::config::put_providers),
        )
        .route("/api/chat/message", axum::routing::post(api::chat::post_message))
        .route("/api/chat/stream", get(api::chat::chat_stream))
        .route("/api/chat/approve", axum::routing::post(api::chat::approve_tool))
        .route("/api/chat/abort", axum::routing::post(api::chat::abort_run))
        // 角色即流：没有 /api/flows 的列表与增删了，流挂在角色底下。
        .route(
            "/api/roles/{id}/flow",
            get(api::flows::get_flow).put(api::flows::update_flow),
        )
        .route(
            "/api/flows/steps/{step_id}",
            axum::routing::put(api::flows::update_step).delete(api::flows::delete_step),
        )
        .route(
            "/api/flows/connects/{connect_id}",
            axum::routing::put(api::flows::update_connect).delete(api::flows::delete_connect),
        )
        .route("/api/roles/{id}/steps", axum::routing::post(api::flows::create_step))
        .route(
            "/api/roles/{id}/connects",
            axum::routing::post(api::flows::create_connect),
        )
        .route("/api/roles/{id}/start", axum::routing::post(api::flows::start_flow))
        .route("/api/flows/next", axum::routing::post(api::flows::next))
        .route("/api/flows/state/{session_id}", get(api::flows::flow_state))
        .route(
            "/api/work-modes",
            get(api::work_modes::list).post(api::work_modes::create),
        )
        .route(
            "/api/work-modes/{id}",
            axum::routing::put(api::work_modes::update)
                .get(api::work_modes::get)
                .delete(api::work_modes::delete),
        )
        .route("/api/ws", get(api::ws::agent_ws))
        .route("/api/preview", get(api::chat::tool_preview))
        .route("/api/tools", get(api::tools::list_tools))
        .route("/api/plugins", get(api::plugins::list_plugins))
        .route("/api/plugins/{plugin_id}", axum::routing::delete(api::plugins::forget_plugin))
        .route(
            "/api/plugins/{plugin_id}/state-probe",
            axum::routing::post(api::plugins::probe_plugin_states),
        )
        .route("/api/plugin-ws", get(api::plugins::plugin_ws))
        .route("/api/policies", get(api::policies::list_policies).post(api::policies::create_policy))
        .route(
            "/api/policies/{id}",
            put(api::policies::update_policy).delete(api::policies::delete_policy),
        )
        .route("/api/policies/history-inputs", get(api::policies::history_inputs))
        .route("/api/policies/{id}/cases", axum::routing::post(api::policies::create_case))
        .route("/api/policies/{id}/test", axum::routing::post(api::policies::test_policy))
        .route(
            "/api/policies/cases/{case_id}",
            put(api::policies::update_case).delete(api::policies::delete_case),
        )
        .route("/api/instructions", get(api::instructions::list).post(api::instructions::create))
        .route("/api/instructions/suggest", get(api::instructions::suggest))
        .route(
            "/api/instructions/{id}",
            patch(api::instructions::update).delete(api::instructions::remove),
        )
        .route("/api/instructions/{id}/use", axum::routing::post(api::instructions::touch))
        .route("/api/roles", get(api::roles::list_roles).post(api::roles::create_role))
        .route(
            "/api/lua-tools",
            get(api::lua_tools::list).post(api::lua_tools::create),
        )
        .route(
            "/api/lua-tools/{id}",
            put(api::lua_tools::update).delete(api::lua_tools::delete),
        )
        .route("/api/roles/{id}", put(api::roles::update_role).delete(api::roles::delete_role))
        .route("/api/sessions", get(api::sessions::list_sessions).post(api::sessions::create_session))
        .route("/api/sessions/{id}", get(api::sessions::get_session).delete(api::sessions::delete_session))
        .route("/api/sessions/{id}/state-selection", put(api::sessions::set_state_selection))
        .route("/api/sessions/{id}/trust-level", put(api::sessions::set_trust_level))
        .route("/api/sessions/{id}/live", patch(api::sessions::set_live))
        .route("/api/sessions/{id}/turns", get(api::sessions::list_session_turns))
        .route("/api/sessions/{id}/context-tokens", get(api::actions::session_context_tokens))
        .route("/api/messages/actions", put(api::actions::set_message_actions))
        .route("/api/messages/{id}/action", put(api::actions::set_message_action))
        .route("/api/sessions/{id}/windows", put(api::actions::set_windows))
        .route(
            "/api/sessions/{id}/branches",
            get(api::branches::list_branches).post(api::branches::create_branch),
        )
        .route("/api/sessions/{id}/active-branch", put(api::branches::set_active_branch))
        .route("/api/sessions/{id}/path", get(api::branches::session_path))
        .route("/api/trust-levels", get(api::misc::list_trust_levels))
        .route(
            "/api/sessions/{id}/plugin-bindings",
            put(api::sessions::set_plugin_binding),
        )
        // 经验系统（独立页面 /experience 用）
        .route("/api/exp/stats", get(experience_api::stats))
        .route("/api/exp/recent", get(experience_api::recent))
        .route("/api/exp/tags", get(experience_api::list_tags))
        .route("/api/exp/tags/stats", get(experience_api::tag_stats))
        .route("/api/exp/tags/{id}", axum::routing::delete(experience_api::delete_tag))
        .route("/api/exp/search", get(experience_api::search))
        .route("/api/exp/conclusions", get(experience_api::list_conclusions).post(experience_api::add_conclusion))
        .route("/api/exp/conclusions/{id}", get(experience_api::conclusion_detail).put(experience_api::edit_conclusion).delete(experience_api::delete_conclusion))
        .route("/api/exp/conclusions/{id}/status", axum::routing::post(experience_api::conclusion_status))
        // ── 灵感 / 目标（SeaORM，见 experience_graph_api.rs）──────────
        .route(
            "/api/exp/ideas",
            get(experience_graph_api::list_ideas).post(experience_graph_api::create_idea),
        )
        .route(
            "/api/exp/ideas/{id}",
            axum::routing::delete(experience_graph_api::discard_idea),
        )
        .route(
            "/api/exp/ideas/{id}/promote",
            axum::routing::post(experience_graph_api::promote_idea),
        )
        .route(
            "/api/exp/goals",
            get(experience_graph_api::list_goals).post(experience_graph_api::create_goal),
        )
        .route(
            "/api/exp/goals/graph",
            get(experience_graph_api::goals_graph),
        )
        .route(
            "/api/exp/goals/{id}",
            get(experience_graph_api::get_goal)
                .put(experience_graph_api::update_goal)
                .delete(experience_graph_api::delete_goal),
        )
        .route(
            "/api/exp/goals/{id}/status",
            axum::routing::patch(experience_graph_api::set_goal_status),
        )
        .route(
            "/api/exp/goals/{id}/deps",
            axum::routing::post(experience_graph_api::add_goal_dep),
        )
        .route(
            "/api/exp/goals/{id}/deps/{depends_on}",
            axum::routing::delete(experience_graph_api::remove_goal_dep),
        )
        .route(
            "/api/exp/goals/{id}/parent",
            axum::routing::patch(experience_graph_api::set_goal_parent),
        )
        .route(
            "/api/exp/goals/{id}/promote-sibling",
            axum::routing::post(experience_graph_api::promote_goal_sibling),
        )
        // ── 资本（SeaORM）────────────────────────────────────────────
        .route(
            "/api/exp/capitals",
            get(experience_graph_api::list_capitals).post(experience_graph_api::create_capital),
        )
        .route(
            "/api/exp/capitals/{id}",
            axum::routing::put(experience_graph_api::update_capital)
                .delete(experience_graph_api::delete_capital),
        )
        .route(
            "/api/exp/capitals/{id}/status",
            axum::routing::patch(experience_graph_api::set_capital_status),
        )
        // ── 语音转写反代：`/api/asr/*` → FunASR 服务（见 api/asr.rs）──
        // 挂在 `/api` 下是为了蹭现成的 `/api` 代理：dev 走 Vite、生产走同源，
        // 两条路都不需要额外的转发规则。
        // 必须在本 fallback 之前注册，否则会被 SPA fallback 吃掉，前端拿到的
        // 就是 index.html —— 症状是 `resp.json()` 报
        // `Unexpected token '<', "<!DOCTYPE "...`。
        .route("/api/asr/{*rest}", axum::routing::any(api::asr::proxy))
        .route("/api/asr", axum::routing::any(api::asr::proxy))
        .layer(cors)
        .layer(axum::middleware::from_fn(log_errors))
        .with_state(state.clone())
        .fallback(frontend_handler);

    // 监听端口与地址：从 config.yaml 读，仅启动时生效。
    let port: u16 = runtime_config.port;
    let host = runtime_config.host.clone();
    let addr = format!("{host}:{port}");
    println!("🚀 Agent 服务启动: http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();

    // 优雅关闭：收到 Ctrl+C（SIGINT）或 SIGTERM（docker stop）后，停止接受新连接，
    // 等在途请求完成再退出。
    //
    // 容器里尤其需要：`docker stop` 发的是 SIGTERM，默认行为是直接杀进程，
    // SQLite 的 WAL 可能来不及 checkpoint；而这个应用还有写库的 agent loop 在跑。
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();

    // 退出前把 WAL 并回主库，并关连接池。
    if let Err(e) = shutdown_db.close().await {
        eprintln!("⚠️ 关闭数据库连接失败：{e}");
    }
    println!("👋 已退出");
}

/// 等到 Ctrl+C 或 SIGTERM。
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("无法注册 Ctrl+C 信号处理器");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("无法注册 SIGTERM 信号处理器")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => println!("\n⏹ 收到 Ctrl+C，正在关闭…"),
        _ = terminate => println!("\n⏹ 收到 SIGTERM，正在关闭…"),
    }
}
