//! 流程进度数据访问层（SeaORM）。
//!
//! 只存「走过哪」—— 节点和连线的定义在 SOP 文件里（`src/sop/`），不在 DB。
//! 当前位置在 `sessions.step_id`，这张表只是轨迹。
//!
//! **实体即 DTO**：`entity::frame::Model` 带 serde，直接返回给上层。

pub mod entity;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, Set, TransactionTrait,
};
use uuid::Uuid;

pub use entity::frame::Model as Frame;

pub struct FrameRepository;

impl FrameRepository {
    /// 追加一条「走到某节点」的记录。只增不改。
    ///
    /// 只记轨迹。**判断当前位置别读它**，读 `sessions.step_id` —— 见 [`Self::commit_position`]。
    pub async fn append<C: ConnectionTrait>(
        db: &C,
        session_id: Uuid,
        step_id: Uuid,
        payload: serde_json::Value,
    ) -> Result<Frame, sea_orm::DbErr> {
        let am = entity::frame::ActiveModel {
            session_id: Set(session_id),
            step_id: Set(step_id),
            payload: Set(payload),
            created_at: Set(chrono::Utc::now()),
            ..Default::default()
        };
        am.insert(db).await
    }

    /// 推进当前位置：改会话的 `step_id` + 记一条轨迹，**同一个事务**。
    ///
    /// 两件事必须一起成或一起败。分开写就会出现「轨迹记了、位置没改」，
    /// 或者反过来 —— 而这两份数据一旦不一致，谁也说不清流程到底在哪。
    pub async fn commit_position(
        db: &DatabaseConnection,
        session_id: Uuid,
        step_id: Uuid,
    ) -> Result<Frame, sea_orm::DbErr> {
        let txn = db.begin().await?;
        crate::repositories::session::SessionRepository::set_step(&txn, session_id, Some(step_id))
            .await?;
        let frame = Self::append(&txn, session_id, step_id, serde_json::json!({})).await?;
        txn.commit().await?;
        Ok(frame)
    }

    /// 给某条记录挂一个错误说明（不改位置，只往 payload 里补 `error`）。
    ///
    /// 为什么要落库：广播是一次性的，用户刷新页面时早就错过了。
    /// 把「为什么停在这」写进当前位置那条 frame，`flow_state` 每次读最后一条
    /// 都能把它带出来 —— 界面才说得清是卡住了还是走完了。
    pub async fn set_error(
        db: &DatabaseConnection,
        id: i64,
        err: &str,
    ) -> Result<(), sea_orm::DbErr> {
        let Some(frame) = entity::frame::Entity::find_by_id(id).one(db).await? else {
            return Ok(());
        };
        // 保留 payload 里已有的键，只补 / 覆盖 `error`。
        let mut payload = match frame.payload.clone() {
            serde_json::Value::Object(m) => m,
            _ => serde_json::Map::new(),
        };
        payload.insert(
            "error".to_string(),
            serde_json::Value::String(err.to_string()),
        );

        let mut am: entity::frame::ActiveModel = frame.into();
        am.payload = Set(serde_json::Value::Object(payload));
        am.update(db).await?;
        Ok(())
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
