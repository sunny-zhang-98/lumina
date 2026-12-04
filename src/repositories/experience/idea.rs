//! `exp_ideas` 实体（灵感：未评估的原始念头，零摩擦收件箱）。
//!
//! 只有 `content` + 时间戳，无状态/标签/目标。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "exp_ideas")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub content: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

use crate::repositories::experience::goal;
use sea_orm::{
    ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set, TransactionTrait,
};

/// 记一条灵感，返回新 id。
pub async fn create(db: &DatabaseConnection, content: &str) -> Result<i32, sea_orm::DbErr> {
    let m = ActiveModel {
        content: Set(content.to_string()),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(m.id)
}

/// 列灵感：按创建时间倒序。
pub async fn list(db: &DatabaseConnection) -> Result<Vec<Model>, sea_orm::DbErr> {
    Entity::find()
        .order_by_desc(Column::CreatedAt)
        .all(db)
        .await
}

/// 读一条灵感，不存在返回 `None`。
pub async fn find(db: &DatabaseConnection, id: i32) -> Result<Option<Model>, sea_orm::DbErr> {
    Entity::find_by_id(id).one(db).await
}

/// 丢弃灵感（直接删除）。
pub async fn discard(db: &DatabaseConnection, id: i32) -> Result<(), sea_orm::DbErr> {
    Entity::delete_by_id(id).exec(db).await?;
    Ok(())
}

/// 把灵感升级为目标：同一事务内「删灵感 + 建目标」，任一失败整体回滚。
///
/// 返回新建目标的 id。
pub async fn promote(
    db: &DatabaseConnection,
    idea_id: i32,
    title: &str,
    description: &str,
    expected_value: f32,
) -> Result<i32, sea_orm::DbErr> {
    let title = title.to_string();
    let description = description.to_string();
    db.transaction::<_, i32, sea_orm::DbErr>(move |txn| {
        Box::pin(async move {
            Entity::delete_by_id(idea_id).exec(txn).await?;
            let goal_id = goal::create(
                txn,
                &title,
                &description,
                expected_value,
                0.0,
                0.0,
                None,
                None,
                None,
                None,
            )
            .await?;
            Ok(goal_id)
        })
    })
    .await
    .map_err(|e| match e {
        sea_orm::TransactionError::Connection(db_err) => db_err,
        sea_orm::TransactionError::Transaction(db_err) => db_err,
    })
}
