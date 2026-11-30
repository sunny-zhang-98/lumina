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
    /// `user` / `assistant` / `scene`。
    ///
    /// `scene` 是**场景记录**：流程走到 `switch_mode` 节点时插一条，用来在消息
    /// 列表里标出「模式在这里换了」。它不参与 LLM 对话 —— `split_turns` 只认
    /// `role == "user"`，`scene` 天然进不去任何一轮。
    ///
    /// 有了它，**连续两次切到同一个模式**也能区分成两次（否则界面上看不出
    /// 中间发生过切换）。
    pub role: String,
    /// 消息内容块数组（JSONB）。
    pub content: Json,
    /// 产生这条消息的流程节点 id（`switch_mode` 节点的 UUID）。
    ///
    /// 存节点**不存模式 id**：同一个模式可以挂在多个节点上（前端编辑 / 后端编辑 /
    /// 用例编辑），只有节点才区分得出「这一次在干什么」。要模式是谁，按这个
    /// 节点 id 去 `sop.yaml` 查它的 `config.mode_id`。
    ///
    /// 无外键：节点只存在于文件里，库里没有对应的行。
    pub step_id: Option<Uuid>,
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
