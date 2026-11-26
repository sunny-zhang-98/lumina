//! `sessions` / `session_roles` 的数据访问层（SeaORM），以及消息仓储的转发。
//!
//! 对外路径保持 `repositories::session::{SessionRepository, MessageRepository,
//! SessionRoleRepository}` 不变，避免上层 agent / api 改动 —— `MessageRepository`
//! 实际实现在 `repositories::message`，这里只做转发。

pub mod entity;
pub mod role_entity;

use crate::repositories::message;


use crate::models::session::{Session, SessionListItem, SessionRole};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, FromQueryResult,
    QueryFilter, QueryOrder, Set, Statement,
};
use chrono::{DateTime, Utc};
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
    role_name: Option<String>,
    branch_count: i64,
    total_tokens: i64,
}

pub struct SessionRepository;

impl SessionRepository {
    pub async fn list(db: &DatabaseConnection) -> Result<Vec<Session>, sea_orm::DbErr> {
        let rows = entity::Entity::find()
            .order_by_desc(entity::Column::UpdatedAt)
            .all(db)
            .await?;
        Ok(rows.into_iter().map(to_dto).collect())
    }

    /// 列出所有会话，并附带列表页需要的聚合信息（角色名 / 分支数 / token）。
    ///
    /// 用一条 SQL 完成，而不是「先 list 再逐条查」—— 后者是 3N 次查询。
    /// 子查询各自独立、命中 session_id 上的索引：
    ///   - `role_name`：`session_roles` 按 `switched_at` 取最新一条再 join `roles`
    ///   - `branch_count`：`1 + COUNT(branches)`（根分支不建行）
    ///   - `total_tokens`：`messages` 四条 usage 字段求和（总消耗口径）
    ///
    /// 三个聚合都以**标量子查询**的形式挂在主查询的列上，一条 SQL 完成，
    /// 不是「先 list 再逐条查」（后者是 3N 次查询）。
    /// 用 `SelectStatement` 而非 SQL 字符串拼，PG / SQLite 共用同一份代码。
    pub async fn list_with_stats(
        db: &DatabaseConnection,
    ) -> Result<Vec<SessionListItem>, sea_orm::DbErr> {
        use sea_orm::sea_query::{Alias, Expr, Order, Query, SimpleExpr};

        use crate::repositories::{branch, role};

        // 外层表别名：子查询里要用 `sessions.id` 引用它。
        let s = Alias::new("s");
        let session_id = Expr::col((s.clone(), entity::Column::Id));

        // 标量子查询包成表达式。
        fn scalar(sel: sea_orm::sea_query::SelectStatement) -> SimpleExpr {
            SimpleExpr::SubQuery(None, Box::new(sel.into_sub_query_statement()))
        }

        // 当前角色名：本会话最新一条 session_roles 对应的角色名，没有则为 NULL。
        let role_name = scalar(
            Query::select()
                .column((role::Entity, role::Column::Name))
                .from(role_entity::Entity)
                .join(
                    sea_orm::sea_query::JoinType::InnerJoin,
                    role::Entity,
                    Expr::col((role::Entity, role::Column::Id))
                        .equals((role_entity::Entity, role_entity::Column::RoleId)),
                )
                .and_where(
                    Expr::col((role_entity::Entity, role_entity::Column::SessionId))
                        .eq(session_id.clone()),
                )
                .order_by((role_entity::Entity, role_entity::Column::SwitchedAt), Order::Desc)
                .limit(1)
                .to_owned(),
        );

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
        let token_sum = scalar(
            Query::select()
                .expr(
                    Expr::expr(
                        sea_orm::sea_query::Func::coalesce([
                            sea_orm::sea_query::Func::sum(Expr::expr(
                                msg_col(message::entity::Column::InputTokens)
                                    .add(msg_col(message::entity::Column::OutputTokens))
                                    .add(msg_col(message::entity::Column::CacheReadInputTokens))
                                    .add(msg_col(message::entity::Column::CacheCreationInputTokens)),
                            ))
                            .into(),
                            Expr::value(0).into(),
                        ]),
                    )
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
            .expr_as(role_name, Alias::new("role_name"))
            .expr_as(branch_count, Alias::new("branch_count"))
            .expr_as(token_sum, Alias::new("total_tokens"))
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
                },
                role_name: r.role_name,
                branch_count: r.branch_count,
                total_tokens: r.total_tokens,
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
            ..Default::default()
        };
        Ok(to_dto(am.insert(db).await?))
    }

