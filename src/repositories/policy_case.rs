//! `policy_test_cases` 表（策略的测试用例，策略删除时级联删）。

use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "policy_test_cases")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub policy_id: Uuid,
    #[sea_orm(column_type = "JsonBinary")]
    pub params: Value,
    /// guard: pass/ask/deny；danger: safe/risky
    pub expect: String,
    /// `ai` / `user`
    pub source: String,
    pub created_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub async fn list(db: &DatabaseConnection, policy_id: Uuid) -> Result<Vec<Model>, DbErr> {
    Entity::find()
        .filter(Column::PolicyId.eq(policy_id))
        .order_by_asc(Column::CreatedAt)
        .all(db)
        .await
}

pub async fn add(
    db: &DatabaseConnection,
    policy_id: Uuid,
    params: Value,
    expect: &str,
    source: &str,
) -> Result<Model, DbErr> {
    ActiveModel {
        id: Set(Uuid::new_v4()),
        policy_id: Set(policy_id),
        params: Set(params),
        expect: Set(expect.to_string()),
        source: Set(source.to_string()),
        created_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await
}

pub async fn update(
    db: &DatabaseConnection,
    id: Uuid,
    params: Option<Value>,
    expect: Option<&str>,
) -> Result<Model, DbErr> {
    let row = Entity::find_by_id(id).one(db).await?.ok_or(DbErr::RecordNotFound("case".into()))?;
    let mut am: ActiveModel = row.into();
    if let Some(p) = params {
        am.params = Set(p);
    }
    if let Some(e) = expect {
        am.expect = Set(e.to_string());
    }
    am.update(db).await
}

pub async fn find(db: &DatabaseConnection, id: Uuid) -> Result<Option<Model>, DbErr> {
    Entity::find_by_id(id).one(db).await
}

pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<bool, DbErr> {
    Ok(Entity::delete_by_id(id).exec(db).await?.rows_affected > 0)
}

/// 删某策略下全部用例（改策略时整体替换用）。
pub async fn delete_by_policy(db: &DatabaseConnection, policy_id: Uuid) -> Result<(), DbErr> {
    Entity::delete_many().filter(Column::PolicyId.eq(policy_id)).exec(db).await?;
    Ok(())
}

/// 建用例（工具由所属策略决定，用例本身不再存工具名）。
pub async fn create(
    db: &DatabaseConnection,
    policy_id: Uuid,
    params: Value,
    expect: String,
) -> Result<Model, DbErr> {
    ActiveModel {
        id: Set(Uuid::new_v4()),
        policy_id: Set(policy_id),
        params: Set(params),
        expect: Set(expect),
        source: Set("user".to_string()),
        created_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await
}
