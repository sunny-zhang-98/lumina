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
mod pack;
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

async fn log_errors(req: Request, next: axum::middleware::Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let resp = next.run(req).await;

    let status = resp.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return resp;
    }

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

async fn frontend_handler(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    match serve_embedded(path) {
        Some(resp) => resp,
        None => match serve_embedded("index.html") {
            Some(resp) => resp,
            None => Response::builder()
                .status(404)
                .body(axum::body::Body::from("Not found"))
                .unwrap(),
        },
    }
}

fn serve_embedded(path: &str) -> Option<Response> {
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();

    if let Some(gz) = FrontendAssets::get(&format!("{path}.gz")) {
        return Some(
            Response::builder()
                .header("Content-Type", mime)
                .header("Content-Encoding", "gzip")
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

pub(crate) struct AppState {
    pub(crate) registry: tools::ToolRegistry,
    pub(crate) sea_db: sea_orm::DatabaseConnection,
    /// 已加载的 SOP。启动时扫一次 `<data_dir>/sops/`，之后只读内存。
    pub(crate) sops: Arc<sop::SopRegistry>,
    pub(crate) pending_notifies: Arc<std::sync::Mutex<HashMap<String, Arc<Notify>>>>,
    pub(crate) approvals: Arc<std::sync::Mutex<HashMap<String, crate::agent::ApprovalDecision>>>,
    pub(crate) runs: agent::hub::RunManager,
    pub(crate) staging: Arc<tools::shell::Staging>,
    pub(crate) model_resolver: Arc<tokio::sync::RwLock<config::ModelResolver>>,
    pub(crate) config_warning: Option<String>,
    pub(crate) plugins: Arc<plugins::PluginManager>,
    pub(crate) flow_state_tx: tokio::sync::broadcast::Sender<(Uuid, serde_json::Value)>,
    pub(crate) user_message_tx: tokio::sync::broadcast::Sender<UserMessageNotice>,
    pub(crate) sop_changed_tx: tokio::sync::broadcast::Sender<sop::SopChangedNotice>,
    pub(crate) plugin_register_token: Option<String>,
    pub(crate) max_output_ceiling: u32,
    /// 流程引擎（无状态推进 + 执行器注册表）。
    pub(crate) flow_engine: flow::FlowEngine,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UserMessageNotice {
    pub session_id: Uuid,
    pub message: serde_json::Value,
}

impl AppState {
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
            Default::default(),
            false,
        )
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────────────

/// 从 SOP 的某个 scene（情景模式）构造运行时配置。
///
/// scene 的能力 = 其 `uses` 引用的工具包/策略包 + 内联 `tools`。
/// prompt = SOP 人格 + scene 人格（若有）。
pub(crate) fn sop_config(state: &AppState, name: &str, scene_name: &str) -> Option<SopConfig> {
    use crate::agent::policy::{Chains, Policy};
    use crate::pack::spec::PolicyKind;

    let sop = state.sops.get(name)?;
    let scene = sop.scene(scene_name)?;

    let mut system_prompt = sop.spec.prompt.layout.clone();
    if let Some(p) = &scene.spec.persona {
        if !p.layout.trim().is_empty() {
            system_prompt.push_str("\n\n");
            system_prompt.push_str(&p.layout);
        }
    }

    let mut tool_auto_run: HashMap<String, bool> = HashMap::new();
    for pack_name in &scene.spec.uses.tools {
        if let Some(pack) = sop.packs.get_tool_pack(pack_name) {
            for (tool, def) in &pack.tools {
                tool_auto_run.insert(tool.clone(), def.auto_run);
            }
        }
    }
    for (tool, grant) in &scene.spec.tools {
        tool_auto_run.insert(tool.clone(), grant.auto_run);
    }

    let mut tool_policies: HashMap<String, Chains> = HashMap::new();
    let mut global_danger: Vec<Policy> = Vec::new();

    fn policy_to_agent(
        key: &str,
        def: &crate::pack::spec::PolicyDef,
        tool_policies: &mut HashMap<String, Chains>,
        global_danger: &mut Vec<Policy>,
    ) {
        let p = Policy {
            name: if def.name.trim().is_empty() {
                key.to_string()
            } else {
                def.name.clone()
            },
            tool: def.tool.clone(),
            kind: match def.kind {
                PolicyKind::Danger => "danger",
                PolicyKind::Blacklist => "blacklist",
                PolicyKind::Whitelist => "whitelist",
            }
            .to_string(),
            script: def.script.clone(),
        };
        match def.kind {
            PolicyKind::Danger => global_danger.push(p),
            PolicyKind::Blacklist => tool_policies
                .entry(def.tool.clone())
                .or_default()
                .blacklist
                .push(p),
            PolicyKind::Whitelist => tool_policies
                .entry(def.tool.clone())
                .or_default()
                .whitelist
                .push(p),
        }
    }

    for pack_name in &scene.spec.uses.policies {
        if let Some(pack) = sop.packs.get_policy_pack(pack_name) {
            for (pname, def) in &pack.policies {
                policy_to_agent(pname, def, &mut tool_policies, &mut global_danger);
            }
        }
    }
    for grant in scene.spec.tools.values() {
        for pref in &grant.policies {
            if let Some((pack_name, pname)) = pref.split_once('/') {
                if let Some(pack) = sop.packs.get_policy_pack(pack_name) {
                    if let Some(def) = pack.policies.get(pname) {
                        policy_to_agent(pname, def, &mut tool_policies, &mut global_danger);
                    }
                }
            }
        }
    }

    Some(SopConfig {
        system_prompt,
        tool_auto_run,
        tool_policies,
        global_danger,
        default_model_id: sop.spec.default_model.clone(),
        mode_id: None,
        meta_tools: sop.spec.meta_tools,
        enable_invoke: sop.spec.enable_invoke,
        enable_request: sop.spec.enable_request,
    })
}

// ── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let config_path = config::config_path();
    let (runtime_config, config_warning) = config::load_or_init_runtime(&config_path);
    if let Some(w) = &config_warning {
        eprintln!("⚠️ {w}");
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("sqlx=debug"))
        .init();

    let sea_db = db::connect().await;
    let shutdown_db = sea_db.clone();
    db::run_migrations(&sea_db).await;
    println!("✅ 数据库已连接，migration 完成");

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

        let (reg, report) = sop::SopRegistry::load_from(&root);
        let mut ok = 0;
        for entry in &report {
            match entry.loaded() {
                Some(s) => {
                    ok += 1;
                    println!(
                        "   · SOP `{}`：{} 个 scene",
                        s.spec.name,
                        s.scene_order.len()
                    );
                }
                None => eprintln!("⚠️ SOP 加载失败：{}", entry.failure().unwrap()),
            }
        }
        println!("✅ 已加载 {ok} 份 SOP");
        Arc::new(reg)
    };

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

    let registry = tools::create_registry(&sea_db, &sops);
    println!("🔧 内置工具 {} 个", registry.len());

    let plugin_manager = Arc::new(plugins::PluginManager::new(
        registry.clone(),
        sea_db.clone(),
    ));

    let plugin_register_token = (!runtime_config.plugin_register_token.is_empty())
        .then(|| runtime_config.plugin_register_token.clone());
    if plugin_register_token.is_none() {
        println!("ℹ️ 未设置 PLUGIN_REGISTER_TOKEN，插件接入不校验令牌");
    }

    let max_output_ceiling = std::env::var("LLM_MAX_OUTPUT_TOKENS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(32_768);

    let flow_state_tx = tokio::sync::broadcast::channel(64).0;
    let user_message_tx = tokio::sync::broadcast::channel(128).0;
    let sop_changed_tx = tokio::sync::broadcast::channel(64).0;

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

    if let Err(e) = sop::watch::spawn(state.sops.clone(), state.sop_changed_tx.clone(), {
        let registry = state.registry.clone();
        let sops = state.sops.clone();
        move |name: &str| {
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
        .route("/api/flows/next", axum::routing::post(api::flows::next))
        .route(
            "/api/flows/input",
            axum::routing::post(api::flows::submit_input),
        )
        .route(
            "/api/flows/enter",
            axum::routing::post(api::flows::enter_scene),
        )
        .route("/api/flows/state/{session_id}", get(api::flows::flow_state))
        .route("/api/ws", get(api::ws::agent_ws))
        .route("/api/preview", get(api::chat::tool_preview))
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
        .route(
            "/api/sops/{name}/meta",
            axum::routing::patch(api::sops::patch_meta),
        )
        .route(
            "/api/scenes",
            get(api::scenes::list_sops),
        )
        .route(
            "/api/scenes/{sop}",
            get(api::scenes::list_scenes),
        )
        .route(
            "/api/scenes/{sop}/{scene}",
            get(api::scenes::get_scene)
                .put(api::scenes::put_scene)
                .delete(api::scenes::delete_scene),
        )
        .route("/api/packs", get(api::packs::list_packs))
        .route(
            "/api/packs/{scope}/{kind}/{name}",
            get(api::packs::get_pack)
                .put(api::packs::put_pack)
                .delete(api::packs::delete_pack),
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
        .route("/api/fs/list", get(api::fs::list_dirs))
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
        .route("/api/asr/{*rest}", axum::routing::any(api::asr::proxy))
        .route("/api/asr", axum::routing::any(api::asr::proxy))
        .layer(cors)
        .layer(axum::middleware::from_fn(log_errors))
        .with_state(state.clone())
        .fallback(frontend_handler);

    let port: u16 = runtime_config.port;
    let host = runtime_config.host.clone();
    let addr = format!("{host}:{port}");
    println!("🚀 Lumina 服务启动: http://{addr}");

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

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();

    if let Err(e) = shutdown_db.close().await {
        eprintln!("⚠️ 关闭数据库连接失败：{e}");
    }
    println!("👋 已退出");
}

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
