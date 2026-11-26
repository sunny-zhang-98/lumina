//! 插件域 + 策略域：`plugins` / `policies` / `policy_test_cases`。
//!
//! `plugins` 按 v2 精简后的形态建表（v1 的 `label` / `base_url` / `token` /
//! `status` / `last_error` 已废弃，不再建）：这张表只是「曾经接入过谁」的缓存，
//! 工具和运行时状态都来自活的 WebSocket 连接。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ── plugins：插件类型级缓存（不含实例）──────────────────
        manager
            .create_table(
                Table::create()
                    .table(Plugins::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Plugins::Id).uuid().not_null().primary_key())
                    .col(
                        ColumnDef::new(Plugins::PluginId)
                            .string_len(64)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(Plugins::Version)
                            .string_len(64)
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(Plugins::ProtocolVersion)
                            .string_len(16)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Plugins::Manifest)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(ColumnDef::new(Plugins::LastSeenAt).timestamp_with_time_zone().null())
                    .col(
                        ColumnDef::new(Plugins::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ── policies：全局策略（一段 Lua + kind）─────────────────
        // kind 取值由应用层校验（crate::repositories::policy::KINDS）。
        // 不写 CHECK 约束：三种 kind 的语义还在变，DDL 里钉死反而碍事。
        manager
            .create_table(
                Table::create()
                    .table(Policies::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Policies::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Policies::Name).text().not_null().unique_key())
                    .col(
                        ColumnDef::new(Policies::Tool)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(ColumnDef::new(Policies::Kind).text().not_null())
                    .col(ColumnDef::new(Policies::Script).text().not_null())
                    .col(
                        ColumnDef::new(Policies::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ── policy_test_cases：策略的测试用例 ────────────────────
        manager
            .create_table(
                Table::create()
                    .table(PolicyTestCases::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(PolicyTestCases::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(PolicyTestCases::PolicyId).uuid().not_null())
                    .col(ColumnDef::new(PolicyTestCases::Params).json().not_null())
                    .col(ColumnDef::new(PolicyTestCases::Expect).text().not_null())
                    .col(
                        ColumnDef::new(PolicyTestCases::Source)
                            .text()
                            .not_null()
                            .default("ai"),
                    )
                    .col(
                        ColumnDef::new(PolicyTestCases::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_policy_test_cases_policy")
                            .from(PolicyTestCases::Table, PolicyTestCases::PolicyId)
                            .to(Policies::Table, Policies::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("policy_test_cases_policy_id_idx")
                    .table(PolicyTestCases::Table)
                    .col(PolicyTestCases::PolicyId)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(PolicyTestCases::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(Policies::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Plugins::Table).if_exists().to_owned())
            .await?;
        Ok(())
    }
}

#[derive(Iden)]
enum Plugins {
    Table,
    Id,
    PluginId,
    Version,
    ProtocolVersion,
    Manifest,
    LastSeenAt,
    UpdatedAt,
}

#[derive(Iden)]
enum Policies {
    Table,
    Id,
    Name,
    Tool,
    Kind,
    Script,
    CreatedAt,
}

#[derive(Iden)]
enum PolicyTestCases {
    Table,
    Id,
    PolicyId,
    Params,
    Expect,
    Source,
    CreatedAt,
}
