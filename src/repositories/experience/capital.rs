//! 「资本」域：`exp_capitals` 主表 CRUD。
//!
//! `status` ∈ {pending, acquired}，标记这份资本是否已经拿到。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "exp_capitals")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub title: String,
    pub description: String,
    /// pending（未获得）/ acquired（已获得）
    pub status: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};

/// 新建一条资本，返回 id。
pub async fn create(
    db: &DatabaseConnection,
    title: &str,
    description: &str,
) -> Result<i32, sea_orm::DbErr> {
    let m = ActiveModel {
        title: Set(title.to_string()),
        description: Set(description.to_string()),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(m.id)
}

/// 列全部资本，按创建时间倒序。
pub async fn list(db: &DatabaseConnection) -> Result<Vec<Model>, sea_orm::DbErr> {
    Entity::find()
        .order_by_desc(Column::CreatedAt)
        .all(db)
        .await
}

/// 改标题/描述。
pub async fn edit(
    db: &DatabaseConnection,
    id: i32,
    title: &str,
    description: &str,
) -> Result<(), sea_orm::DbErr> {
    let m = Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("capital {id}")))?;
    let mut am: ActiveModel = m.into();
    am.title = Set(title.to_string());
    am.description = Set(description.to_string());
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 改状态（pending / acquired）。
pub async fn set_status(
    db: &DatabaseConnection,
    id: i32,
    status: &str,
) -> Result<(), sea_orm::DbErr> {
    let m = Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("capital {id}")))?;
    let mut am: ActiveModel = m.into();
    am.status = Set(status.to_string());
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 删除资本。
pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<(), sea_orm::DbErr> {
    Entity::delete_by_id(id).exec(db).await?;
    Ok(())
}
