//! `messages` 主表实体。
//!
//! `content` 是 JSONB（`Vec<ContentBlock>` 落库形态），实体里用 SeaORM 的 `Json`，
//! 往返 DTO 时保持原样。四条 token 列口径见 `models::agent_types::TokenUsage`。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "messages")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: Uuid,
    pub session_id: Uuid,
    /// `user` / `assistant`。
    pub role: String,
    /// 消息内容块数组（JSONB）。
    pub content: Json,
    pub role_id: Option<Uuid>,
    pub model_id: Option<String>,
    pub created_at: DateTimeUtc,
    /// 以下四条 token 列：仅 assistant 有意义，其余恒 0（`0` = 没拿到，非没消耗）。
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub cache_creation_input_tokens: i64,
    // ── 本次新增：消息标记 + 分支 ──
    /// 标记：keep / compress / summarize / exclude；NULL = 没标记（等价 keep）。
    pub action: Option<String>,
    /// compress 压出来的摘要文本。
    pub compress_summary: Option<String>,
    /// summarize 生成的简写文本。
    pub summarize_text: Option<String>,
    /// 属于哪条分支；NULL = 根分支。
    pub branch: Option<Uuid>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
