//! `work_modes` 表：元工具（`tool.invoke`）路径的放行策略。
//!
//! 与角色上的 `tools` 策略是**两条互不叠加的路径**：
//! - 模型直接调白名单里的工具 → 角色 `tools` 里的 auto_run / policy_ids
//! - 模型调 `tool.invoke` 间接调 → 这张表
//!
//! danger 不在这里：它是全局的（`policies.kind = 'danger'` 全表参与）。

use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "work_modes")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub name: String,
    /// `{ "工具名": bool }`。缺省的工具视为**未授权** —— 不做「默认放行」的猜测。
    pub tool_auto_run: Json,
    /// `{ "工具名": [策略id, ...] }`，策略本体仍在 `policies` 表。
    pub tool_policies: Json,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

// ── 数据访问 ──────────────────────────────────────────────────────────────

pub async fn list(db: &DatabaseConnection) -> Result<Vec<Model>, DbErr> {
    Entity::find().order_by_asc(Column::Name).all(db).await
}

pub async fn find(db: &DatabaseConnection, id: Uuid) -> Result<Option<Model>, DbErr> {
    Entity::find_by_id(id).one(db).await
}

pub async fn create(
    db: &DatabaseConnection,
    name: &str,
    tool_auto_run: Json,
    tool_policies: Json,
) -> Result<Model, DbErr> {
    if name.trim().is_empty() {
        return Err(DbErr::Custom("work mode name must not be empty".into()));
    }
    ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name.to_string()),
        tool_auto_run: Set(tool_auto_run),
        tool_policies: Set(tool_policies),
        ..Default::default()
    }
    .insert(db)
    .await
}

/// 改三个字段的任意子集。`None` = 不动那一列。
pub async fn update(
    db: &DatabaseConnection,
    id: Uuid,
    name: Option<&str>,
    tool_auto_run: Option<Json>,
    tool_policies: Option<Json>,
) -> Result<Model, DbErr> {
    let row = Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or(DbErr::RecordNotFound("work_mode".into()))?;
    let mut am: ActiveModel = row.into();
    if let Some(n) = name {
        if n.trim().is_empty() {
            return Err(DbErr::Custom("work mode name must not be empty".into()));
        }
        am.name = Set(n.to_string());
    }
    if let Some(v) = tool_auto_run {
        am.tool_auto_run = Set(v);
    }
    if let Some(v) = tool_policies {
        am.tool_policies = Set(v);
    }
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await
}

pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<bool, DbErr> {
    Ok(Entity::delete_by_id(id).exec(db).await?.rows_affected > 0)
}
