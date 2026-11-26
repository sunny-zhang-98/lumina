//! `policies` 表（策略：一段 Lua 代码 + kind）。
//!
//! 策略全局共享，不分角色；角色只在 `roles.tools` 的 JSONB 里按 id 引用。

use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "policies")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub name: String,
    /// 策略归属的工具名（如 `fs.run_command`）
    pub tool: String,
    /// `guard` / `danger`
    pub kind: String,
    pub script: String,
    pub created_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// 策略 kind 只允许这三种，分组与裁决都靠它。
pub const KINDS: [&str; 3] = ["danger", "blacklist", "whitelist"];

pub fn kind_ok(kind: &str) -> bool {
    KINDS.contains(&kind)
}

pub async fn list(db: &DatabaseConnection) -> Result<Vec<Model>, DbErr> {
    Entity::find().order_by_asc(Column::CreatedAt).all(db).await
}

pub async fn list_by_tool(
    db: &DatabaseConnection,
    tool: &str,
) -> Result<Vec<Model>, DbErr> {
    Entity::find()
        .filter(Column::Tool.eq(tool))
        .order_by_asc(Column::CreatedAt)
        .all(db)
        .await
}

pub async fn find(db: &DatabaseConnection, id: Uuid) -> Result<Option<Model>, DbErr> {
    Entity::find_by_id(id).one(db).await
}

/// 按 id 批量取；结果顺序与传入 id 一致，缺失的跳过。
pub async fn find_many(db: &DatabaseConnection, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = Entity::find().filter(Column::Id.is_in(ids.to_vec())).all(db).await?;
    Ok(ids.iter().filter_map(|id| rows.iter().find(|p| p.id == *id).cloned()).collect())
}

/// 按 kind 取全部策略（全局 danger 用）。
pub async fn find_by_kind(db: &DatabaseConnection, kind: &str) -> Result<Vec<Model>, DbErr> {
    Entity::find()
        .filter(Column::Kind.eq(kind))
        .order_by_asc(Column::CreatedAt)
        .all(db)
        .await
}

pub async fn create(
    db: &DatabaseConnection,
    name: &str,
    tool: &str,
    kind: &str,
    script: &str,
) -> Result<Model, DbErr> {
    if !kind_ok(kind) {
        return Err(DbErr::Custom(format!("unknown policy kind: {kind}")));
    }
    // 不变量：策略必须绑定具体工具，空 tool 无法被任何裁决命中
    if tool.is_empty() {
        return Err(DbErr::Custom("policy must be bound to a tool".into()));
    }
    ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name.to_string()),
        tool: Set(tool.to_string()),
        kind: Set(kind.to_string()),
        script: Set(script.to_string()),
        created_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await
}

/// 改脚本，可选改名 / 改归属工具 / 改 kind。
pub async fn update_script(
    db: &DatabaseConnection,
    id: Uuid,
    name: Option<&str>,
    tool: Option<&str>,
    kind: Option<&str>,
    script: &str,
) -> Result<Model, DbErr> {
    let row = Entity::find_by_id(id).one(db).await?.ok_or(DbErr::RecordNotFound("policy".into()))?;
    let mut am: ActiveModel = row.into();
    am.script = Set(script.to_string());
    if let Some(n) = name {
        am.name = Set(n.to_string());
    }
    if let Some(t) = tool {
        // 不变量：策略必须绑定具体工具；空串视为非法，不允许改成空归属
        if t.is_empty() {
            return Err(DbErr::Custom("policy must be bound to a tool".into()));
        }
        am.tool = Set(t.to_string());
    }
    if let Some(k) = kind.filter(|k| !k.is_empty()) {
        if !kind_ok(k) {
            return Err(DbErr::Custom(format!("unknown policy kind: {k}")));
        }
        am.kind = Set(k.to_string());
    }
    am.update(db).await
}

/// 删策略（用例由外键级联删）。返回是否删到。
pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<bool, DbErr> {
    Ok(Entity::delete_by_id(id).exec(db).await?.rows_affected > 0)
}
