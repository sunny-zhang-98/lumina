//! `exp_goal_deps` 依赖边实体（拆解边：`goal_id` 依赖 `depends_on_id`）。

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "exp_goal_deps")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub goal_id: i32,
    #[sea_orm(primary_key, auto_increment = false)]
    pub depends_on_id: i32,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
