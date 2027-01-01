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
    step_id: Option<Uuid>,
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
        step_id,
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
        step_id,
        None,
        None,
        branch,
    )
    .await?;

    Ok(vec![assistant, user])
}

/// 插入一条 `scene` 场景记录：`{type, step_id, step_name, scene, op, stack}`，`stack` 是操作后的全量快照。
pub async fn create_scene(
    db: &DatabaseConnection,
    session_id: Uuid,
    step_id: Uuid,
    step_name: &str,
    scene_key: &str,
    op: &str,
    stack: &[String],
) -> Result<MessageDto, sea_orm::DbErr> {
    let branch =
        crate::repositories::session::SessionRepository::active_branch(db, session_id).await?;
    let content = vec![serde_json::json!({
        "type": "scene",
        "step_id": step_id,
        "step_name": step_name,
        "scene": scene_key,
        "op": op,
        "stack": stack,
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

/// 当前分支历史里**最后一条 `scene` 记录**的 scene 名（`content[].scene`）。
///
/// 空场景没有节点可反查，靠它定位「当前在哪个 scene」。按分支走，切分支后
/// 看到的是那条分支最后进的场景。没有 scene 记录 / 旧记录没写 `scene` → `None`。
pub async fn last_scene_key(
    db: &DatabaseConnection,
    session_id: Uuid,
    branch_id: Option<Uuid>,
) -> Result<Option<String>, sea_orm::DbErr> {
    let path = find_path(db, session_id, branch_id, true).await?;
    for m in path.iter().rev() {
        if m.role != "scene" {
            continue;
        }
        if let Some(k) = m
            .content
            .first()
            .and_then(|c| c.get("scene"))
            .and_then(|v| v.as_str())
        {
            return Ok(Some(k.to_string()));
        }
    }
    Ok(None)
}

/// 最后一条 scene 记录的栈快照；旧记录无 `stack` 时退回 `[scene]`。
pub async fn last_scene_stack(
    db: &DatabaseConnection,
    session_id: Uuid,
    branch_id: Option<Uuid>,
) -> Result<Option<Vec<String>>, sea_orm::DbErr> {
    let path = find_path(db, session_id, branch_id, true).await?;
    for m in path.iter().rev() {
        if m.role != "scene" {
            continue;
        }
        let Some(first) = m.content.first() else {
            continue;
        };
        if let Some(arr) = first.get("stack").and_then(|v| v.as_array()) {
            let stack: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            if !stack.is_empty() {
                return Ok(Some(stack));
            }
        }
        // 快照缺失（旧记录）→ 用 `scene` 字段兜底成单层栈。
        if let Some(k) = first.get("scene").and_then(|v| v.as_str()) {
            return Ok(Some(vec![k.to_string()]));
        }
    }
    Ok(None)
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

/// 设一条消息的 action 标记。`None` = 清除标记（两列全清）。
///
/// 注意：这里只动 `action` 列。summarize 的产物文本由
/// `set_summarize_text` 回填。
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
        am.summarize_text = Set(None);
    }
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

/// 某节点上「每个工具 + 每组参数」被调过几次。**只按 `step_id` 聚合，不按会话**。
///
/// 节点 id 全局唯一，所以这就是「这份 SOP 的这个节点，历史上被调过几次」——
/// 换会话也还在。含 AI 自己调的（`assistant` 消息里的 `tool_use`）：这种调用
/// 同样说明这个动作在这节点上常用。
///
/// 数据源是 `messages` 的 `tool_use` 块，不落任何新字段、不写迁移 ——
/// 计数是查询结果，不是状态。
///
/// SQLite 用 `json_each` 展开 `content` 数组再 `json_extract`。
/// 结果按 `use_count` 降序；**参数按键序归一**（`{"a":1,"b":2}` 与
/// `{"b":2,"a":1}` 算同一条），否则同一个调用会被拆成两行。
pub async fn tool_usage(
    db: &DatabaseConnection,
    step_id: Uuid,
) -> Result<Vec<ToolUsage>, sea_orm::DbErr> {
    use sea_orm::{ConnectionTrait, FromQueryResult};

    // `json_each` 是 SQLite 的表函数，sea-query 没有对应的构建器 ——
    // 这里用 SQL 文本 + 绑定参数（不拼字符串）。只有 SQLite 一种后端（见 `AGENT.md`）。
    //
    // `step_id` 列里存的是 16 字节 BLOB（SeaORM 的 Uuid 落盘形态）。**不直接比 blob**：
    // 绑 `Value::Bytes` 走 SeaORM → sqlx 的转换，实测在 SQLite 上对不上（一条也捞不到，
    // 计数恒为 0）。改成把两边都转成大写十六进制再比 —— `hex()` 对 BLOB 和 TEXT 都适用，
    // 绑定一个纯文本参数，不依赖任何驱动行为。
    //
    // `json_each` 遇到非法 JSON 会直接报错（malformed JSON），一条脏行就能炸掉整条查询。
    // 必须在 `json_each` 的**参数**里防御 —— 放在 WHERE 里没用，FROM 阶段的 json_each
    // 先于 WHERE 执行。非数组或非法 JSON 的行替换成 `[]`，让它展开出 0 行而不是报错。
    let sql = r#"
        SELECT
            json_extract(block.value, '$.name')  AS tool,
            json_extract(block.value, '$.input') AS params,
            COUNT(*)                             AS use_count
        FROM messages,
             json_each(
               CASE WHEN json_valid(messages.content)
                     AND json_type(messages.content) = 'array'
                    THEN messages.content
                    ELSE '[]'
               END
             ) AS block
        WHERE upper(hex(messages.step_id)) = ?
          AND json_extract(block.value, '$.type') = 'tool_use'
          AND json_extract(block.value, '$.name') IS NOT NULL
        GROUP BY tool, params
        ORDER BY use_count DESC
    "#;

    #[derive(Debug, FromQueryResult)]
    struct Row {
        tool: Option<String>,
        params: Option<String>,
        use_count: i64,
    }

    // UUID 的 16 字节 → 大写 hex（与 SQLite `hex()` 的输出一致，不带连字符）。
    let hex_id: String = step_id
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();

    let stmt = sea_orm::Statement::from_sql_and_values(
        db.get_database_backend(),
        sql,
        [hex_id.into()],
    );
    let rows = Row::find_by_statement(stmt).all(db).await?;

    // 按 (工具, 归一化参数) 合并 —— 上面 GROUP BY 用的是原始 JSON 文本，
    // 键序不同的两条会被分开算，这里归一次并再累加。
    let mut merged: std::collections::HashMap<(String, String), (serde_json::Value, i64)> =
        std::collections::HashMap::new();
    for r in rows {
        let Some(tool) = r.tool else { continue };
        let params_text = r.params.unwrap_or_else(|| "{}".to_string());
        let params: serde_json::Value =
            serde_json::from_str(&params_text).unwrap_or(serde_json::Value::Null);
        let key = (tool.clone(), canonical_json(&params));
        let e = merged.entry(key).or_insert((params, 0));
        e.1 += r.use_count;
    }

    let mut out: Vec<ToolUsage> = merged
        .into_iter()
        .map(|((tool, _), (params, use_count))| ToolUsage {
            tool,
            params,
            use_count,
        })
        .collect();
    // 次数大的在前；次数相同按工具名、参数文本排，保证顺序稳定（不然面板
    // 每次打开顺序都不一样）。
    out.sort_by(|a, b| {
        b.use_count
            .cmp(&a.use_count)
            .then_with(|| a.tool.cmp(&b.tool))
            .then_with(|| canonical_json(&a.params).cmp(&canonical_json(&b.params)))
    });
    Ok(out)
}

/// 「这个节点上这个工具，配这组参数」被调过几次。
#[derive(Debug, Clone)]
pub struct ToolUsage {
    /// 工具内部名（消息里存的就是发给 LLM 的 API 名，多数与内部名只差 `.`/`_`）。
    pub tool: String,
    pub params: serde_json::Value,
    pub use_count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 建一个只有 `messages` 的最小内存库。
    ///
    /// `step_id` 列的类型照真实迁移写 —— `.uuid()` 在 SQLite 上落成 16 字节 BLOB，
    /// 这正是 `tool_usage` 里要处理的那个坑。
    async fn mem_db() -> sea_orm::DatabaseConnection {
        use sea_orm::ConnectionTrait;
        let db = sea_orm::Database::connect("sqlite::memory:")
            .await
            .expect("memory db");
        db.execute_unprepared(
            r#"
            CREATE TABLE messages (
                id          BLOB NOT NULL PRIMARY KEY,
                session_id  BLOB NOT NULL,
                role        TEXT NOT NULL,
                content     TEXT NOT NULL,
                step_id     BLOB,
                model_id    TEXT,
                created_at  TEXT NOT NULL,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cache_read_input_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_input_tokens INTEGER NOT NULL DEFAULT 0,
                action      TEXT,
                summarize_text TEXT,
                branch      BLOB
            )
            "#,
        )
        .await
        .expect("create messages");
        db
    }

    /// 插一条 message。`content` 按 `Json` 落（SeaORM 的 `Json` 在 SQLite 上是 TEXT）。
    async fn insert_msg(
        db: &sea_orm::DatabaseConnection,
        session_id: Uuid,
        role: &str,
        content: serde_json::Value,
        step_id: Option<Uuid>,
    ) {
        use sea_orm::{ConnectionTrait, Statement};
        let stmt = Statement::from_sql_and_values(
            sea_orm::DbBackend::Sqlite,
            "INSERT INTO messages (id, session_id, role, content, step_id, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
            [
                Uuid::new_v4().into(),
                session_id.into(),
                role.to_string().into(),
                content.to_string().into(),
                step_id.map(Into::into).unwrap_or(sea_orm::Value::Uuid(None)),
                chrono::Utc::now().to_rfc3339().into(),
            ],
        );
        db.execute(stmt).await.expect("insert message");
    }

    /// 一个 `tool_use` 块。
    fn tool_use(name: &str, input: serde_json::Value) -> serde_json::Value {
        json!([{ "type": "tool_use", "id": Uuid::new_v4().to_string(), "name": name, "input": input }])
    }

    // 测什么：同一节点上同一工具同一参数被调两次，聚合出 2。
    // 期望：一条记录，`use_count == 2`，`params` 原样。
    #[tokio::test]
    async fn aggregates_tool_use_by_step_and_params() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;
        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows.len(), 1, "两次同样的调用应合成一条: {rows:?}");
        assert_eq!(rows[0].tool, "fs_list_dir");
        assert_eq!(rows[0].use_count, 2);
        assert_eq!(rows[0].params, json!({"path":"."}));
    }

    // 测什么：**只按 step_id 过滤，不按 session_id** —— 换个会话还该数得到。
    #[tokio::test]
    async fn counts_span_sessions() {
        let db = mem_db().await;
        let (s1, s2) = (Uuid::new_v4(), Uuid::new_v4());
        let step = Uuid::new_v4();

        insert_msg(&db, s1, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;
        insert_msg(&db, s2, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].use_count, 2, "跨会话共享计数");
    }

    // 测什么：参数键序不同算同一条（`{"a":1,"b":2}` == `{"b":2,"a":1}`）。
    #[tokio::test]
    async fn params_are_key_order_agnostic() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        insert_msg(&db, session, "assistant", tool_use("fs_edit_file", json!({"path":"a","old_string":"x"})), Some(step)).await;
        insert_msg(&db, session, "assistant", tool_use("fs_edit_file", json!({"old_string":"x","path":"a"})), Some(step)).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows.len(), 1, "键序不同应归并成一条: {rows:?}");
        assert_eq!(rows[0].use_count, 2);
    }

    // 测什么：按使用次数降序；次数相同用工具名兜底排序（面板顺序要稳定）。
    #[tokio::test]
    async fn sorts_by_use_count_desc() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        insert_msg(&db, session, "assistant", tool_use("a_tool", json!({})), Some(step)).await;
        insert_msg(&db, session, "assistant", tool_use("b_tool", json!({})), Some(step)).await;
        insert_msg(&db, session, "assistant", tool_use("b_tool", json!({})), Some(step)).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows[0].tool, "b_tool");
        assert_eq!(rows[0].use_count, 2);
        assert_eq!(rows[1].tool, "a_tool");
    }

    // 测什么：别的节点上的调用不算进来；`step_id IS NULL` 的也不算。
    #[tokio::test]
    async fn ignores_other_steps_and_null_step() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let (step, other) = (Uuid::new_v4(), Uuid::new_v4());

        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;
        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(other)).await;
        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), None).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].use_count, 1);
    }

    // 测什么：没有 `tool_use` 的消息（纯文本）不产生记录，也不报错。
    #[tokio::test]
    async fn ignores_non_tool_use_content() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        insert_msg(&db, session, "user", json!([{ "type": "text", "text": "hi" }]), Some(step)).await;

        let rows = tool_usage(&db, step).await.unwrap();
        assert!(rows.is_empty(), "{rows:?}");
    }

    // 测什么：`tool_usage` 绑进去的参数能命中 —— 真实库里的 `step_id` 是 SeaORM
    // 写下的 BLOB，这里用 `create` 那条路写（`Set(Option<Uuid>)`），而不是手插 SQL。
    #[tokio::test]
    async fn finds_rows_written_by_sea_orm_uuid_type() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        // 用实体 API 写 —— 走的就是线上那条路，`step_id` 序列化成 BLOB。
        use sea_orm::{ActiveModelTrait, Set};
        let am = entity::ActiveModel {
            id: Set(Uuid::new_v4()),
            session_id: Set(session),
            role: Set("assistant".to_string()),
            content: Set(tool_use("fs_list_dir", json!({"path":"."}))),
            step_id: Set(Some(step)),
            created_at: Set(chrono::Utc::now().into()),
            ..Default::default()
        };
        am.insert(&db).await.expect("insert via entity");

        let rows = tool_usage(&db, step).await.unwrap();
        assert_eq!(rows.len(), 1, "实体写入的 step_id 必须能查到: {rows:?}");
        assert_eq!(rows[0].tool, "fs_list_dir");
        assert_eq!(rows[0].use_count, 1);
    }

    // 测什么：`content` 里混进非法 JSON（历史脏数据）时，`json_each` 会报错。
    // 期望：不炸掉整条查询 —— 要么过滤掉脏行，要么错误能被观察到（而不是被吞成 0 行）。
    #[tokio::test]
    async fn survives_malformed_content() {
        let db = mem_db().await;
        let session = Uuid::new_v4();
        let step = Uuid::new_v4();

        insert_msg(&db, session, "assistant", tool_use("fs_list_dir", json!({"path":"."})), Some(step)).await;

        // 插一条 content 不是 JSON 数组的脏行（`json_each` 对非数组/非法 JSON 会报错）
        use sea_orm::{ConnectionTrait, Statement};
        let stmt = Statement::from_sql_and_values(
            sea_orm::DbBackend::Sqlite,
            "INSERT INTO messages (id, session_id, role, content, step_id, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
            [
                Uuid::new_v4().into(),
                session.into(),
                "assistant".to_string().into(),
                "not-json".to_string().into(),
                sea_orm::Value::Uuid(Some(Box::new(step))),
                chrono::Utc::now().to_rfc3339().into(),
            ],
        );
        db.execute(stmt).await.expect("insert dirty row");

        let result = tool_usage(&db, step).await;
        match result {
            Ok(rows) => {
                assert_eq!(rows.len(), 1, "脏行不该让合法行也消失: {rows:?}");
                assert_eq!(rows[0].tool, "fs_list_dir");
            }
            Err(e) => {
                // 当前实现会走到这里 —— 这个测试的目的就是把这个错误暴露出来。
                panic!("tool_usage 被脏行炸掉了：{e}。应在 SQL 里过滤 json_valid(content)");
            }
        }
    }

    // 测什么：`canonical_json` 把对象键排好序，数组保持原序。
    #[test]
    fn canonical_json_sorts_object_keys() {
        assert_eq!(
            canonical_json(&json!({"b": 2, "a": 1})),
            canonical_json(&json!({"a": 1, "b": 2}))
        );
        assert_ne!(
            canonical_json(&json!([1, 2])),
            canonical_json(&json!([2, 1]))
        );
        assert_eq!(canonical_json(&json!({"a": {"z": 1, "y": 2}})), r#"{"a":{"y":2,"z":1}}"#);
    }
}

