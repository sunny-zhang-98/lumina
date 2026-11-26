//! `instructions` 表：聊天指令库。

use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, QueryFilter, QueryOrder, QuerySelect, Set};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "instructions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub content: String,
    pub note: String,
    pub use_count: i64,
    pub last_used_at: Option<DateTimeUtc>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// 列表 / 搜索：`q` 空则全部，否则对正文做大小写不敏感模糊匹配。
pub async fn list(
    db: &DatabaseConnection,
    q: &str,
    sort: Sort,
    order: Order,
    limit: u64,
) -> Result<Vec<Model>, DbErr> {
    let mut qb = Entity::find();
    let kw = q.trim();
    if !kw.is_empty() {
        qb = qb.filter(Column::Content.contains(kw));
    }
    qb = match (sort, order) {
        (Sort::Count, Order::Desc) => qb.order_by_desc(Column::UseCount),
        (Sort::Count, Order::Asc) => qb.order_by_asc(Column::UseCount),
        (Sort::LastUsed, Order::Desc) => qb.order_by_desc(Column::LastUsedAt),
        (Sort::LastUsed, Order::Asc) => qb.order_by_asc(Column::LastUsedAt),
        (Sort::Created, Order::Desc) => qb.order_by_desc(Column::CreatedAt),
        (Sort::Created, Order::Asc) => qb.order_by_asc(Column::CreatedAt),
    };
    qb.order_by_desc(Column::CreatedAt).limit(limit).all(db).await
}

#[derive(Clone, Copy)]
pub enum Sort {
    Count,
    LastUsed,
    Created,
}

#[derive(Clone, Copy)]
pub enum Order {
    Asc,
    Desc,
}

/// 编辑正文 / 备注；改正文时同步重算 `content_key`。
pub async fn update(
    db: &DatabaseConnection,
    id: i64,
    content: Option<&str>,
    note: Option<&str>,
) -> Result<Model, DbErr> {
    let row = Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or(DbErr::RecordNotFound("instruction".into()))?;
    let mut am: ActiveModel = row.into();
    if let Some(c) = content {
        am.content = Set(c.to_string());
    }
    if let Some(n) = note {
        am.note = Set(n.to_string());
    }
    am.updated_at = Set(chrono::Utc::now().into());
    am.update(db).await
}

pub async fn delete(db: &DatabaseConnection, id: i64) -> Result<(), DbErr> {
    Entity::delete_by_id(id).exec(db).await.map(|_| ())
}

/// 计入一次使用：`use_count + 1`，刷新 `last_used_at`。
pub async fn touch(db: &DatabaseConnection, id: i64) -> Result<Model, DbErr> {
    use sea_orm::sea_query::Expr;
    let now = chrono::Utc::now();
    Entity::update_many()
        .col_expr(Column::UseCount, Expr::col(Column::UseCount).add(1))
        .col_expr(Column::LastUsedAt, Expr::value(now))
        .filter(Column::Id.eq(id))
        .exec(db)
        .await?;
    Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or(DbErr::RecordNotFound("instruction".into()))
}

/// 新建一条指令。
pub async fn create(
    db: &DatabaseConnection,
    content: &str,
    note: &str,
) -> Result<Model, DbErr> {
    ActiveModel {
        content: Set(content.to_string()),
        note: Set(note.to_string()),
        use_count: Set(0),
        ..Default::default()
    }
    .insert(db)
    .await
}

// ── 历史候选（七节）：从用户历史消息里按关键字找，直接返回 ──────────────────
//
// 不归一化、不聚合、不计次。关键字为空不搜；只取 role='user'，
// 按时间倒序取最近的若干条，条数由调用方按候选空位决定。

/// 一条历史候选。`frequency` 字段恒为 0，保留是为了前端类型统一。
#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub text: String,
    pub frequency: i64,
}