    pub async fn update_title(
        db: &DatabaseConnection,
        id: Uuid,
        title: &str,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(entity::Column::Title, sea_orm::sea_query::Expr::value(title).into())
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::current_timestamp().into(),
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
                sea_orm::sea_query::Expr::current_timestamp().into(),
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

    /// 会话级的插件状态勾选覆盖。
    ///
    /// `Ok(None)` 表示**跟随角色默认**，与 `Ok(Some(空数组))`（明确一个都不要）
    /// 是两回事 —— 所以列可空，且这里不能用 `unwrap_or_default` 抹平。
    /// 会话不存在时同样返回 `None`。
    pub async fn state_selection(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<Vec<String>>, sea_orm::DbErr> {
        let Some(m) = entity::Entity::find_by_id(id).one(db).await? else {
            return Ok(None);
        };
        Ok(m.state_selection
            .and_then(|v| serde_json::from_value(v).ok()))
    }

    /// 设置会话级的勾选。传 `None` 即「恢复跟随角色默认」。
    pub async fn set_state_selection(
        db: &DatabaseConnection,
        id: Uuid,
        selection: Option<&[String]>,
    ) -> Result<(), sea_orm::DbErr> {
        let value = selection.map(|s| serde_json::to_value(s).unwrap_or(serde_json::json!([])));
        entity::Entity::update_many()
            .col_expr(
                entity::Column::StateSelection,
                sea_orm::sea_query::Expr::value(value).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::current_timestamp().into(),
            )
            .filter(entity::Column::Id.eq(id))
            .exec(db)
            .await?;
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
                sea_orm::sea_query::Expr::current_timestamp().into(),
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

    /// 设置会话级信任度。传 `None` 即「恢复默认档」。
    pub async fn set_trust_level(
        db: &DatabaseConnection,
        id: Uuid,
        level: Option<i16>,
    ) -> Result<(), sea_orm::DbErr> {
        entity::Entity::update_many()
            .col_expr(entity::Column::TrustLevel, sea_orm::sea_query::Expr::value(level).into())
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::current_timestamp().into(),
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
                sea_orm::sea_query::Expr::current_timestamp().into(),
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
            .col_expr(entity::Column::WinFrom, sea_orm::sea_query::Expr::value(win_from).into())
            .col_expr(
                entity::Column::WinSummarize,
                sea_orm::sea_query::Expr::value(win_summarize).into(),
            )
            .col_expr(
                entity::Column::UpdatedAt,
                sea_orm::sea_query::Expr::current_timestamp().into(),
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
    ) -> Result<Vec<crate::models::session::Message>, sea_orm::DbErr> {
        message::find_path(db, session_id, branch_id).await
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
        role_id: Option<Uuid>,
        model_id: Option<&str>,
    ) -> Result<crate::models::session::Message, sea_orm::DbErr> {
        // 落在会话当前分支上：不写的话新消息全进根分支，分叉里聊的话就看不到。
        let branch = SessionRepository::active_branch(db, session_id).await?;
        message::create(db, session_id, role, content, role_id, model_id, branch).await
    }

    pub async fn create_with_id(
        db: &DatabaseConnection,
        id: Uuid,
        session_id: Uuid,
        role: &str,
        content: &[serde_json::Value],
        role_id: Option<Uuid>,
        model_id: Option<&str>,
        usage: &crate::models::agent_types::TokenUsage,
    ) -> Result<crate::models::session::Message, sea_orm::DbErr> {
        let branch = SessionRepository::active_branch(db, session_id).await?;
        message::create_with_id(db, id, session_id, role, content, role_id, model_id, usage, branch).await
    }

    pub async fn update_content(
        db: &DatabaseConnection,
        id: Uuid,
        content: &[serde_json::Value],
    ) -> Result<(), sea_orm::DbErr> {
        message::update_content(db, id, content).await
    }
}

pub struct SessionRoleRepository;

impl SessionRoleRepository {
    /// 记录会话中的角色切换事件。
    pub async fn record_switch(
        db: &DatabaseConnection,
        session_id: Uuid,
        role_id: Uuid,
    ) -> Result<SessionRole, sea_orm::DbErr> {
        let am = role_entity::ActiveModel {
            id: Set(Uuid::new_v4()),
            session_id: Set(session_id),
            role_id: Set(role_id),
            switched_at: Set(chrono::Utc::now()),
            ..Default::default()
        };
        let m = am.insert(db).await?;
        Ok(SessionRole {
            id: m.id,
            session_id: m.session_id,
            role_id: m.role_id,
            switched_at: m.switched_at,
        })
    }

    /// 查询会话当前使用的角色（最近一次切换记录的 role_id）。
    pub async fn current_role(
        db: &DatabaseConnection,
        session_id: Uuid,
    ) -> Result<Option<Uuid>, sea_orm::DbErr> {
        Ok(role_entity::Entity::find()
            .filter(role_entity::Column::SessionId.eq(session_id))
            .order_by_desc(role_entity::Column::SwitchedAt)
            .one(db)
            .await?
            .map(|m| m.role_id))
    }
}
