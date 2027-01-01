//! 删除 `instructions` 表（指令库）。
//!
//! # 为什么删
//!
//! 指令库与 SOP 的指令节点重复：现在一律「基于场景」，指令的唯一真源是
//! `sop.yaml` 里的 `send_command` 节点。输入框的 `#` 补全保留，但候选来源
//! 只剩用户历史消息（`/api/history/user`）。
//!
//! 代码侧已无引用：`repositories::instruction` 已删，`api/instructions.rs` 已删，
//! 路由 `/api/instructions*` 已删。
//!
//! # down()
//!
//! 表结构 + `idx_instructions_ranking` 索引按 `m20261129_000001_initial`
//! 逐字建回，但**数据不恢复**。需要旧数据的场景请直接回滚文件。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(Iden)]
enum Instructions {
    Table,
    Id,
    Content,
    Note,
    UseCount,
    LastUsedAt,
    CreatedAt,
    UpdatedAt,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 索引随表一起消失，不必单独 drop。
        manager
            .drop_table(Table::drop().table(Instructions::Table).to_owned())
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 与 m20261129_000001_initial::create_instructions 逐字一致。
        manager
            .create_table(
                Table::create()
                    .table(Instructions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Instructions::Id)
                            .big_integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Instructions::Content).text().not_null())
                    .col(
                        ColumnDef::new(Instructions::Note)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(Instructions::UseCount)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Instructions::LastUsedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Instructions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Instructions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_instructions_ranking")
                    .table(Instructions::Table)
                    .col((Instructions::UseCount, IndexOrder::Desc))
                    .col((Instructions::LastUsedAt, IndexOrder::Desc))
                    .col((Instructions::CreatedAt, IndexOrder::Desc))
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}