/// 在 user 历史消息里搜含 `q` 的正文，按时间倒序取 `limit` 条。
pub async fn mine(db: &DatabaseConnection, q: &str, limit: usize) -> Result<Vec<Suggestion>, DbErr> {
    use crate::repositories::message::entity as message;
    use sea_orm::sea_query::{Alias, CommonTableExpression, Expr, ExprTrait, Func, Order, Query, SimpleExpr, WithClause};
    use sea_orm::{DbBackend, FromQueryResult, FromQueryResult as _, Statement};

    let kw = q.trim();
    if kw.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }

    // JSONB 首块的 text 字段。两库语法一样（`->` / `->>`），但**下标写法不同**：
    //   PG     ：`content -> 0 ->> 'text'`          （整数下标）
    //   SQLite ：`content -> '$[0]' ->> 'text'`     （JSON path）
    // 所以按后端选下标，SQL 本身共用同一套 builder。
    let backend = db.get_database_backend();

    // 取「第一个内容块的 text」。trait（PgExpr / SqliteExpr）要在分支内导入，
    // 两边方法同名、生成的运算符也一样，差异只在下标。
    fn first_text_pg() -> SimpleExpr {
        use sea_orm::sea_query::extension::postgres::PgExpr;
        Expr::col((message::Entity, message::Column::Content))
            .get_json_field(0)
            .cast_json_field("text")
    }
    fn first_text_sqlite() -> SimpleExpr {
        use sea_orm::sea_query::extension::sqlite::SqliteExpr;
        Expr::col((message::Entity, message::Column::Content))
            .get_json_field("$[0]")
            .cast_json_field("text")
    }
    let first_text = || match backend {
        DbBackend::Postgres => first_text_pg(),
        _ => first_text_sqlite(),
    };

    // 内层：从消息里取出正文，过滤 user + 关键字 + 排除已存指令。
    let inner = Query::select()
        .expr_as(first_text(), Alias::new("text"))
        .from(message::Entity)
        .and_where(Expr::col(message::Column::Role).eq("user"))
        .and_where(first_text().like(format!("%{}%", kw)))
        .and_where(
            first_text().not_in_subquery(
                Query::select()
                    .expr(Expr::col((Entity, Column::Content)))
                    .from(Entity)
                        .take(),
                ),
        )
        .to_owned();

    let cte = CommonTableExpression::new()
        .query(inner)
        .table_name(Alias::new("t"))
        .to_owned();

    // 外层：按列名 text 分组，GROUP BY 不再写表达式。
    let outer = Query::select()
        .expr_as(Expr::col(Alias::new("text")), Alias::new("text"))
        .expr_as(Func::count(Expr::col(Alias::new("text"))), Alias::new("frequency"))
        .from(Alias::new("t"))
        .and_where(Expr::col(Alias::new("text")).is_not_null())
        .group_by_col(Alias::new("text"))
        .order_by_expr(Func::count(Expr::col(Alias::new("text"))).into(), Order::Desc)
        .limit(limit as u64)
        .to_owned();

    // 挂 WITH：`with()` 消费 query，所以放在最后（limit 已在外层设好）。
    // 方言由后端决定（PG / SQLite），不再写死 PostgresQueryBuilder。
    let with_clause = outer.with(WithClause::new().cte(cte).to_owned()).to_owned();
    let statement = backend.build(&with_clause);

    #[derive(Debug, FromQueryResult)]
    struct Row {
        text: String,
        frequency: i64,
    }

    let rows = Row::find_by_statement(statement).all(db).await?;

    let out: Vec<Suggestion> = rows
        .into_iter()
        .filter_map(|r| {
            let text = r.text.trim().to_string();
            (!text.is_empty()).then_some(Suggestion { text, frequency: r.frequency })
        })
        .collect();
    Ok(out)
}

/// 从一条消息的 JSONB 内容里取纯文本（只拼 Text 块）。
fn text_of(content: &serde_json::Value) -> String {
    use crate::models::agent_types::ContentBlock;
    let blocks: Vec<ContentBlock> = serde_json::from_value(content.clone()).unwrap_or_default();
    blocks
        .into_iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
