//! 流程域实体：`flow_steps` / `flow_connects` / `flow_frames`。
//!
//! **角色即流**：这三张表的所有者列叫 `role_id`，不是 `flow_id` —— 一张流就是
//! 一个角色，没有独立的 `flows` 表。起点节点记在 `roles.start_step_id`。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

pub mod step {
    use super::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "flow_steps")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub role_id: Uuid,
        pub r#type: String,
        pub title: String,
        pub config: Json,
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}

    impl Model {
        pub fn step_type(&self) -> Option<crate::models::flow::StepType> {
            crate::models::flow::StepType::parse(&self.r#type)
        }
    }
}

pub mod connect {
    use super::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "flow_connects")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub role_id: Uuid,
        pub source_step_id: Uuid,
        pub target_step_id: Uuid,
        pub label: Option<String>,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod frame {
    use super::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "flow_frames")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub session_id: Uuid,
        pub role_id: Uuid,
        pub step_id: Uuid,
        pub payload: Json,
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}

    impl Model {
        /// 队列里待执行的一帧：只需要会话和节点，其余留空。
        pub fn new(session_id: Uuid, step_id: Uuid) -> Self {
            Self {
                id: 0,
                session_id,
                role_id: Uuid::nil(),
                step_id,
                payload: serde_json::Value::Null,
                created_at: chrono::Utc::now(),
            }
        }
    }
}
