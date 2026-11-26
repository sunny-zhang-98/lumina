//! 角色上的流程字段读写：`roles.start_step_id` / `roles.default_mode_id`。
//!
//! 单独一个模块而不塞进 `repositories/role.rs`：这里只碰这两列，和其他角色字段
//! 的增删改查分开看更清楚。
//!
//! 全部用 SeaORM 的 Entity / ActiveModel，不写 SQL字符串 —— 这样 PG 和 SQLite
//! 共用同一份代码，占位符与方言差异由 SeaORM 处理。

use sea_orm::{
    ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter,
    sea_query::Expr,
};
use uuid::Uuid;

use super::role::{Column, Entity};

/// 把 `role_id` 的 start 节点设成 `step_id`；传 `None` 即清空。
///
/// 角色不存在时什么也不做（旧行为：UPDATE 影响 0 行也算成功）。
pub async fn set_start(
    db: &DatabaseConnection,
    role_id: Uuid,
    step_id: Option<Uuid>,
) -> Result<(), DbErr> {
    Entity::update_many()
        .col_expr(Column::StartStepId, sea_orm::sea_query::Expr::value(step_id))
        .filter(Column::Id.eq(role_id))
        .exec(db)
        .await?;
    Ok(())
}

/// 删节点时用：只有当它的 start 正好是 `step_id` 才清空。
///
/// 「条件清空」而不是无条件清空 —— 删的是别的节点时不该把 start 抹掉。
pub async fn clear_start_if(
    db: &DatabaseConnection,
    role_id: Uuid,
    step_id: Uuid,
) -> Result<(), DbErr> {
    Entity::update_many()
        .col_expr(
            Column::StartStepId,
            sea_orm::sea_query::Expr::value(Option::<Uuid>::None),
        )
        .filter(Column::Id.eq(role_id))
        .filter(Column::StartStepId.eq(step_id))
        .exec(db)
        .await?;
    Ok(())
}

/// 读角色的默认工作模式。角色不存在返回 `None`。
pub async fn mode_id(db: &DatabaseConnection, role_id: Uuid) -> Result<Option<Uuid>, DbErr> {
    let row = Entity::find_by_id(role_id).one(db).await?;
    Ok(row.and_then(|r| r.default_mode_id))
}

/// 设置角色的默认工作模式。传 `None` 即清空（那时间接调用一律拒绝）。
pub async fn set_mode(
    db: &DatabaseConnection,
    role_id: Uuid,
    mode_id: Option<Uuid>,
) -> Result<(), DbErr> {
    Entity::update_many()
        .col_expr(
            Column::DefaultModeId,
            sea_orm::sea_query::Expr::value(mode_id),
        )
        .filter(Column::Id.eq(role_id))
        .exec(db)
        .await?;
    Ok(())
}

/// 读角色的 start 节点。
///
/// 外层 `None` = 角色不存在；内层 `None` = 角色存在但没设起点。
pub async fn start_step_id(
    db: &DatabaseConnection,
    role_id: Uuid,
) -> Result<Option<Option<Uuid>>, DbErr> {
    let row = Entity::find_by_id(role_id).one(db).await?;
    Ok(row.map(|r| r.start_step_id))
}
