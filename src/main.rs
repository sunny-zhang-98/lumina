mod agent;
mod api;
mod assets;
mod config;
mod db;
mod experience_api;
mod experience_graph_api;
mod flow;
mod migration;
mod models;
mod plugins;
mod repositories;
mod sop;
mod tools;

use axum::{
    extract::Request,
    response::Response,
    routing::{get, patch, post, put},
    Router,
};
use models::agent_types::SopConfig;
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
    let bytes = axum::body::to_bytes(body, 64 * 1024)
        .await
        .unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    eprintln!("❌ {method} {path} -> {status}: {text}");
    Response::from_parts(parts, axum::body::Body::from(bytes))
}

// ── 前端静态文件嵌入 ─────────────────────────────────────────────────────

#[derive(RustEmbed)]
#[folder = "frontend/dist"]
struct FrontendAssets;

/// 为嵌入的前端文件提供 axum handler
///
/// 前端构建时由 `vite-plugin-compression2` 为文本资源（js/css/html/svg/json）
/// 生成了 `.gz` 副本。这里**优先取 `.gz`**，并带上 `Content-Encoding: gzip`
/// —— 浏览器看到该头会自动解压，对页面代码完全透明。
/// 图片/字体没有 `.gz`，走原文件分支。
async fn frontend_handler(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match serve_embedded(path) {
        Some(resp) => resp,
        None => {
            // SPA fallback: 所有不认识的路由返回 index.html
            match serve_embedded("index.html") {
                Some(resp) => resp,
                None => Response::builder()
                    .status(404)
                    .body(axum::body::Body::from("Not found"))
                    .unwrap(),
            }
        }
    }
}

/// 按路径取嵌入资源。
///
/// 构建时凡生成了 `.gz` 的原始文件都已被删除（见 `frontend/vite.config.ts`
/// 的 `dropOriginalsWithGz`），所以这里只有两条路：
/// - 有 `<path>.gz`：发压缩字节并标记 `Content-Encoding: gzip`；
/// - 没有（图片、字体等未压缩资源）：发原始字节。
///
/// `path` 是**未压缩**的原始路径（如 `assets/index-xxx.js`），
/// 用于推导 Content-Type。
fn serve_embedded(path: &str) -> Option<Response> {
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();

    if let Some(gz) = FrontendAssets::get(&format!("{path}.gz")) {
        return Some(
            Response::builder()
                .header("Content-Type", mime)
                .header("Content-Encoding", "gzip")
                // 内容由构建产物决定，但编码依赖客户端能力，必须标 Vary
                .header("Vary", "Accept-Encoding")
                .body(axum::body::Body::from(gz.data))
                .unwrap(),
        );
    }

    let file = FrontendAssets::get(path)?;
    Some(
        Response::builder()
            .header("Content-Type", mime)
            .body(axum::body::Body::from(file.data))
            .unwrap(),
    )
}

// ── 应用全局状态 ──────────────────────────────────────────────────────────
// 所有 handler 通过 Axum State 共享这些资源

