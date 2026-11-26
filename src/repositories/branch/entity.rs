//! `branches` 主表实体。
//!
//! 只存**真分叉出来的**分支；根分支不建行（`messages.branch IS NULL` 即根）。
//! `fork_at` 指向父分支里的某条消息 id，取路径时沿它回溯。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "branches")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: Uuid,
    pub session_id: Uuid,
    /// 父分支里的某条消息 id（分叉点）。
    pub fork_at: Uuid,
    pub created_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
