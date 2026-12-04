//! 删除 `policy_test_cases` / `policies` / `lua_tools` 三张表。
//!
//! # 为什么删
//!
//! 角色被 SOP 取代之后，三样东西的**唯一真源都变成了 `sop.yaml`**：
//!
//! | 原来的表 | 现在住在 |
//! |---|---|
//! | `policies` / `policy_test_cases` | `SopSpec.policies`（用例内联在 `PolicyDef.cases`） |
//! | `lua_tools` | `SopSpec.scripts` |
//!
//! 代码侧已经没有任何引用：`repositories::policy` / `policy_case` / `lua_tool`
//! 三个模块已删，`api/policies.rs` 已删，`agent/loop.rs` 的 danger 策略只从
//! `spec.policies` 取。留着这三张表只会让人以为还有第二个来源。
//!
//! # 顺序与外键
//!
//! `policy_test_cases.policy_id` 有指向 `policies.id` 的外键（`ON DELETE CASCADE`），
//! 所以**必须先删子表**。反过来的话 SQLite 会先逐行级联删掉全部用例再删主表，
//! 结果一样但过程更危险 —— 一旦中途出错，用例已经没了、主表还在。
//!
//! 没有别的表引用这三张（已 grep `.to(Policies::Table` / `.to(LuaTools::Table`）。
//!
//! # down()
//!
//! 表结构原样建回来，但**数据不恢复**。被删掉的内容在迁移那一刻已经不在
//! 任何地方了（它的真源是磁盘上的 `sop.yaml`，不在库里）。重建空表只为了让
//! 旧代码能跑起来 —— 需要旧数据的场景请直接回滚文件，不要指望 down。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(Iden)]
enum Policies {
    Table,
}

#[derive(Iden)]
enum PolicyTestCases {
    Table,
}

#[derive(Iden)]
enum LuaTools {
    Table,
}

/// 三张表的列定义，`up()` 删表 / `down()` 建表都从这里取。
///
/// 用 `TableCreateStatement` 而不是手写 SQL：`down()` 必须和
/// `m20261129_000001_initial` 建出来的形状**逐字一致**，两边共用一份定义
/// 才不会写着写着就对不上。
fn policies_table() -> TableCreateStatement {
    Table::create()
        .table(Policies::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(Alias::new("id"))
                .uuid()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(Alias::new("name"))
                .text()
                .not_null()
                .unique_key(),
        )
        .col(
            ColumnDef::new(Alias::new("tool"))
                .text()
                .not_null()
                .default(""),
        )
        .col(ColumnDef::new(Alias::new("kind")).text().not_null())
        .col(ColumnDef::new(Alias::new("script")).text().not_null())
        .col(
            ColumnDef::new(Alias::new("created_at"))
                .timestamp_with_time_zone()
                .not_null(),
        )
        .to_owned()
}

fn policy_test_cases_table() -> TableCreateStatement {
    Table::create()
        .table(PolicyTestCases::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(Alias::new("id"))
                .uuid()
                .not_null()
                .primary_key(),
        )
        .col(ColumnDef::new(Alias::new("policy_id")).uuid().not_null())
        .col(ColumnDef::new(Alias::new("params")).json().not_null())
        .col(ColumnDef::new(Alias::new("expect")).text().not_null())
        .col(
            ColumnDef::new(Alias::new("source"))
                .text()
                .not_null()
                .default("ai"),
        )
        .col(
            ColumnDef::new(Alias::new("created_at"))
                .timestamp_with_time_zone()
                .not_null(),
        )
        .foreign_key(
            ForeignKey::create()
                .name("fk_policy_test_cases_policy")
                .from(PolicyTestCases::Table, Alias::new("policy_id"))
                .to(Policies::Table, Alias::new("id"))
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn lua_tools_table() -> TableCreateStatement {
    Table::create()
        .table(LuaTools::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(Alias::new("id"))
                .uuid()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(Alias::new("name"))
                .text()
                .not_null()
                .unique_key(),
        )
        .col(
            ColumnDef::new(Alias::new("chinese_name"))
                .text()
                .not_null()
                .default(""),
        )
        // `group` 是 SQL 保留字，经 Iden/Alias 会自动加引号。
        .col(
            ColumnDef::new(Alias::new("group"))
                .text()
                .not_null()
                .default(""),
        )
        .col(
            ColumnDef::new(Alias::new("description"))
                .text()
                .not_null()
                .default(""),
        )
        .col(ColumnDef::new(Alias::new("parameters")).json().not_null())
        .col(ColumnDef::new(Alias::new("script")).text().not_null())
        .col(ColumnDef::new(Alias::new("params_html")).text().null())
        .col(ColumnDef::new(Alias::new("result_html")).text().null())
        .col(
            ColumnDef::new(Alias::new("created_at"))
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(
            ColumnDef::new(Alias::new("updated_at"))
                .timestamp_with_time_zone()
                .not_null(),
        )
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 先删子表，再删父表。索引随表一起消失，不必单独 drop。
        manager
            .drop_table(Table::drop().table(PolicyTestCases::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Policies::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(LuaTools::Table).to_owned())
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 建表顺序与删相反：父表先有，子表才能挂外键。
        manager.create_table(policies_table()).await?;
        manager.create_table(policy_test_cases_table()).await?;
        manager.create_table(lua_tools_table()).await?;

        // 索引不属于表定义，得单独补。名字与 initial 迁移保持一致。
        manager
            .create_index(
                Index::create()
                    .name("policy_test_cases_policy_id_idx")
                    .table(PolicyTestCases::Table)
                    .col(Alias::new("policy_id"))
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}