pub(crate) struct AppState {
    pub(crate) registry: tools::ToolRegistry,
    /// 唯一的数据库句柄（SeaORM）。
    pub(crate) sea_db: sea_orm::DatabaseConnection,
    /// 已加载的 SOP。启动时扫一次 `<data_dir>/sops/`，之后只读内存。
    pub(crate) sops: Arc<sop::SopRegistry>,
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
    /// 文件工具的预览暂存区：`tool_use_id` → 当时算出的变更。
    ///
    /// **全进程一份**：`tool_use_id` 本来就全局唯一（uuid），按会话分表只会多一层
    /// 查找键。写工具的 `plan` 存进去，审批通过后 `execute` 取回同一份 —— 中间隔着
    /// 一次用户点击，所以它不能是「每次执行新建一个」。
    pub(crate) staging: Arc<tools::shell::Staging>,
    /// 模型提供商解析器。可热替换：设置页保存后直接换里面的值，不必重启。
    pub(crate) model_resolver: Arc<tokio::sync::RwLock<config::ModelResolver>>,
    /// 启动时配置文件的告警（格式错、已备份重建等），前端顶部弹一提示。
    pub(crate) config_warning: Option<String>,
    /// 外部插件管理器（与 `registry` 共享同一份工具注册表）
    pub(crate) plugins: Arc<plugins::PluginManager>,
    /// 流程运行态变更广播：`(session_id, flow_state_json)`。
    ///
    /// 节点切换 / 流程结束都推一次，前端直接替换本地 `flowState`，摆脱轮询。
    pub(crate) flow_state_tx: tokio::sync::broadcast::Sender<(Uuid, serde_json::Value)>,
    /// 新落库的用户消息广播：`(session_id, role_id, message_json)`。
    ///
    /// 前端自己发消息时会乐观插入气泡，但**流程发指令**没有点击动作 ——
    /// 后端直接以 user 身份落库，前端只能靠这条事件才知道冒出了一句用户话。
    pub(crate) user_message_tx: tokio::sync::broadcast::Sender<UserMessageNotice>,
    /// SOP 文件被外部改动 / 删除的广播。
    ///
    /// 目录是共享的，外部编辑器随时能改 `sop.yaml`。改了之后由 `sop::watch`
    /// 把新内容推进内存索引，同时发这条，前端据此决定是「自动同步」还是
    /// 「弹三选一」（正改着、有未保存改动时不能替用户选）。
    pub(crate) sop_changed_tx: tokio::sync::broadcast::Sender<sop::SopChangedNotice>,
    /// 插件注册接口的 Bearer 令牌。为 None 时注册接口整体禁用。
    pub(crate) plugin_register_token: Option<String>,
    /// provider 允许的输出上限，用来钳制信任度档位（`LLM_MAX_OUTPUT_TOKENS`）。
    ///
    /// 默认 32768 —— DeepSeek 没公开 `max_tokens` 上限，所以顶档在实测前
    /// 应当是惰性的。见 `crate::models::trust` 的模块文档。
    pub(crate) max_output_ceiling: u32,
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
    /// **只写数据库**，不存内存副本。工作模式只影响 `tool.invoke` 这条路径的放行，
    /// 不碰 prompt、不碰工具集。以前内存里也存一份，重启后那份是空的 ——
    /// 界面显示的「当前模式」就退回默认，跟库里实际的值对不上。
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
        .map_err(|e| e.to_string())
    }

    /// 工具视角的只读快照 —— **不经 agent loop** 的入口（工具预览、流程节点直调）用它。
    ///
    /// 存在的理由：`ToolContext::new` 要六个参数，以前 chat / flow 两处各手填一遍，
    /// 漏填一处就变成「工具报没有工作目录」，而错误现场离漏填的地方很远。
    /// loop 内部走的是 `agent::RunEnv::tool_context`，同一个构造函数。
    ///
    /// 工作目录由调用方先与库对齐（`runs.live(...).await`）。
    ///
    /// 同步取：拿不到就是调用方漏了那一步对齐。
    pub(crate) fn tool_context(&self, session_id: Uuid, tool_use_id: &str) -> tools::ToolContext {
        let live = self
            .runs
            .sessions
            .get(session_id)
            .expect("AppState::tool_context：调用方必须先 runs.live() 读齐会话状态");
        tools::ToolContext::new(
            session_id.to_string(),
            tool_use_id,
            live,
            Arc::clone(&self.staging),
            self.registry.clone(),
            // 预览 / 流程直调都不经元工具，授权表用不上。
            Default::default(),
            // 这两个入口不跑 LLM，也就无所谓模型能力 —— 按不支持处理，
            // 让读图工具退化成文字说明而不是产出一张没人用的图。
            false,
        )
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────────────

/// 从 SOP 构造运行时配置（prompt / 工具放行 / 默认模式 / 模型）。
///
/// 每次现建，不做缓存 —— SOP 在内存里，读取就是几次 HashMap 查找，
/// 比维护一份带失效逻辑的缓存更省心。
pub(crate) fn sop_config(state: &AppState, name: &str) -> Option<SopConfig> {
    let sop = state.sops.get(name)?;

    // 工具放行开关：`fs.read_file: { auto_run: true }` → name → bool
    let tool_auto_run: std::collections::HashMap<String, bool> = sop
        .spec
        .tools
        .iter()
        .map(|(k, v)| (k.clone(), v.auto_run))
        .collect();

    Some(SopConfig {
        system_prompt: sop.spec.prompt.layout.clone(),
        tool_auto_run,
        // 策略链按模式走（见 `agent::load_mode`），顶层这里留空。
        tool_policies: Default::default(),
        // 全局危险策略在 `load_mode` 里统一取（那是安全底线，不属于某份 SOP）。
        global_danger: Vec::new(),
        default_model_id: sop.spec.default_model.clone(),
        mode_id: sop.spec.default_mode,
        meta_tools: sop.spec.meta_tools,
        enable_invoke: sop.spec.enable_invoke,
        enable_request: sop.spec.enable_request,
    })
}

// ── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    // 运行时配置：从数据目录的 config.yaml 读，仅启动时读一次。
    // config.yaml 是唯一配置源，不走环境变量（除 DATA_DIR_ENV 定位数据目录）。
    let config_path = config::config_path();
    let (runtime_config, config_warning) = config::load_or_init_runtime(&config_path);
    if let Some(w) = &config_warning {
        eprintln!("⚠️ {w}");
    }

    // 初始化日志后端：把 sqlx / sea-orm 的 SQL 日志（含参数）打到 stderr。
    // 默认只开 sqlx=debug，避免泛滥；想全开用 RUST_LOG=debug。
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("sqlx=debug"))
        .init();

    // Database：只有 SQLite，位置固定在数据目录的 lumina.db。
    let sea_db = db::connect().await;
    // 留一份给退出时关连接池用（`DatabaseConnection` 是 Arc，clone 很轻）。
    let shutdown_db = sea_db.clone();
    db::run_migrations(&sea_db).await;
    println!("✅ 数据库已连接，migration 完成");

    // 内置 SOP：首次启动铺样例到 <data_dir>/sops/。只补缺，不覆盖用户改动。
    //
    // 根目录**只算一次**（`config::data_dir()` 里有开发模式的分支，别处再算会不一致），
    // 之后一律用 `state.sops.root()`。
    let sops = {
        let root = sop::load::default_root();
        let installed = sop::builtin::ensure_seeded(&root);
        if installed.is_empty() {
            println!("✅ SOP 目录就绪: {}", root.display());
        } else {
            println!(
                "✅ 已安装内置 SOP {} 份到 {}: {}",
                installed.len(),
                root.display(),
                installed.join(", ")
            );
        }

        // 扫一遍装进内存，之后读路径不再碰磁盘。
        let (reg, report) = sop::SopRegistry::load_from(&root);
        let mut ok = 0;
        for entry in &report {
            match entry.loaded() {
                Some(s) => {
                    ok += 1;
                    println!("   · SOP `{}`：{} 个节点", s.spec.name, s.order.len());
                }
                None => eprintln!("⚠️ SOP 加载失败：{}", entry.failure().unwrap()),
            }
        }
        println!("✅ 已加载 {ok} 份 SOP");
        Arc::new(reg)
    };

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

    // 内置工具注册表。PluginManager 拿到它的克隆，二者共享同一份内部状态。
    // 组合工具（`lua.*`）也在这步注册 —— 它们的脚本住在各份 SOP 的 `scripts` 里。
    let registry = tools::create_registry(&sea_db, &sops);
    // 启动时把装进来的工具数打出来 —— 内置工具**不该**是 0，
    // 之前排查「本机工具不见了」时最费时间的一步就是要先确定这一点。
    println!("🔧 内置工具 {} 个", registry.len());

    let plugin_manager = Arc::new(plugins::PluginManager::new(
        registry.clone(),
        sea_db.clone(),
    ));

    // 启动时**不做**任何插件恢复：工具来自活连接，没有可恢复的东西。
    // 插件重连即恢复，从库里的清单凭空重建工具只会造一个假的「在线」。

    // 插件接入的令牌。未设置则整个插件接入禁用（安全默认）
    let plugin_register_token = (!runtime_config.plugin_register_token.is_empty())
        .then(|| runtime_config.plugin_register_token.clone());
    if plugin_register_token.is_none() {
        println!("ℹ️ 未设置 PLUGIN_REGISTER_TOKEN，插件接入不校验令牌");
    }

    // provider 的输出上限。DeepSeek 没公开这个值，所以默认取一个保守的 32768：
    // 顶档在实测前是惰性的，宁可它暂时等价于第 4 档，也不拿一个可能 400 的
    // max_tokens 去赌对话能跑通。抬高前先跑 `models::trust` 文档里的探针。
    let max_output_ceiling = std::env::var("LLM_MAX_OUTPUT_TOKENS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(32_768);

    // 流程状态广播：同上是「最新值」语义，容量小即可。
    let flow_state_tx = tokio::sync::broadcast::channel(64).0;
    // 用户消息广播：容量稍大，指令密集的流程别丢帧。
    let user_message_tx = tokio::sync::broadcast::channel(128).0;
    // SOP 变更广播。改动频率极低，64 绰绰有余。
    let sop_changed_tx = tokio::sync::broadcast::channel(64).0;

    // 全进程唯一一份会话运行时状态表：run 和 flow 都挂在同一个 Holder 上。

    let state = Arc::new(AppState {
        registry,
        sea_db,
        sops,
        pending_notifies: Arc::new(std::sync::Mutex::new(HashMap::new())),
        approvals: Arc::new(std::sync::Mutex::new(HashMap::new())),
        runs: agent::hub::RunManager::with_sessions(agent::hub::SessionTable::new()),
        staging: Arc::new(tools::shell::Staging::default()),
        model_resolver,
        config_warning,
        plugins: plugin_manager,
        flow_state_tx,
        user_message_tx,
        sop_changed_tx,
        plugin_register_token,
        max_output_ceiling,
        flow_engine: flow::FlowEngine::new(),
    });

    // 盯住 SOP 目录：外部编辑器改了 `sop.yaml`，把新内容推回内存并通知前端。
    //
    // 必须放在「内置 SOP 已铺好、注册表已加载」之后 —— 否则启动时 `ensure_seeded`
    // 那批写盘会先炸出一串事件，白跑几轮重载。
    //
    // 监听起不来不算致命：接口每次现扫盘，读写都不受影响，只是内存快照要等
    // 手动 `POST /api/sops/reload` 才更新。所以这里只告警，不中断启动。
    if let Err(e) = sop::watch::spawn(state.sops.clone(), state.sop_changed_tx.clone(), {
        let registry = state.registry.clone();
        let sops = state.sops.clone();
        move |name: &str| {
            // 脚本可能被删了：先摘掉这份 SOP 名下所有 `lua.*`，
            // 再按新内容重新注册，避免删掉的工具留在 registry 里。
            let gone: Vec<String> = registry
                .all_names()
                .into_iter()
                .filter(|n| n.starts_with("lua."))
                .filter(|n| {
                    sops.get(name)
                        .is_some_and(|s| !s.spec.scripts.contains_key(&n["lua.".len()..]))
                })
                .collect();
            for n in gone {
                registry.unregister(&n);
            }
            if let Some(sop) = sops.get(name) {
                tools::luatool::sync_spec(&registry, &sops, &sop.spec);
            }
        }
    }) {
        eprintln!("⚠️ SOP 文件监听未启用（外部改动需手动 POST /api/sops/reload）: {e}");
    }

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
        .route(
            "/api/chat/message",
            axum::routing::post(api::chat::post_message),
        )
        .route("/api/chat/stream", get(api::chat::chat_stream))
        .route(
            "/api/chat/approve",
            axum::routing::post(api::chat::approve_tool),
        )
        .route("/api/chat/abort", axum::routing::post(api::chat::abort_run))
        // 流程存 SOP 文件里：整张图的读写走 /api/sops/{name}，这里只留运行时。
        .route("/api/flows/next", axum::routing::post(api::flows::next))
        .route("/api/flows/route", axum::routing::post(api::flows::route))
        .route(
            "/api/flows/input",
            axum::routing::post(api::flows::submit_input),
        )
        .route("/api/flows/state/{session_id}", get(api::flows::flow_state))
        .route("/api/ws", get(api::ws::agent_ws))
        .route("/api/preview", get(api::chat::tool_preview))
        // 图片素材：上传后拿 asset_id，随消息一起 POST /api/chat/message。
        .route(
            "/api/assets",
            axum::routing::post(api::assets::upload).layer(axum::extract::DefaultBodyLimit::max(
                10 * 1024 * 1024,
            )),
        )
        .route("/api/assets/{id}", get(api::assets::get_asset))
        .route("/api/tools", get(api::tools::list_tools))
        .route("/api/tools/run", axum::routing::post(api::tools::run_tool))
        .route("/api/tools/suggest", get(api::tools::suggest_tools))
        .route("/api/plugins", get(api::plugins::list_plugins))
        .route(
            "/api/plugins/{plugin_id}",
            axum::routing::delete(api::plugins::forget_plugin),
        )
        .route("/api/plugin-ws", get(api::plugins::plugin_ws))
        .route(
            "/api/instructions",
            get(api::instructions::list).post(api::instructions::create),
        )
        .route("/api/instructions/suggest", get(api::instructions::suggest))
        .route(
            "/api/instructions/{id}",
            patch(api::instructions::update).delete(api::instructions::remove),
        )
        .route(
            "/api/instructions/{id}/use",
            axum::routing::post(api::instructions::touch),
        )
        .route("/api/sops", get(api::sops::list_sops))
        .route("/api/sops/reload", post(api::sops::reload_sops))
        .route(
            "/api/sops/{name}",
            get(api::sops::get_sop)
                .put(api::sops::save_sop)
                .delete(api::sops::delete_sop),
        )
        // 专用写接口：每个编辑面只改自己那段，避免「保存 A 把 B 抹了」。
        .route(
            "/api/sops/{name}/meta",
            axum::routing::patch(api::sops::patch_meta),
        )
        .route(
            "/api/sops/{name}/modes/{mode_id}",
            axum::routing::patch(api::sops::patch_mode),
        )
        .route(
            "/api/sops/{name}/policies",
            axum::routing::patch(api::sops::patch_policies),
        )
        .route(
            "/api/sops/{name}/apply-after",
            axum::routing::post(api::sops::apply_after),
        )
        .route(
            "/api/sops/{name}/nodes/{node_id}",
            axum::routing::patch(api::sops::rename_node),
        )
        .route(
            "/api/lua-tools",
            get(api::lua_tools::list).post(api::lua_tools::create),
        )
        .route(
            "/api/lua-tools/{name}",
            put(api::lua_tools::update).delete(api::lua_tools::delete),
        )
        .route(
            "/api/sessions",
            get(api::sessions::list_sessions).post(api::sessions::create_session),
        )
        .route(
            "/api/sessions/{id}",
            get(api::sessions::get_session).delete(api::sessions::delete_session),
        )
        .route(
            "/api/sessions/{id}/trust-level",
            put(api::sessions::set_trust_level),
        )
        .route(
            "/api/sessions/{id}/workspace-root",
            put(api::sessions::set_workspace_root),
        )
        .route("/api/sessions/{id}/live", patch(api::sessions::set_live))
        // 选工作目录用的只读目录浏览。**不受会话沙箱限制** —— 选目录的时候
        // 恰恰还没有目录。详见 `api/fs.rs` 的模块头。
        .route("/api/fs/list", get(api::fs::list_dirs))
        // 同一套「不受沙箱限制」的只读通路，给选目录弹层顶部的「最近使用」用。
        .route("/api/fs/recent", get(api::fs::recent_dirs))
        .route(
            "/api/sessions/{id}/turns",
            get(api::sessions::list_session_turns),
        )
        .route(
            "/api/sessions/{id}/context-tokens",
            get(api::actions::session_context_tokens),
        )
        .route(
            "/api/messages/actions",
            put(api::actions::set_message_actions),
        )
        .route(
            "/api/messages/{id}/action",
            put(api::actions::set_message_action),
        )
        .route("/api/sessions/{id}/windows", put(api::actions::set_windows))
        .route(
            "/api/sessions/{id}/branches",
            get(api::branches::list_branches).post(api::branches::create_branch),
        )
        .route(
            "/api/sessions/{id}/active-branch",
            put(api::branches::set_active_branch),
        )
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
        .route(
            "/api/exp/tags/{id}",
            axum::routing::delete(experience_api::delete_tag),
        )
        .route("/api/exp/search", get(experience_api::search))
        .route(
            "/api/exp/conclusions",
            get(experience_api::list_conclusions).post(experience_api::add_conclusion),
        )
        .route(
            "/api/exp/conclusions/{id}",
            get(experience_api::conclusion_detail)
                .put(experience_api::edit_conclusion)
                .delete(experience_api::delete_conclusion),
        )
        .route(
            "/api/exp/conclusions/{id}/status",
            axum::routing::post(experience_api::conclusion_status),
        )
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
            "/api/exp/goals/ready",
            get(experience_graph_api::goals_ready),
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
    println!("🚀 Lumina 服务启动: http://{addr}");

    // 启动后自动打开浏览器。`LUMINA_OPEN_BROWSER=0` 关闭 —— 容器 / 无头环境
    // 不该尝试拉起浏览器（Dockerfile 里已经设了这个变量）。
    //
    // 访问地址用 host 换算：绑 `0.0.0.0` / `::` 时浏览器要连 `127.0.0.1`，
    // 原样打开 0.0.0.0 在部分系统上打不开。
    if std::env::var("LUMINA_OPEN_BROWSER").map(|v| v != "0").unwrap_or(true) {
        let reachable_host = if host == "0.0.0.0" || host == "::" {
            "127.0.0.1"
        } else {
            host.as_str()
        };
        let browser_url = format!("http://{reachable_host}:{port}");
        if let Err(e) = open::that(&browser_url) {
            eprintln!("⚠️ 打开浏览器失败（{browser_url}）：{e}");
        }
    }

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
