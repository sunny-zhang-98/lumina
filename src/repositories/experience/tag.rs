//! `exp_tags` 实体（标签，行动/结论共用）。
//!
//! 按 `name` 唯一。upsert 时用 `ON CONFLICT (name)` 复用已有标签。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "exp_tags")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub name: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

use sea_orm::{DatabaseConnection, EntityTrait, QueryOrder};

/// 全部标签名，按名排序（筛选下拉用）。
pub async fn all_names(db: &DatabaseConnection) -> Result<Vec<String>, sea_orm::DbErr> {
    Ok(Entity::find()
        .order_by_asc(Column::Name)
        .all(db)
        .await?
        .into_iter()
        .map(|t| t.name)
        .collect())
}

/// 标签使用统计：`(id, name, 结论数)`，按名排序。
pub async fn stats(db: &DatabaseConnection) -> Result<Vec<(i32, String, i64)>, sea_orm::DbErr> {
    use crate::repositories::experience::conclusion;
    let tags = Entity::find().order_by_asc(Column::Name).all(db).await?;
    let mut out = Vec::with_capacity(tags.len());
    for t in tags {
        let c = conclusion::tag::Entity::find()
            .filter(conclusion::tag::Column::TagId.eq(t.id))
            .count(db)
            .await?;
        out.push((t.id, t.name, c as i64));
    }
    Ok(out)
}

/// 删除未被任何结论引用的标签。返回是否真的删了。
pub async fn delete_if_unused(db: &DatabaseConnection, id: i32) -> Result<bool, sea_orm::DbErr> {
    use crate::repositories::experience::conclusion;
    let c = conclusion::tag::Entity::find()
        .filter(conclusion::tag::Column::TagId.eq(id))
        .count(db)
        .await?;
    if c > 0 {
        return Ok(false);
    }
    Entity::delete_by_id(id).exec(db).await?;
    Ok(true)
}
