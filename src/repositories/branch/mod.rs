//! `branches` 的数据访问层（SeaORM）。
//!
//! 分支只有「建」和「查」，本阶段不做删除（删了会破坏别的分支的 `fork_at` 引用）。

pub mod entity;

pub use entity::Entity as Branch;

use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

/// 建一条分支：`fork_at` 指向父分支里的某条消息 id，返回新分支 id。
pub async fn create(
    db: &DatabaseConnection,
    session_id: Uuid,
    fork_at: Uuid,
) -> Result<Uuid, sea_orm::DbErr> {
    let am = entity::ActiveModel {
        id: Set(Uuid::new_v4()),
        session_id: Set(session_id),
        fork_at: Set(fork_at),
        created_at: Set(chrono::Utc::now()),
        ..Default::default()
    };
    Ok(am.insert(db).await?.id)
}

/// 按 id 查一条分支。
pub async fn find_by_id(
    db: &DatabaseConnection,
    id: Uuid,
) -> Result<Option<entity::Model>, sea_orm::DbErr> {
    Branch::find_by_id(id).one(db).await
}

/// 列出某会话的全部分支。
pub async fn list_by_session(
    db: &DatabaseConnection,
    session_id: Uuid,
) -> Result<Vec<entity::Model>, sea_orm::DbErr> {
    Branch::find()
        .filter(entity::Column::SessionId.eq(session_id))
        .all(db)
        .await
}
