//! `exp_conclusion_tags` 连接表实体（结论↔标签，纯连接，无权重）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "exp_conclusion_tags")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub conclusion_id: i32,
    #[sea_orm(primary_key, auto_increment = false)]
    pub tag_id: i32,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
