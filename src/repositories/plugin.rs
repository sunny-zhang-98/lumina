//! `plugins` 表的读写（SeaORM）。
//!
//! v2 里这张表**不是**运行时状态的来源 —— 工具和状态都来自活的 WebSocket 连接。
//! 它只是一份「曾经接入过谁」的缓存：插件连上时写清单，断开时更新 `last_seen_at`。
//! 进程重启后不会据此重建任何东西（v1 会，见 `PluginManager::restore_from_db`，
//! v2 已删除），插件重连即恢复。
//!
//! 表由早期迁移创建，列比这里映射的多（`label` / `base_url` / `token` /
//! `status` / `last_error`）—— 那些是 v1 的遗留，v2 不再写，实体里也不映射。

use sea_orm::entity::prelude::*;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveModelTrait, DatabaseConnection, DbErr, EntityTrait, QueryOrder, Set};
use serde_json::Value;

/// `plugins` 表的一行。注意这里是**插件类型**级别的信息，不含实例。
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "plugins")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub plugin_id: String,
    pub version: String,
    pub protocol_version: String,
    /// 上次见到时的清单（工具 + 状态），供离线插件在面板上展示
    pub manifest: Json,
    pub last_seen_at: Option<DateTimeUtc>,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// 兼容别名：外部（`api/plugins.rs`）一直叫它 `PluginRow`。
pub type PluginRow = Model;

pub struct PluginRepository;

impl PluginRepository {
    /// 记住一个插件的清单（按 plugin_id 幂等），并刷新 `last_seen_at`。
    pub async fn upsert(
        db: &DatabaseConnection,
        plugin_id: &str,
        version: &str,
        protocol_version: &str,
        manifest: &Value,
    ) -> Result<(), DbErr> {
        let now = chrono::Utc::now();
        let am = ActiveModel {
            id: Set(Uuid::new_v4()),
            plugin_id: Set(plugin_id.to_string()),
            version: Set(version.to_string()),
            protocol_version: Set(protocol_version.to_string()),
            manifest: Set(manifest.clone()),
            last_seen_at: Set(Some(now)),
            updated_at: Set(now),
        };
        // 冲突键是 `plugin_id` 上�� UNIQUE（不是主键），所以要显式给 ON CONFLICT。
        Entity::insert(am)
            .on_conflict(
                OnConflict::column(Column::PluginId)
                    .update_columns([
                        Column::Version,
                        Column::ProtocolVersion,
                        Column::Manifest,
                        Column::LastSeenAt,
                        Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec(db)
            .await?;
        Ok(())
    }

    /// 插件断开时调用。只更新活跃时间，**不清空清单** ——
    /// 离线插件仍要在面板上显示上次提供了什么。
    pub async fn touch_last_seen(db: &DatabaseConnection, plugin_id: &str) -> Result<(), DbErr> {
        let now = chrono::Utc::now();
        Entity::update_many()
            .col_expr(Column::LastSeenAt, sea_orm::sea_query::Expr::value(now))
            .col_expr(Column::UpdatedAt, sea_orm::sea_query::Expr::value(now))
            .filter(Column::PluginId.eq(plugin_id))
            .exec(db)
            .await?;
        Ok(())
    }

    pub async fn list_all(db: &DatabaseConnection) -> Result<Vec<Model>, DbErr> {
        Entity::find().order_by_asc(Column::PluginId).all(db).await
    }

    /// 删除记录（清理不再使用的插件留下的缓存）。**不摘工具** ——
    /// 在线插件的工具归连接管，调用方要自己先确认它已经离线。
    pub async fn delete(db: &DatabaseConnection, plugin_id: &str) -> Result<bool, DbErr> {
        let result = Entity::delete_many()
            .filter(Column::PluginId.eq(plugin_id))
            .exec(db)
            .await?;
        Ok(result.rows_affected > 0)
    }
}
