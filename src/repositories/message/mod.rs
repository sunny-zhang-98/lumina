//! `messages` 的数据访问层（SeaORM）。
//!
//! 对外仍返回 `models::session::Message` 这个 DTO —— 上层 agent / api 看到的形态不变。
//! 实体 `Model.content` 是 `Json`（任意 JSON），DTO 要 `Json<Vec<Value>>`，
//! 转换时统一按数组取（落库本就是数组，异常给空数组兜底）。

pub mod entity;

pub use entity::Entity as Message;

use crate::models::session::Message as MessageDto;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};
use uuid::Uuid;

/// **只做展示、绝不喂 LLM** 的 role。
///
/// `scene` = 场景分隔（也是 prune 的边界）；`mode` = 模式切换记录。
///
/// `find_path(include_scene = false)` 按它做黑名单过滤。加新的展示型 role
/// 一律往这里塞，别在别处再写一遍 `ne("scene")` 之类的判断。
pub const DISPLAY_ROLES: [&str; 2] = ["scene", "mode"];

/// 实体 → DTO。
fn to_dto(m: entity::Model) -> MessageDto {
    let blocks = match m.content {
        serde_json::Value::Array(v) => v,
        _ => Vec::new(),
    };
    MessageDto {
        id: m.id,
        session_id: m.session_id,
        role: m.role,
        content: blocks,
        step_id: m.step_id,
        model_id: m.model_id,
        created_at: m.created_at,
        input_tokens: m.input_tokens,
        output_tokens: m.output_tokens,
        cache_read_input_tokens: m.cache_read_input_tokens,
        cache_creation_input_tokens: m.cache_creation_input_tokens,
        action: m.action,
        compress_summary: m.compress_summary,
        summarize_text: m.summarize_text,
        branch: m.branch,
    }
}

/// 插入一条 `tool_call` 节点的执行记录 —— **两条消息成对写**。
///
/// 为什么是两条：LLM 跑工具时，`tool_use` 在 assistant 消息里、`tool_result` 在
/// user 消息里，API 要求它们严格配对（一条 `tool_result` 找不到对应的 `tool_use`
/// 就会被拒）。`tool_call` 节点没有模型参与，可一旦要让它进上下文，就必须把这一对
/// 都补出来 —— 只写 `tool_result` 会留下悬空引用。
///
/// - assistant 那条承载 `tool_use`：`input` 就是节点配置里的固定参数，模型看到的
///   调用与实际执行的完全一致。
/// - user 那条承载 `tool_result`：内容就是工具的真实产物。
///
/// `tool_use_id` 由调用方生成并复用，两条消息靠它配对。
/// `action` 一律 `None`：处置交给轮的锚点（`split_turns` 不把纯 tool_result
/// 当锚点，所以这两条会归进当前轮）。
#[allow(clippy::too_many_arguments)]
pub async fn create_tool_call_pair(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Uuid,
    tool_use_id: &str,
    tool: &str,
    params: &serde_json::Value,
    result_content: &str,
    render: Option<&crate::tools::ToolRender>,
    is_error: bool,
    display_name: Option<&str>,
) -> Result<Vec<MessageDto>, sea_orm::DbErr> {
    let branch =
        crate::repositories::session::SessionRepository::active_branch(db, session_id).await?;

    let use_block = serde_json::json!({
        "type": "tool_use",
        "id": tool_use_id,
        "name": tool,
        "input": params,
    });
    let assistant = create(
        db,
        session_id,
        "assistant",
        &[use_block],
        Some(step_id),
        None,
        None,
        branch,
    )
    .await?;

    let mut result_block = serde_json::json!({
        "type": "tool_result",
        "tool_use_id": tool_use_id,
        "content": result_content,
        "is_error": is_error,
    });
    if let Some(render) = render {
        result_block["render"] = serde_json::to_value(render).unwrap_or(serde_json::Value::Null);
    }
    if let Some(name) = display_name {
        result_block["display_name"] = serde_json::json!(name);
    }
    let user = create(
        db,
        session_id,
        "user",
        &[result_block],
        Some(step_id),
        None,
        None,
        branch,
    )
    .await?;

    Ok(vec![assistant, user])
}