// ── 历史候选：从用户历史消息里按关键字找 ──────────────────────────────────
//
// 原来住在 `repositories/instruction.rs::mine`，指令库删掉后搬到这里。
// 不归一化、不聚合、不计次。只取 role='user'。

/// 在 user 历史消息里搜含 `q` 的正文，按出现次数倒序取 `limit` 条。
///
/// `q` 为空不过滤，按出现次数取前 `limit`。返回去重后的正文。
pub async fn user_texts(
    db: &DatabaseConnection,
    q: &str,
    limit: usize,
) -> Result<Vec<String>, sea_orm::DbErr> {
    use sea_orm::sea_query::{
        Alias, CommonTableExpression, Expr, Func, Order, Query, SimpleExpr, WithClause,
    };
    use sea_orm::{ConnectionTrait, FromQueryResult};

    if limit == 0 {
        return Ok(Vec::new());
    }

    let kw = q.trim();
    let backend = db.get_database_backend();

    /// 取「第一个内容块的 text」。
    fn first_text_sqlite() -> SimpleExpr {
        use sea_orm::sea_query::extension::sqlite::SqliteExpr;
        Expr::col((entity::Entity, entity::Column::Content))
            .get_json_field("$[0]")
            .cast_json_field("text")
    }
    let first_text = first_text_sqlite;

    let mut inner = Query::select()
        .expr_as(first_text(), Alias::new("text"))
        .from(entity::Entity)
        .and_where(Expr::col(entity::Column::Role).eq("user"))
        .to_owned();
    if !kw.is_empty() {
        inner.and_where(first_text().like(format!("%{}%", kw)));
    }

    let cte = CommonTableExpression::new()
        .query(inner)
        .table_name(Alias::new("t"))
        .to_owned();

    let outer = Query::select()
        .expr_as(Expr::col(Alias::new("text")), Alias::new("text"))
        .from(Alias::new("t"))
        .and_where(Expr::col(Alias::new("text")).is_not_null())
        .group_by_col(Alias::new("text"))
        .order_by_expr(
            Func::count(Expr::col(Alias::new("text"))).into(),
            Order::Desc,
        )
        .limit(limit as u64)
        .to_owned();

    let with_clause = outer.with(WithClause::new().cte(cte).to_owned()).to_owned();
    let statement = backend.build(&with_clause);

    #[derive(Debug, FromQueryResult)]
    struct Row {
        text: String,
    }

    let rows = Row::find_by_statement(statement).all(db).await?;

    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let text = r.text.trim().to_string();
            (!text.is_empty()).then_some(text)
        })
        .collect())
}

/// JSON 的规范化文本形式：**对象键按字典序**排，其余保持。
///
/// 只用来做「两个参数算不算同一组」的比较与归并，不写回任何地方。
fn canonical_json(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::Value::String(k.clone()),
                        canonical_json(&m[k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        serde_json::Value::Array(a) => {
            let inner: Vec<String> = a.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}
