//! 经验系统的数据模型。
//!
//! 主键是自增 `int`（不是 UUID）—— 这些 id 会直接作为工具参数暴露给 LLM，
//! 让模型填整数比填 UUID 更省 token、也更不容易抄错。见 migration
//! `20261010000001_create_experience.sql` 顶部注释。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 结论（总结出的道理）。`status` ∈ {unverified, verified}。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperienceConclusion {
    pub id: i32,
    pub title: String,
    pub description: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// 挂到哪个目标（可空）
    pub goal_id: Option<i32>,
    pub tags: Vec<String>,
}