/// 插入一条 `scene` 场景记录（流程走到 `scene` 节点时调）。
///
/// content 只放 `{type:"scene", step_id, step_name}` —— 关键是**节点 id + 节点名**。
///
/// 它不参与 LLM 对话：`split_turns` 只认 `role == "user"`，`scene` 天然进不去任何一轮。
/// 它的作用是让消息列表能区分「连续两次进同一段」，并且**充当分段边界**。
pub async fn create_scene(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Uuid,
    step_name: &str,
) -> Result<MessageDto, sea_orm::DbErr> {
    let branch =
        crate::repositories::session::SessionRepository::active_branch(db, session_id).await?;
    let content = vec![serde_json::json!({
        "type": "scene",
        "step_id": step_id,
        "step_name": step_name,
    })];
    create(
        db,
        session_id,
        "scene",
        &content,
        Some(step_id),
        None,
        None,
        branch,
    )
    .await
}

/// 插入一条**模式切换**记录（流程走到 `switch_mode` 节点时调）。
///
/// content 只存**最小标识**：`{type:"mode", step_id, step_name, mode_id}`。
/// 模式名**不落库** —— 它可能被用户事后改名，而这条记录要跟着变。拼装展示时
/// 由 `api` 层按 `mode_id` 现查 `sop.yaml` 的 `modes`，查不到才退回 id。
///
/// 为什么独立成一个消息类型（不复用 `scene`）：
/// - 语义不同。`scene` 是「分段」，`mode` 是「换权限」。
/// - **`scene` 是 prune 的边界**。把模式切换也当边界，等于每次切模式都顺手
///   把历史切开 —— 用户只是想换个放行策略，不该影响 prune 的范围。
///
/// 与 `scene` 一样不参与 LLM 对话（`role != "user" / "assistant"`，`split_turns`
/// 天然跳过；`find_path(include_scene=false)` 会把它一起滤掉 —— 那个参数的实际
/// 语义是「只要 user / assistant」，见其文档）。
pub async fn create_mode(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Uuid,
    step_name: &str,
    mode_id: Uuid,
) -> Result<MessageDto, sea_orm::DbErr> {
    let branch =
        crate::repositories::session::SessionRepository::active_branch(db, session_id).await?;
    let content = vec![serde_json::json!({
        "type": "mode",
        "step_id": step_id,
        "step_name": step_name,
        "mode_id": mode_id,
    })];
    create(
        db,
        session_id,
        "mode",
        &content,
        Some(step_id),
        None,
        None,
        branch,
    )
    .await
}

