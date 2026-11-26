//! `exp_conclusion_links` 实体（结论↔结论带权关联）。
//!
//! 两端 id 排序存储，`conclusion_id_from < conclusion_id_to`（见迁移 CHECK）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "exp_conclusion_links")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub conclusion_id_from: i32,
    #[sea_orm(primary_key, auto_increment = false)]
    pub conclusion_id_to: i32,
    pub weight: f64,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
