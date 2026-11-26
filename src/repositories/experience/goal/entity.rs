//! `exp_goals` 主管实体（最终目标拆解出的 DAG 节点）。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "exp_goals")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub title: String,
    pub description: String,
    /// 嵌套父目标（NULL = 顶层，即主图）
    pub parent_id: Option<i32>,
    /// open / doing / done / dropped
    pub status: String,
    /// 时间成本（小时）
    pub time_cost: f64,
    /// 钱成本（元）
    pub money_cost: f64,
    /// 预期价值（越大越优先，仅用于排序）
    pub expected_value: f32,
    /// 紧急度 1-5（NULL = 非行动来源的节点）
    pub urgency: Option<i16>,
    /// 重要度 1-5
    pub importance: Option<i16>,
    /// 难度 1-5
    pub difficulty: Option<i16>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