/// 「当前场景段」= 会话里**最后一条 `scene` 消息之后**的全部消息（含那条 scene 自身）。
///
/// 这是 prune 与 `keep_turn` 共同的边界定义：一条 scene 之后、下一条 scene 之前
/// 属于同一段。**不能按 `step_id` 分段** —— 同一个节点被走多次时，那几次的消息
/// `step_id` 完全相同，靠它一捞就混在一起了。
///
/// 会话里一条 scene 都没有时，整段 = 全部消息。
pub async fn current_scene_span(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<Vec<Uuid>, sea_orm::DbErr> {
    let rows = Message::find()
        .filter(entity::Column::SessionId.eq(session_id))
        .order_by_asc(entity::Column::CreatedAt)
        .order_by_asc(entity::Column::Id)
        .all(db)
        .await?;

    // 从后往前找第一条 scene，它自己也算这一段。
    let start = rows.iter().rposition(|m| m.role == "scene").unwrap_or(0);
    Ok(rows[start..].iter().map(|m| m.id).collect())
}

/// prune 节点：把「当前场景段」里**没标记的用户输入**标成 `exclude`。
///
/// 范围 = [`current_scene_span`]（最后一条 scene 之后，不含之前）。
/// 只动 `role = "user"` 且 `action IS NULL` 的：
/// - 轮的处置只看锚点（用户输入）的标记，助手消息 `NULL` 自动跟随锚点消失，
///   所以不必也不能逐条标助手 —— 否则会破坏「助手 keep 对抗锚点 exclude」的语义。
/// - 只动 `action IS NULL` 的，正是「自保持消息」（`action='keep'`）能活下来的原因，
///   prune 不需要为它写任何特例。
///
/// 返回被标记的条数。
pub async fn prune_current_scene(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<u64, sea_orm::DbErr> {
    let ids = current_scene_span(db, session_id).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let res = Message::update_many()
        .col_expr(
            entity::Column::Action,
            sea_orm::sea_query::Expr::value(Some("exclude")),
        )
        .filter(entity::Column::Id.is_in(ids))
        .filter(entity::Column::Role.eq("user"))
        .filter(entity::Column::Action.is_null())
        .exec(db)
        .await?;
    Ok(res.rows_affected)
}

/// 查某个会话的所有消息，按创建时间排序。
pub async fn find_by_session(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<Vec<MessageDto>, sea_orm::DbErr> {
    let rows = Message::find()
        .filter(entity::Column::SessionId.eq(session_id))
        .order_by_asc(entity::Column::CreatedAt)
        .all(db)
        .await?;
    Ok(rows.into_iter().map(to_dto).collect())
}

/// 最近 N 条某工具的调用参数（从所有消息的 tool_use block 里捞）。
///
/// 策略用例的来源之一：用户/模型直接拿历史真实参数当测试输入。
/// 只读 `content`，按消息时间倒序取够 `limit` 条就停。
/// 最近 N 条某工具的调用参数（从所有消息的 tool_use block 里捞）。
///
/// 策略用例的来源之一：用户/模型直接拿历史真实参数当测试输入。
pub async fn recent_tool_inputs(
    db: &DatabaseConnection,
    tool: &str,
    limit: u64,
) -> Result<Vec<serde_json::Value>, sea_orm::DbErr> {
    Ok(recent_tool_calls(db, tool, limit)
        .await?
        .into_iter()
        .map(|c| c.params)
        .collect())
}

/// 一次历史工具调用：参数 + 上下文。
pub struct ToolCallRecord {
    pub params: serde_json::Value,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub session_id: Uuid,
}

/// 最近 N 条某工具的调用，按时间**从新到旧**，带时间戳。
///
/// `tool` 可以写内部名（`fs.run_command`）或 API 名（`fs_run_command`）：
/// 消息里存的是**发给 LLM 的 API 名**，内部名要转一下才匹配得上。
pub async fn recent_tool_calls(
    db: &DatabaseConnection,
    tool: &str,
    limit: u64,
) -> Result<Vec<ToolCallRecord>, sea_orm::DbErr> {
    let api_name = crate::tools::to_api_name(tool);
    let rows = Message::find()
        .order_by_desc(entity::Column::CreatedAt)
        .all(db)
        .await?;
    let mut out = Vec::new();
    for m in rows {
        let serde_json::Value::Array(blocks) = m.content else {
            continue;
        };
        for b in blocks {
            let name = b.get("name").and_then(|n| n.as_str());
            let is_match = b.get("type").and_then(|t| t.as_str()) == Some("tool_use")
                && (name == Some(tool) || name == Some(api_name.as_str()));
            if !is_match {
                continue;
            }
            if let Some(input) = b.get("input") {
                out.push(ToolCallRecord {
                    params: input.clone(),
                    created_at: m.created_at,
                    session_id: m.session_id,
                });
                if out.len() as u64 >= limit {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

/// 按 id 查一条。
pub async fn find_by_id(
    db: &DatabaseConnection,
    id: Uuid,
) -> Result<Option<MessageDto>, sea_orm::DbErr> {
    Ok(Message::find_by_id(id).one(db).await?.map(to_dto))
}

/// 创建一条消息（user / assistant / scene / tool_result）。
///
/// `id` 与 `created_at` 必须应用层生成：SQLite 没有 gen_random_uuid() / NOW() 的列默认值。
pub async fn create(
    db: &DatabaseConnection,
    session_id: Uuid,
    role: &str,
    content: &[serde_json::Value],
    step_id: Option<Uuid>,
    action: Option<&str>,
    model_id: Option<&str>,
    branch: Option<Uuid>,
) -> Result<MessageDto, sea_orm::DbErr> {
    let am = entity::ActiveModel {
        id: Set(Uuid::new_v4()),
        created_at: Set(chrono::Utc::now().into()),
        session_id: Set(session_id),
        role: Set(role.to_string()),
        content: Set(serde_json::Value::Array(content.to_vec())),
        step_id: Set(step_id),
        action: Set(action.map(|s| s.to_string())),
        model_id: Set(model_id.map(|s| s.to_string())),
        branch: Set(branch),
        ..Default::default()
    };
    Ok(to_dto(am.insert(db).await?))
}

/// 创建一条消息，使用预生成的 id（流式场景：先发 MessageStart 再写 DB）。
///
/// `usage` 是生成本条消息那次 LLM 调用的用量。只有 assistant 消息在这里落库。
pub async fn create_with_id(
    db: &DatabaseConnection,
    id: Uuid,
    session_id: Uuid,
    role: &str,
    content: &[serde_json::Value],
    step_id: Option<Uuid>,
    action: Option<&str>,
    model_id: Option<&str>,
    usage: &crate::models::agent_types::TokenUsage,
    branch: Option<Uuid>,
) -> Result<MessageDto, sea_orm::DbErr> {
    let am = entity::ActiveModel {
        id: Set(id),
        created_at: Set(chrono::Utc::now().into()),
        session_id: Set(session_id),
        role: Set(role.to_string()),
        content: Set(serde_json::Value::Array(content.to_vec())),
        step_id: Set(step_id),
        action: Set(action.map(|s| s.to_string())),
        model_id: Set(model_id.map(|s| s.to_string())),
        branch: Set(branch),
        input_tokens: Set(usage.input_tokens as i64),
        output_tokens: Set(usage.output_tokens as i64),
        cache_read_input_tokens: Set(usage.cache_read_input_tokens as i64),
        cache_creation_input_tokens: Set(usage.cache_creation_input_tokens as i64),
        ..Default::default()
    };
    Ok(to_dto(am.insert(db).await?))
}

/// 覆盖一条消息的 `content`（JSONB）。
pub async fn update_content(
    db: &DatabaseConnection,
    id: Uuid,
    content: &[serde_json::Value],
) -> Result<(), sea_orm::DbErr> {
    Message::update_many()
        .col_expr(
            entity::Column::Content,
            sea_orm::sea_query::Expr::value(serde_json::Value::Array(content.to_vec())),
        )
        .filter(entity::Column::Id.eq(id))
        .exec(db)
        .await?;
    Ok(())
}

/// 设一条消息的 action 标记。`None` = 清除标记（三列全清）。
///
/// 注意：这里只动 `action` 列。compress / summarize 的产物文本由
/// `set_compress_summary` / `set_summarize_text` 分别回填。
pub async fn set_action(
    db: &DatabaseConnection,
    id: Uuid,
    action: Option<&str>,
) -> Result<(), sea_orm::DbErr> {
    let Some(m) = Message::find_by_id(id).one(db).await? else {
        return Err(sea_orm::DbErr::RecordNotFound(format!("message {id}")));
    };
    let mut am: entity::ActiveModel = m.into();
    am.action = Set(action.map(|s| s.to_string()));
    if action.is_none() {
        am.compress_summary = Set(None);
        am.summarize_text = Set(None);
    }
    am.update(db).await?;
    Ok(())
}

/// 回填 compress 摘要（压缩任务完成后调用）。
pub async fn set_compress_summary(
    db: &DatabaseConnection,
    id: Uuid,
    summary: &str,
) -> Result<(), sea_orm::DbErr> {
    let Some(m) = Message::find_by_id(id).one(db).await? else {
        return Err(sea_orm::DbErr::RecordNotFound(format!("message {id}")));
    };
    let mut am: entity::ActiveModel = m.into();
    am.compress_summary = Set(Some(summary.to_string()));
    am.update(db).await?;
    Ok(())
}

/// 回填 summarize 简写文本。
pub async fn set_summarize_text(
    db: &DatabaseConnection,
    id: Uuid,
    text: &str,
) -> Result<(), sea_orm::DbErr> {
    let Some(m) = Message::find_by_id(id).one(db).await? else {
        return Err(sea_orm::DbErr::RecordNotFound(format!("message {id}")));
    };
    let mut am: entity::ActiveModel = m.into();
    am.summarize_text = Set(Some(text.to_string()));
    am.update(db).await?;
    Ok(())
}

/// 列出某会话所有 `action = 'compress'` 的消息（含已压好与待压）。
pub async fn list_compress_marked(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<Vec<entity::Model>, sea_orm::DbErr> {
    Message::find()
        .filter(entity::Column::SessionId.eq(session_id))
        .filter(entity::Column::Action.eq("compress"))
        .all(db)
        .await
}

/// 取某个分支的完整消息路径（站在该分支看到的完整对话）。
///
/// 逻辑（见 `plan/多视图融合进消息轮.md`）：
/// - `branch_id` 为 `None` → 根分支：返回 `branch IS NULL` 的消息。
/// - 否则沿 `fork_at` 回溯收集分支链「根 → 目标」，逐段拼接：
///   每段取该分支的消息，截断到下一段的 `fork_at`（即下一段的起点消息，
///   不含它自己——它已属于下一段）。
///
/// `include_scene` 决定要不要带展示型记录（`scene` / `mode`）：
/// - **前端显示 → `true`**：那两条要画成分隔线。
/// - **喂 LLM → `false`**：Anthropic 的 Messages API 只认 `user` / `assistant`，
///   带上别的 role 直接被拒；这些记录对模型也没有任何意义。
///
/// 参数名沿用旧称（`include_scene`），实际语义是「要不要带上非对话记录」。
pub async fn find_path(
    db: &DatabaseConnection,
    session_id: Uuid,
    branch_id: Option<Uuid>,
    include_scene: bool,
) -> Result<Vec<MessageDto>, sea_orm::DbErr> {
    // 全部消息（含 branch），按时间。
    let mut q = Message::find().filter(entity::Column::SessionId.eq(session_id));
    if !include_scene {
        // 用黑名单而不是 `eq("scene")` 取反：以后再加展示型 role 时，
        // 这里是唯一需要改的地方，不会出现「新 role 悄悄漏进 LLM 上下文」。
        q = q.filter(entity::Column::Role.is_in(DISPLAY_ROLES).not());
    }
    let all = q.order_by_asc(entity::Column::CreatedAt).all(db).await?;
    let all: Vec<MessageDto> = all.into_iter().map(to_dto).collect();

    // 根分支：branch IS NULL 的那些。
    let root: Vec<MessageDto> = all.iter().filter(|m| m.branch.is_none()).cloned().collect();
    let Some(target) = branch_id else {
        return Ok(root);
    };

    // 收集分支链（目标 → 根），用 (branch_id, fork_at) 表示。
    let mut chain: Vec<(Uuid, Uuid)> = Vec::new();
    let mut cur = Some(target);
    while let Some(b) = cur {
        let Some(row) = crate::repositories::branch::find_by_id(db, b).await? else {
            break;
        };
        chain.push((row.id, row.fork_at));
        // fork_at 指向的消息的 branch 决定上一段；None = 到根。
        let fork_msg = all.iter().find(|m| m.id == row.fork_at);
        cur = fork_msg.and_then(|m| m.branch);
    }
    chain.reverse(); // 根 → 目标

    // 分叉点所在的「轮」整体不带入：一轮 = 一条用户消息 + 它后面的一堆助手消息。
    // 分叉点是助手消息时，往回找到该轮的用户消息，从它开始截断（不含）。
    let round_start = |fa: Uuid| -> Option<chrono::DateTime<chrono::Utc>> {
        let idx = all.iter().position(|m| m.id == fa)?;
        let start = all[..=idx]
            .iter()
            .rposition(|m| m.role == "user")
            .unwrap_or(idx);
        all.get(start).map(|m| m.created_at)
    };

    // 根段的上界：链上第一段的分叉点所在轮。
    let root_upper = chain.first().and_then(|(_, fa)| round_start(*fa));
    let mut out: Vec<MessageDto> = root
        .into_iter()
        .filter(|m| root_upper.map_or(true, |t| m.created_at < t))
        .collect();
    for (i, (branch, _fork_at)) in chain.iter().enumerate() {
        // 本段的上界：下一段（子分支）的分叉点所在轮。
        let upper_time = chain.get(i + 1).and_then(|(_, fa)| round_start(*fa));
        let seg: Vec<MessageDto> = all
            .iter()
            .filter(|m| m.branch == Some(*branch))
            .filter(|m| upper_time.map_or(true, |t| m.created_at < t))
            .cloned()
            .collect();
        out.extend(seg);
    }

    // 按时间重排（每段内部已有序，跨段拼接后可能因 created_at 相同而乱）。
    out.sort_by_key(|m| m.created_at);
    Ok(out)
}
