//! `sessions` 的数据访问层（SeaORM），以及消息仓储的转发。
//!
//! 对外路径保持 `repositories::session::{SessionRepository, MessageRepository}`
//! 不变 —— `MessageRepository` 实际实现在 `repositories::message`，这里只做转发。

pub mod entity;

use crate::repositories::message;

use crate::models::session::{Session, SessionListItem};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait,
    FromQueryResult, QueryFilter, Set,
};
use uuid::Uuid;

/// 实体 → `Session` DTO。
fn to_dto(m: entity::Model) -> Session {
    Session {
        id: m.id,
        title: m.title,
        created_at: m.created_at,
        updated_at: m.updated_at,
        active_branch_id: m.active_branch_id,
        win_from: m.win_from,
        win_summarize: m.win_summarize,
        sop_name: m.sop_name,
        step_id: m.step_id,
    }
}

/// `list_with_stats` 原生 SQL 的行类型（内部用，不对外导出）。
#[derive(Debug, FromQueryResult)]
struct SessionStatsRow {
    id: Uuid,
    title: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    active_branch_id: Option<Uuid>,
    win_from: i32,
    win_summarize: i32,
    sop_name: Option<String>,
    step_id: Option<Uuid>,
    branch_count: i64,
    total_tokens: i64,
    input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
    output_tokens: i64,
}

/// `recent_workspaces` 的行类型（内部用，不对外导出）。
#[derive(Debug, FromQueryResult)]
struct RecentWorkspaceRow {
    path: String,
    last_used: DateTime<Utc>,
    uses: i64,
}

/// 一个「最近用过的工作目录」。`path` 是库里原样存的值（可能是符号链接）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct RecentWorkspace {
    pub path: String,
    /// 该目录最近一次所属会话的更新时间。
    pub last_used: DateTime<Utc>,
    /// 还有几个会话指着它。
    pub uses: i64,
}

pub struct SessionRepository;

