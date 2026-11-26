//! 流程域数据访问层（SeaORM）。
//!
//! 只做 DB 读写，不含业务判断 —— 执行器的编排在 `src/flow/` 里。
//!
//! **实体即 DTO**：`entity::step::Model` 等带 serde，直接返回给上层，不再转换。
//!
//! **角色即流**：没有 `FlowRepository`。一张流的所有者就是 `roles` 表里的一行，
//! 起点节点记在 `roles.start_step_id`（读写见 `repositories/role.rs`）。

pub mod entity;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};
use uuid::Uuid;

pub use entity::connect::Model as FlowConnect;
pub use entity::frame::Model as Frame;
pub use entity::step::Model as FlowStep;

pub struct StepRepository;

impl StepRepository {
    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: Uuid,
    ) -> Result<Option<FlowStep>, sea_orm::DbErr> {
        entity::step::Entity::find_by_id(id).one(db).await
    }

    pub async fn create(
        db: &DatabaseConnection,
        role_id: Uuid,
        r#type: &str,
        title: &str,
        config: serde_json::Value,
    ) -> Result<FlowStep, sea_orm::DbErr> {
        let am = entity::step::ActiveModel {
            id: Set(Uuid::new_v4()),
            role_id: Set(role_id),
            r#type: Set(r#type.to_string()),
            title: Set(title.to_string()),
            config: Set(config),
            ..Default::default()
        };
        am.insert(db).await
    }

    /// 某角色的全部节点。
    pub async fn list_by_role(
        db: &DatabaseConnection,
        role_id: Uuid,
    ) -> Result<Vec<FlowStep>, sea_orm::DbErr> {
        entity::step::Entity::find()
            .filter(entity::step::Column::RoleId.eq(role_id))
            .order_by_asc(entity::step::Column::CreatedAt)
            .all(db)
            .await
    }

    /// 改节点。三个字段都可选。
    pub async fn update(
        db: &DatabaseConnection,
        id: Uuid,
        r#type: Option<String>,
        title: Option<String>,
        config: Option<serde_json::Value>,
    ) -> Result<FlowStep, sea_orm::DbErr> {
        let mut am: entity::step::ActiveModel = entity::step::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or(sea_orm::DbErr::RecordNotFound("step".into()))?
            .into();
        if let Some(t) = r#type {
            am.r#type = Set(t);
        }
        if let Some(t) = title {
            am.title = Set(t);
        }
        if let Some(c) = config {
            am.config = Set(c);
        }
        am.update(db).await
    }

    /// 删节点，连带删掉挂在它身上的连线；它若是 start 就把角色的 start 清空。
    pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<(), sea_orm::DbErr> {
        let Some(step) = entity::step::Entity::find_by_id(id).one(db).await? else {
            return Ok(());
        };
        entity::connect::Entity::delete_many()
            .filter(
                sea_orm::Condition::any()
                    .add(entity::connect::Column::SourceStepId.eq(id))
                    .add(entity::connect::Column::TargetStepId.eq(id)),
            )
            .exec(db)
            .await?;
        // start 节点被删 → 把角色的 start_step_id 清掉，否则流指着一个不存在的节点
        crate::repositories::role_flow::clear_start_if(db, step.role_id, id).await?;
        entity::step::Entity::delete_by_id(id).exec(db).await?;
        Ok(())
    }
}

pub struct ConnectRepository;

impl ConnectRepository {
    /// 某节点的所有下游连线。
    pub async fn downstream(
        db: &DatabaseConnection,
        source_step_id: Uuid,
    ) -> Result<Vec<FlowConnect>, sea_orm::DbErr> {
        entity::connect::Entity::find()
            .filter(entity::connect::Column::SourceStepId.eq(source_step_id))
            .all(db)
            .await
    }

    /// `source → target` 这条边是否存在。
    pub async fn exists(
        db: &DatabaseConnection,
        source_step_id: Uuid,
        target_step_id: Uuid,
    ) -> Result<bool, sea_orm::DbErr> {
        Ok(entity::connect::Entity::find()
            .filter(entity::connect::Column::SourceStepId.eq(source_step_id))
            .filter(entity::connect::Column::TargetStepId.eq(target_step_id))
            .one(db)
            .await?
            .is_some())
    }

    /// 某角色的全部连线。
    pub async fn list_by_role(
        db: &DatabaseConnection,
        role_id: Uuid,
    ) -> Result<Vec<FlowConnect>, sea_orm::DbErr> {
        entity::connect::Entity::find()
            .filter(entity::connect::Column::RoleId.eq(role_id))
            .all(db)
            .await
    }

    pub async fn create(
        db: &DatabaseConnection,
        role_id: Uuid,
        source_step_id: Uuid,
        target_step_id: Uuid,
        label: Option<String>,
    ) -> Result<FlowConnect, sea_orm::DbErr> {
        let am = entity::connect::ActiveModel {
            id: Set(Uuid::new_v4()),
            role_id: Set(role_id),
            source_step_id: Set(source_step_id),
            target_step_id: Set(target_step_id),
            label: Set(label),
        };
        am.insert(db).await
    }

    /// 改连线 label（`None` = 不改）。
    pub async fn update_label(
        db: &DatabaseConnection,
        id: Uuid,
        label: Option<String>,
    ) -> Result<FlowConnect, sea_orm::DbErr> {
        let mut am: entity::connect::ActiveModel = entity::connect::Entity::find_by_id(id)
            .one(db)
            .await?
            .ok_or(sea_orm::DbErr::RecordNotFound("connect".into()))?
            .into();
        if let Some(l) = label {
            am.label = Set(Some(l));
        }
        am.update(db).await
    }

    pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<(), sea_orm::DbErr> {
        entity::connect::Entity::delete_by_id(id).exec(db).await?;
        Ok(())
    }
}

pub struct FrameRepository;

impl FrameRepository {
    /// 追加一条「走到某节点」的记录。只增不改。
    pub async fn append(
        db: &DatabaseConnection,
        session_id: Uuid,
        role_id: Uuid,
        step_id: Uuid,
        payload: serde_json::Value,
    ) -> Result<Frame, sea_orm::DbErr> {
        let am = entity::frame::ActiveModel {
            session_id: Set(session_id),
            role_id: Set(role_id),
            step_id: Set(step_id),
            payload: Set(payload),
            ..Default::default()
        };
        am.insert(db).await
    }

    /// 会话当前位置 = 最后一条记录。
    pub async fn current(
        db: &DatabaseConnection,
        session_id: Uuid,
    ) -> Result<Option<Frame>, sea_orm::DbErr> {
        entity::frame::Entity::find()
            .filter(entity::frame::Column::SessionId.eq(session_id))
            .order_by_desc(entity::frame::Column::Id)
            .one(db)
            .await
    }

    /// 完整轨迹（升序）。
    pub async fn history(
        db: &DatabaseConnection,
        session_id: Uuid,
    ) -> Result<Vec<Frame>, sea_orm::DbErr> {
        entity::frame::Entity::find()
            .filter(entity::frame::Column::SessionId.eq(session_id))
            .order_by_asc(entity::frame::Column::Id)
            .all(db)
            .await
    }
}
