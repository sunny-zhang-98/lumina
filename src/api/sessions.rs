use crate::agent::{self, turn_overviews};
use crate::models;
use crate::repositories::session::{MessageRepository, SessionRepository};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub(crate) struct CreateSessionBody {
    /// 绑定的 SOP 名字。缺省 = 纯对话会话，不挂流程。
    sop_name: Option<String>,
    /// 用户自填的会话标题。缺省 = 留空，等第一条消息自动补。
    title: Option<String>,
    /// 建会话时顺手定下的工作目录。缺省 / 空串 = 不设 → 本机工具不可用。
    /// 放在这里是因为「建完第一轮就调工具」是常见用法，忘了选会让整轮工具全废。
    workspace_root: Option<String>,
}

/// 校验工作目录：只判存在性，**不 canonicalize** —— 存的就是用户原样输入的
/// 路径，沙箱每次调用时自己 canonicalize，符号链接改了指向下次就跟着变。
fn ensure_dir(root: &str) -> Result<(), String> {
    if root.trim().is_empty() {
        return Err("工作目录不能是空字符串（不设目录请直接不传）".to_string());
    }
    if !std::path::Path::new(root).is_dir() {
        return Err(format!("`{root}` 不是一个存在的目录"));
    }
    Ok(())
}

/// GET /api/sessions
pub(crate) async fn list_sessions(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<models::session::SessionListItem>>, String> {
    let mut items = SessionRepository::list_with_stats(&state.sea_db)
        .await
        .map_err(|e| format!("db: {e}"))?;

    // 列表要显示 SOP 的「正经名字」（`title`），会话表里只存了 `sop_name`。
    // 名字是文件里的东西，DB 查不到，只能到注册表配一次。
    // SOP 已删 / 加载失败时留 `None`，前端回落到 `sop_name`。
    for it in &mut items {
        if let Some(name) = &it.session.sop_name {
            it.sop_title = state
                .sops
                .get(name)
                .and_then(|s| s.spec.title.clone())
                .filter(|t| !t.trim().is_empty());
        }
        // 内存态：只看不建（`get` 不是 `load_or_create`，别为了列表把库全查一遍）。
        // running 优先 —— 能跑说明必然已在 live 里。
        it.state = if state.runs.get(&it.session.id).is_some() {
            Some("running")
        } else if state.runs.sessions.get(it.session.id).is_some() {
            Some("live")
        } else {
            None
        };
    }

    Ok(Json(items))
}

/// `GET /api/sessions/:id` 的查询参数。
#[derive(Debug, Deserialize)]
pub(crate) struct SessionQuery {
    /// 要哪一份消息：
    /// - `full`（缺省）：当前分支的全部原始消息，前端画聊天区；
    /// - `context`：喂 LLM 的那份 —— 就是 `render_messages` 的产物，
    ///   与真正进上下文的内容是**同一次调用、同一份代码**，不会走样。
    view: Option<String>,
}

/// GET /api/sessions/:id
pub(crate) async fn get_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Query(q): Query<SessionQuery>,
) -> Result<Json<serde_json::Value>, String> {
    let session = SessionRepository::find_by_id(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "Session not found".to_string())?;

    // 带上 scene：前端画分隔线要用，`view=context` 时也要靠它扫描场景标记。
    let msgs = MessageRepository::find_path(&state.sea_db, id, session.active_branch_id, true)
        .await
        .map_err(|e| format!("db: {e}"))?;

    // `view=context` → 走 `render_messages`（真喂 LLM 的同一份），
    // 其余情况原样返回全部消息。
    let messages = match q.view.as_deref() {
        Some("context") => crate::agent::render_messages(
            &msgs,
            session.win_from,
            session.win_summarize,
            &state.registry,
        ),
        _ => msgs,
    };

    // 实时开关：内存态，会话没有 run 时也会被创建，所以这里总能拿到
    let live = state.runs.live(&id, &state).await;

    // `null` = 用户没表过态，跟随 [`trust::DEFAULT_LEVEL`]
    let trust_level = SessionRepository::trust_level(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?;

    Ok(Json(serde_json::json!({
        "session": session,
        "messages": messages,
        "trust_level": trust_level,
        // 工作目录是**持久属性**（`sessions.workspace_root`），不算实时开关 ——
        // 它决定本机工具能不能用，重启丢了会让用户第二天打开就发现文件工具全废。
        "workspace_root": SessionRepository::workspace_root(&state.sea_db, id)
            .await
            .map_err(|e| format!("db: {e}"))?,
        // 实时开关只活在内存里，刷新页面要靠它恢复
        "live": {
            "thinking": live.thinking(),
            "model_id": *live.model_id.read().unwrap(),
            "sop_name": *live.sop_name.read().unwrap(),
            // 工作模式存在库里（不在内存），进程重启也不会丢。
            "mode_id": SessionRepository::mode_id(&state.sea_db, id)
                .await
                .map_err(|e| format!("db: {e}"))?,
        },
        // 实例绑定只活在内存里，所以这里读的是当前的运行时事实
        "plugin_bindings": state.plugins.bindings().bindings_of(&id.to_string()),
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct LiveBody {
    /// 任意子集：只改传了的，没传的不动。
    thinking: Option<bool>,
    model_id: Option<String>,
    /// 工作模式（放行策略）。`null` = 明确清空，退回「不放行任何间接调用」。
    mode_id: Option<Option<String>>,
}

/// PATCH /api/sessions/:id/live — 会话级实时开关，改完**立即生效**。
///
/// 存在内存里（`RunManager::live`），不落库：它描述的是「这个会话此刻怎么跑」，
/// 重启后回到默认值是可接受的。
///
/// **没有 `role_id` 了**：角色即流，进入会话后就定了，不再允许中途换。
pub(crate) async fn set_live(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<LiveBody>,
) -> Result<Json<serde_json::Value>, String> {
    let live = state.runs.live(&id, &state).await;
    if let Some(v) = body.thinking {
        live.thinking.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(v) = body.model_id {
        *live.model_id.write().unwrap() = Some(v);
    }
    if let Some(v) = body.mode_id {
        let parsed = v
            .map(|s| Uuid::parse_str(&s).map_err(|_| format!("invalid mode_id: {s}")))
            .transpose()?;
        // 工作模式只存库里，不存内存副本 —— 内存那份重启就没了，
        // 界面和实际生效的模式会对不上。
        crate::repositories::session::SessionRepository::set_mode(&state.sea_db, id, parsed)
            .await
            .map_err(|e| format!("db: {e}"))?;
        // **先 load 保证 sop_name 已从库读齐，再解析出新模式，最后写回内存** ——
        // 和 `SwitchModeExecutor` 同一条路径，否则「切完立即生效」是假的：
        // 裁决每轮读 `live.mode()`（`agent/round_policy.rs::load`），只写库那一份
        // 要等下次 `load_state` 才被读进来。内存那份也要一起刷新，否则同一进程内
        // 下一次工具调用仍按旧模式放行。
        live.load_state(&state).await;
    }
    Ok(Json(serde_json::json!({
        "ok": true,
        "thinking": live.thinking(),
        "model_id": *live.model_id.read().unwrap(),
        "sop_name": *live.sop_name.read().unwrap(),
        "mode_id": SessionRepository::mode_id(&state.sea_db, id)
            .await
            .map_err(|e| format!("db: {e}"))?,
    })))
}

/// PUT /api/sessions/:id/workspace-root — 设置本会话的工作目录。
///
/// 请求体就是一个字符串（`null` = 清空）。工作目录是**持久属性**（落到
/// `sessions.workspace_root`），不是会话级实时开关，所以单独一条接口，
/// 不走 `PATCH /live`。
pub(crate) async fn set_workspace_root(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(root): Json<Option<String>>,
) -> Result<Json<serde_json::Value>, String> {
    // 设成 none 之前先确认它真是一个目录 —— 填错了就让本机工具全部失效，
    // 而且失效原因会以「没有工作目录」的形式出现在模型那边，很难查。
    // 清空（None）不需要校验。
    if let Some(p) = &root {
        ensure_dir(p)?;
    }
    SessionRepository::set_workspace_root(&state.sea_db, id, root.clone())
        .await
        .map_err(|e| format!("db: {e}"))?;
    // 内存那份由 `runs.live()` 缓存，同步刷新，让同一进程内下一次工具调用
    // 立即生效，不必等重新加载会话。
    let live = state.runs.live(&id, &state).await;
    *live.workspace_root.write().unwrap() = root.clone();
    Ok(Json(serde_json::json!({
        "ok": true,
        "workspace_root": root,
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct TrustLevelBody {
    /// `null` / 缺省 = 恢复默认档（不是「第 1 档」）
    level: Option<u8>,
}

/// PUT /api/sessions/:id/trust-level — 设置会话级信任度覆盖。
///
/// 只影响**下一次**对话：本轮的两个 token 上限在开流时就已经定死并烘进了
/// `thinking` / `AnthropicRequest`，半途换档只会让模型前后拿到的约束不一致。
/// 与状态勾选同一规则。
pub(crate) async fn set_trust_level(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<TrustLevelBody>,
) -> Result<Json<serde_json::Value>, String> {
    // 越界的档位在 `trust::resolve` 里也会被回落到默认档，但写库前先拦一道，
    // 免得脏数据留在 DB 里让 `get_session` 回一个前端画不出来的档位。
    if let Some(level) = body.level {
        if !(1..=5).contains(&level) {
            return Err(format!("信任度档位必须在 1..=5，收到 {level}"));
        }
    }
    SessionRepository::set_trust_level(&state.sea_db, id, body.level.map(i16::from))
        .await
        .map_err(|e| format!("db: {e}"))?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "trust_level": body.level,
    })))
}

/// GET /api/sessions/:id/turns — 会话的轮概览（每轮的工具数与 token 合计）
pub(crate) async fn list_session_turns(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<agent::SceneOverview>>, String> {
    let branch = SessionRepository::active_branch(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let msgs = MessageRepository::find_path(&state.sea_db, id, branch, true)
        .await
        .map_err(|e| format!("db: {e}"))?;
    let session = SessionRepository::find_by_id(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?
        .ok_or_else(|| "Session not found".to_string())?;
    Ok(Json(turn_overviews(&msgs, session.win_from, session.win_summarize)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PluginBindingBody {
    plugin_id: String,
    /// `null` / 缺省 = 清掉绑定，交回系统自动决定（面板上的「自动」）。
    ///
    /// 注意「清掉绑定」**不等于**「这个插件不能用了」：只剩一个实例在线时
    /// `BindingTable::resolve` 照样会用它。两者的区别只是「用户明确选过没有」。
    instance_id: Option<String>,
}

/// PUT /api/sessions/:id/plugin-bindings — 设置本会话在某个插件上操作哪个实例。
///
/// 绑定**只活在内存里**（理由见 [`plugins::binding`]）：它指向的是「一条活着的
/// WebSocket」，落库只会留下一份指向已消失实例的记录。
///
/// # 为什么离线实例要拒绝（409）而不是「写进去让 resolve 兜底」
///
/// `resolve` 的规则 3 是「恰好一个实例在线就自动用它」，**并且会覆盖失效的绑定**。
/// 所以接受一个指向离线实例的绑定不会降级成「绑定大声失败」，而是**服务端静默改用
/// 另一个实例**：面板显示 `tab-1`、下一轮实际操作 `tab-2`。必须在这里拒绝，才能
/// 保住「表里每条绑定在写入时都指向活实例」这个不变量，面板的显示才可信。
///
/// （实例也可能在这行代码之后的一毫秒内掉线 —— 那个race 躲不掉，由 `resolve`
/// 负责。这里挡的是**面板列表已经过期了几分钟**这个常见情况，而 409 正好告诉
/// 用户去刷新。）
pub(crate) async fn set_plugin_binding(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<PluginBindingBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    // 会话必须真的存在。`state_selection` 那边是 UPDATE 0 行也返回成功，
    // 新端点不继承这个毛病：404 让前端知道该重新加载会话。
    SessionRepository::find_by_id(&state.sea_db, id)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("db: {e}")))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "会话不存在".to_string()))?;

    let session_id = id.to_string();
    let bindings = state.plugins.bindings();

    match &body.instance_id {
        // 清绑定：对任何 plugin_id 都放行，**包括已经离线的插件** ——
        // 否则一个插件下线后，用户就再也没法把指向它的绑定解开了。
        None => {
            bindings.clear(&session_id, &body.plugin_id);
        }
        Some(instance_id) => {
            // 只有真的在线的实例才允许绑定（理由见上面的文档）
            if state
                .plugins
                .table()
                .get(&body.plugin_id, instance_id)
                .is_none()
            {
                return Err((
                    StatusCode::CONFLICT,
                    format!(
                        "实例 `{instance_id}` 当前不在线，无法绑定。\
                         插件 `{}` 此刻在线的实例：{}",
                        body.plugin_id,
                        {
                            let online: Vec<String> = state
                                .plugins
                                .table()
                                .instances_of(&body.plugin_id)
                                .iter()
                                .map(|c| c.instance_id().to_string())
                                .collect();
                            if online.is_empty() {
                                "（一个都没有）".to_string()
                            } else {
                                online.join("、")
                            }
                        }
                    ),
                ));
            }
            bindings.set(&session_id, &body.plugin_id, instance_id);
        }
    }

    // 回写后的真相 —— 面板不用再补一次 GET
    Ok(Json(serde_json::json!({
        "ok": true,
        "plugin_id": body.plugin_id,
        "instance_id": body.instance_id,
        "bindings": bindings.bindings_of(&session_id),
    })))
}

/// POST /api/sessions
///
/// 传 `sop_name` 就绑定一份 SOP，会话起点由该 SOP 的 `entry` 决定；
/// 不传就是纯对话会话，没有流程。
pub(crate) async fn create_session(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateSessionBody>,
) -> Result<Json<models::session::Session>, String> {
    let title = body.title.as_deref().unwrap_or("").trim();

    // 先校验再建：建出一个目录写错的会话，比当场报错麻烦得多。
    // 空串当没传，免得前端 `v-model` 是空串时白报错。
    let workspace_root = body
        .workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(root) = workspace_root {
        ensure_dir(root)?;
    }

    // 绑 SOP 时先确认它真的存在且能加载，再取起点。
    // 名字不存在就该当场报错，别建出一个指向空气的会话。
    // 入口 = entry_scene 的 entry 节点；没有默认模式。
    let (sop_name, step_id, default_model) = match body.sop_name.as_deref() {
        None => (None, None, None),
        Some(name) => {
            let sop = state
                .sops
                .get(name)
                .ok_or_else(|| format!("SOP 不存在或加载失败: {name}"))?;
            let entry = sop.entry_scene().spec.entry;
            (Some(name.to_string()), Some(entry), sop.spec.default_model.clone())
        }
    };

    let session =
        SessionRepository::create_with_sop(&state.sea_db, title, sop_name.as_deref(), step_id)
            .await
            .map_err(|e| format!("db: {e}"))?;

    // **必须在第一次 `runs.live()` 之前落库**：`live()` 把库里的值一次性搬进
    // 内存副本，之后再写库本轮仍读不到。顺序错了不报错，只是工具一律 NO_WORKSPACE。
    if let Some(root) = workspace_root {
        SessionRepository::set_workspace_root(
            &state.sea_db,
            session.id,
            Some(root.to_string()),
        )
        .await
        .map_err(|e| format!("db: {e}"))?;
    }

    // 内存态跟着写一份：agent loop 每轮从 `live` 现读 SOP 名，
    // 不写的话这一轮拿不到 prompt / tools。
    *state
        .runs
        .live(&session.id, &state)
        .await
        .sop_name
        .write()
        .unwrap() = sop_name.clone();

    // 默认模型：SOP 没指定就用全局默认。同样必须显式初始化，
    // 否则首轮对话读到的 `model_id` 是空值。
    let model = match default_model {
        Some(m) => m,
        None => state.model_resolver.read().await.default_model_id.clone(),
    };
    *state
        .runs
        .live(&session.id, &state)
        .await
        .model_id
        .write()
        .unwrap() = Some(model);

    // 绑了 SOP 就把流程跑起来：写入口 scene 记录、落场景栈、推进到第一个停点。
    // 失败不阻断建会话，用户点卡片还能回来。
    if sop_name.is_some() {
        let live = state.runs.live(&session.id, &state).await;
        if let Err(e) = live.start().await {
            eprintln!("⚠️ 新会话 {id} 启动流程失败: {e}", id = session.id);
        }
    }

    Ok(Json(session))
}

/// DELETE /api/sessions/:id
pub(crate) async fn delete_session(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, String> {
    SessionRepository::delete(&state.sea_db, id)
        .await
        .map_err(|e| format!("db: {e}"))?;
    // 绑定只在内存里，会话没了就该跟着走。漏了也只是留一小撮死数据，不影响正确性。
    state.plugins.bindings().forget_session(&id.to_string());
    state.runs.drop_live(&id);
    Ok(Json(serde_json::json!({"ok": true})))
}
