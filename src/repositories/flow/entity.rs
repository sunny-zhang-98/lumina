//! 流程域实体：`flow_frames`（走过的轨迹）。
//!
//! 节点和连线定义都在 SOP 文件里（`src/sop/`），DB 只存轨迹。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

pub mod frame {
    use super::*;

    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "flow_frames")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub session_id: Uuid,
        pub step_id: Uuid,
        pub payload: Json,
        pub created_at: DateTimeUtc,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}

}
