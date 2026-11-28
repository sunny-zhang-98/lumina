//! `sessions` 主表实体。
//!
//! 旧的「上下文视图」结构（`context_views` / `context_view_items` /
//! `sessions.active_view_id`）已整体删除，标记改为直接挂在 `messages` 上。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "sessions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
    /// 会话级信任度档位 1..=5；NULL = 跟随默认。
    pub trust_level: Option<i16>,
    /// 会话级工作模式（放行策略）；NULL = 跟随角色默认。
    pub mode_id: Option<Uuid>,
    /// 会话级状态勾选覆盖；NULL = 跟随角色默认。
    pub state_selection: Option<Json>,
    /// 当前看哪条分支；NULL = 根分支。
    pub active_branch_id: Option<Uuid>,
    /// 窗口起点：这一轮（1-based）以及更早的整轮排除；0 = 不排除。
    pub win_from: i32,
    /// 简写终点：起点之后到这一轮（含）压成简写；再往后保留原文。
    pub win_summarize: i32,
    /// 会话绑定的 SOP 名字；NULL = 纯对话会话，没绑任何 SOP。
    pub sop_name: Option<String>,
    /// 当前所在节点 id；NULL = 还没开始推进（起点由 SOP 的 entry 决定）。
    pub step_id: Option<Uuid>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