impl SessionRepository {
    /// 列出所有会话，并附带列表页需要的聚合信息（分支数 / token）。
    ///
    /// 用一条 SQL 完成，而不是「先 list 再逐条查」—— 后者是 3N 次查询。
    /// 子查询各自独立、命中 session_id 上的索引：
    ///   - `branch_count`：`1 + COUNT(branches)`（根分支不建行）
    ///   - `total_tokens`：`messages` 四条 usage 字段求和（总消耗口径）
    ///
    /// 用 `SelectStatement` 而非 SQL 字符串拼，PG / SQLite 共用同一份文件。
    ///
    /// **没有 `role_name` 了**：角色被 SOP 取代，会话直接带 `sop_name`，
    /// 不必再 JOIN 一张已经删掉的表。
    pub async fn list_with_stats(
        db: &DatabaseConnection,
    ) -> Result<Vec<SessionListItem>, sea_orm::DbErr> {
        use sea_orm::sea_query::{Alias, Expr, Order, Query, SimpleExpr};

        use crate::repositories::branch;

        // 外层表别名：子查询里要用 `sessions.id` 引用它。
        let s = Alias::new("s");
        let session_id = Expr::col((s.clone(), entity::Column::Id));

        // 标量子查询包成表达式。
        fn scalar(sel: sea_orm::sea_query::SelectStatement) -> SimpleExpr {
            SimpleExpr::SubQuery(None, Box::new(sel.into_sub_query_statement()))
        }

        // 分支数：根分支不建行，所以 1 + COUNT。
        let branch_count = scalar(
            Query::select()
                .expr(
                    Expr::col((branch::entity::Entity, branch::entity::Column::Id))
                        .count()
                        .add(1i32),
                )
                .from(branch::entity::Entity)
                .and_where(
                    Expr::col((branch::entity::Entity, branch::entity::Column::SessionId))
                        .eq(session_id.clone()),
                )
                .to_owned(),
        );

        // token 总和：四条 usage 相加后对整个 session 求和；没有消息时 SUM 为 NULL，用 COALESCE 转 0。
        let msg_col = |c: message::entity::Column| Expr::col((message::entity::Entity, c));

        // 单列求和：命中率要的三个输入侧分项。（三条独立标量子查询，各自命中
        // message.session_id 索引；不 JOIN 聚合一行，因为外层已经有 branch_count 子查询，
        // 多表 JOIN 会让 SUM 被分支行放大。）
        let col_sum = |c: message::entity::Column| {
            scalar(
                Query::select()
                    .expr(
                        Expr::expr(sea_orm::sea_query::Func::coalesce([
                            sea_orm::sea_query::Func::sum(Expr::expr(msg_col(c))).into(),
                            Expr::value(0).into(),
                        ]))
                        .cast_as(sea_orm::sea_query::Alias::new("BIGINT")),
                    )
                    .from(message::entity::Entity)
                    .and_where(
                        Expr::col((message::entity::Entity, message::entity::Column::SessionId))
                            .eq(session_id.clone()),
                    )
                    .to_owned(),
            )
        };
        let input_tokens = col_sum(message::entity::Column::InputTokens);
        let cache_read_input_tokens = col_sum(message::entity::Column::CacheReadInputTokens);
        let cache_creation_input_tokens = col_sum(message::entity::Column::CacheCreationInputTokens);
        let output_tokens = col_sum(message::entity::Column::OutputTokens);

        let token_sum = scalar(
            Query::select()
                .expr(
                    Expr::expr(sea_orm::sea_query::Func::coalesce([
                        sea_orm::sea_query::Func::sum(Expr::expr(
                            msg_col(message::entity::Column::InputTokens)
                                .add(msg_col(message::entity::Column::OutputTokens))
                                .add(msg_col(message::entity::Column::CacheReadInputTokens))
                                .add(msg_col(message::entity::Column::CacheCreationInputTokens)),
                        ))
                        .into(),
                        Expr::value(0).into(),
                    ]))
                    .cast_as(sea_orm::sea_query::Alias::new("BIGINT")),
                )
                .from(message::entity::Entity)
                .and_where(
                    Expr::col((message::entity::Entity, message::entity::Column::SessionId))
                        .eq(session_id),
                )
                .to_owned(),
        );

        // 因为内层单独 build（不经过 SeaORM 的实体 select），
        // 行类型手写映射，不再用 `into_model`。
        // 外层列都带表别名 `s`，否则渲染成 `sessions.xxx` 而 FROM 里已改成 `AS s`，
        // 会报 no such column。
        let scol = |c: entity::Column| (s.clone(), c);
        let stmt = Query::select()
            .column(scol(entity::Column::Id))
            .column(scol(entity::Column::Title))
            .column(scol(entity::Column::CreatedAt))
            .column(scol(entity::Column::UpdatedAt))
            .column(scol(entity::Column::ActiveBranchId))
            .column(scol(entity::Column::WinFrom))
            .column(scol(entity::Column::WinSummarize))
            .column(scol(entity::Column::SopName))
            .column(scol(entity::Column::StepId))
            .expr_as(branch_count, Alias::new("branch_count"))
            .expr_as(token_sum, Alias::new("total_tokens"))
            .expr_as(input_tokens, Alias::new("input_tokens"))
            .expr_as(
                cache_read_input_tokens,
                Alias::new("cache_read_input_tokens"),
            )
            .expr_as(
                cache_creation_input_tokens,
                Alias::new("cache_creation_input_tokens"),
            )
            .expr_as(output_tokens, Alias::new("output_tokens"))
            .from_as(entity::Entity, s.clone())
            .order_by(scol(entity::Column::UpdatedAt), Order::Desc)
            .to_owned();

        let backend = db.get_database_backend();
        let rows: Vec<SessionStatsRow> = SessionStatsRow::find_by_statement(backend.build(&stmt))
            .all(db)
            .await?;

        Ok(rows
            .into_iter()
            .map(|r| SessionListItem {
                session: Session {
                    id: r.id,
                    title: r.title,
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                    active_branch_id: r.active_branch_id,
                    win_from: r.win_from,
                    win_summarize: r.win_summarize,
                    sop_name: r.sop_name,
                    step_id: r.step_id,
                },
                branch_count: r.branch_count,
                total_tokens: r.total_tokens,
                input_tokens: r.input_tokens,
                cache_read_input_tokens: r.cache_read_input_tokens,
                cache_creation_input_tokens: r.cache_creation_input_tokens,
                output_tokens: r.output_tokens,
                // 名字是 SOP 文件里的，仓储不碰注册表；由 API 层填。
                sop_title: None,
                // 内存态，仓储不知道，由 API 层按 RunManager 填。
                state: None,
            })
            .collect())
    }

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<Session>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id).one(db).await?.map(to_dto))
    }

    /// 创建新会话。
    pub async fn create(db: &DatabaseConnection, title: &str) -> Result<Session, sea_orm::DbErr> {
        Self::create_with_sop(db, title, None, None).await
    }

    /// 创建会话并绑定 SOP。
    ///
    /// `sop_name` 为空 = 纯对话会话（不挂流程）。`step_id` 是起始节点，
    /// 由调用方从 SOP 的 `entry` 取；传 `None` 表示「还没推进，起点现算」。
    pub async fn create_with_sop(
        db: &DatabaseConnection,
        title: &str,
        sop_name: Option<&str>,
        step_id: Option<Uuid>,
    ) -> Result<Session, sea_orm::DbErr> {
        let now = chrono::Utc::now();
        let am = entity::ActiveModel {
            // 主键与时间戳必须应用层生成：SQLite 没有 gen_random_uuid() / NOW() 的列默认值，
            // 靠库默认就只能在 PG 上跑。
            id: sea_orm::Set(Uuid::new_v4()),
            created_at: sea_orm::Set(now.into()),
            updated_at: sea_orm::Set(now.into()),
            title: Set(title.to_string()),
            // 显式写 0：别吃库里的列默认值。`win_keep` 改名 `win_from` 时
            // DEFAULT 没跟着改，还是旧的 10/30，新会话会一上来就把前 10 轮排除。
            win_from: Set(0),
            win_summarize: Set(0),
            sop_name: Set(sop_name.map(str::to_string)),
            step_id: Set(step_id),
            ..Default::default()
        };
        Ok(to_dto(am.insert(db).await?))
    }

    /// 会话当前绑定的 SOP 名。
    pub async fn sop_name(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<String>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id)
            .one(db)
            .await?
            .and_then(|s| s.sop_name))
    }

    /// 会话当前所在节点。
    pub async fn step_id(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<Uuid>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id)
            .one(db)
            .await?
            .and_then(|s| s.step_id))
    }

    /// 把会话推进到某个节点 —— 流程当前位置的唯一真相。
    ///
    /// 泛型是为了能传事务句柄：推进要和「写轨迹」同一个事务。
    pub async fn set_step<C: ConnectionTrait>(
        db: &C,
        id: Uuid,
        step_id: Option<Uuid>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::StepId,
                sea_orm::sea_query::Expr::value(step_id),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    pub async fn update_title(
        db: &DatabaseConnection,
        id: Uuid,
        title: &str,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::Title,
                sea_orm::sea_query::Expr::value(title).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// 更新会话的 updated_at 时间戳（表示有活动）。
    pub async fn touch(db: &DatabaseConnection, id: Uuid) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<(), sea_orm::DbErr> {
        entity::Entity::delete_by_id(id).exec(db).await?;
        Ok(())
    }

    /// 设置会话级的工作模式。传 `None` 即「恢复跟随角色默认」。
    pub async fn set_mode(
        db: &DatabaseConnection,
        id: Uuid,
        mode_id: Option<Uuid>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::ModeId,
                sea_orm::sea_query::Expr::value(mode_id),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// 会话级工作模式。`Ok(None)` = 跟随角色默认（列是 NULL 或会话不存在）。
    pub async fn mode_id(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<Uuid>, sea_orm::DbErr> {
        let Some(m) = entity::Entity::find_by_id(id).one(db).await? else {
            return Ok(None);
        };
        Ok(m.mode_id)
    }

    /// 会话级信任度档位（1..=5）。`Ok(None)` = 跟随默认档；会话不存在时同样 `None`。
    ///
    /// `None` 是「用户没表过态」，不是「第 1 档」，不能抹平。
    pub async fn trust_level(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<i16>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id)
            .one(db)
            .await?
            .and_then(|m| m.trust_level))
    }

    /// 「最近用过的工作目录」：从 `sessions.workspace_root` 派生，不另存一张表 ——
    /// 那只是换个方式看同一份事实，单独存就要担心两边不同步。
    ///
    /// `last_used` 是该目录所属会话的最晚 `updated_at`（活动时间，不是选中时间）；
    /// 目录已被删掉的情况这里不管，仓储不碰文件系统，由 API 层过滤。
    pub async fn recent_workspaces(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<RecentWorkspace>, sea_orm::DbErr> {
        use sea_orm::sea_query::{Alias, Expr, Func, Order, Query, SimpleExpr};

        let root = Expr::col(entity::Column::WorkspaceRoot);
        let last_used =
            SimpleExpr::from(Func::max(Expr::col(entity::Column::UpdatedAt)));
        let stmt = Query::select()
            .expr_as(root, Alias::new("path"))
            .expr_as(last_used.clone(), Alias::new("last_used"))
            .expr_as(
                Func::count(Expr::col(entity::Column::Id)),
                Alias::new("uses"),
            )
            .from(entity::Entity)
            // NULL 和空串都是「没工作目录」，不排除会在面板里冒出空条目。
            .and_where(Expr::col(entity::Column::WorkspaceRoot).is_not_null())
            .and_where(Expr::col(entity::Column::WorkspaceRoot).ne(""))
            .group_by_col(entity::Column::WorkspaceRoot)
            // 排聚合结果而不是别名：SQLite / PG 对 GROUP BY 下 ORDER BY 别名的
            // 宽容度不一致，重复表达式最稳。
            .order_by_expr(last_used, Order::Desc)
            .limit(limit)
            .to_owned();

        let backend = db.get_database_backend();
        let rows = RecentWorkspaceRow::find_by_statement(backend.build(&stmt))
            .all(db)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| RecentWorkspace {
                path: r.path,
                last_used: r.last_used,
                uses: r.uses,
            })
            .collect())
    }

    /// 会话的工作目录。`Ok(None)` = 没设 → 本机工具不可用；会话不存在时同样 `None`。
    ///
    /// `None` 是「用户还没选目录」，不是「空路径」，不能抹平。
    pub async fn workspace_root(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<String>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id)
            .one(db)
            .await?
            .and_then(|m| m.workspace_root))
    }

    /// 设置会话的工作目录。传 `None` 即「清空，本机工具不可用」。
    pub async fn set_workspace_root(
        db: &DatabaseConnection,
        id: Uuid,
        root: Option<String>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::WorkspaceRoot,
                sea_orm::sea_query::Expr::value(root).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// 设置会话级信任度。传 `None` 即「恢复默认档」。
    pub async fn set_trust_level(
        db: &DatabaseConnection,
        id: Uuid,
        level: Option<i16>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::TrustLevel,
                sea_orm::sea_query::Expr::value(level).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// 当前看哪条分支；`None` = 根分支。
    pub async fn active_branch(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<Uuid>, sea_orm::DbErr> {
        Ok(entity::Entity::find_by_id(id)
            .one(db)
            .await?
            .and_then(|m| m.active_branch_id))
    }

    /// 切换当前分支。传 `None` 即「回到根分支」。
    pub async fn set_active_branch(
        db: &DatabaseConnection,
        id: Uuid,
        branch_id: Option<Uuid>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::ActiveBranchId,
                sea_orm::sea_query::Expr::value(branch_id).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }

    /// 设窗口两阈值（会话级）。
    pub async fn set_windows(
        db: &DatabaseConnection,
        id: Uuid,
        win_from: i32,
        win_summarize: i32,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(
                entity::Column::WinFrom,
                sea_orm::sea_query::Expr::value(win_from).into(),
            )
            .col_expr(
                entity::Column::WinSummarize,
                sea_orm::sea_query::Expr::value(win_summarize).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
        Ok(())
    }
}

pub struct MessageRepository;

/// `MessageRepository` 兼容外壳：转发到 `repositories::message` 的自由函数，
/// 保持旧调用路径 `repositories::session::MessageRepository::xxx` 不变。
impl MessageRepository {
    pub async fn find_by_session(
        db: &DatabaseConnection,
        session_id: Uuid,
    ) -> Result<Vec<crate::models::session::Message>, sea_orm::DbErr> {
        message::find_by_session(db, session_id).await
    }

    pub async fn find_path(
        db: &DatabaseConnection,
        session_id: Uuid,
        branch_id: Option<Uuid>,
        include_scene: bool,
    ) -> Result<Vec<crate::models::session::Message>, sea_orm::DbErr> {
        message::find_path(db, session_id, branch_id, include_scene).await
    }

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<crate::models::session::Message>, sea_orm::DbErr> {
        message::find_by_id(db, id).await
    }

    pub async fn create(
        db: &DatabaseConnection,
        session_id: Uuid,
        role: &str,
        content: &[serde_json::Value],
        step_id: Option<Uuid>,
        action: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<crate::models::session::Message, sea_orm::DbErr> {
        // 落在会话当前分支上：不写的话新消息全进根分支，分叉里聊的话就看不到。
        let branch = SessionRepository::active_branch(db, session_id).await?;
        message::create(
            db, session_id, role, content, step_id, action, model_id, branch,
        )
        .await
    }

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
    ) -> Result<crate::models::session::Message, sea_orm::DbErr> {
        let branch = SessionRepository::active_branch(db, session_id).await?;
        message::create_with_id(
            db, id, session_id, role, content, step_id, action, model_id, usage, branch,
        )
        .await
    }

    pub async fn update_content(
        db: &DatabaseConnection,
        id: Uuid,
        content: &[serde_json::Value],
    ) -> Result<(), sea_orm::DbErr> {
        message::update_content(db, id, content).await
    }
}
