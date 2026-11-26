//! 基础域：`work_modes` / `roles` / `sessions` / `branches` / `messages` /
//! `session_roles` / `instructions`。
//!
//! 按 `mod.rs` 文件头的标准写成**最终态**建表：没有历史遗留的加列/改名步骤。
//! 建表顺序由外键依赖决定：
//! `work_modes` → `roles` → `sessions` → `branches` / `messages` / `session_roles`。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ── work_modes：元工具路径的放行策略 ─────────────────────
        manager
            .create_table(
                Table::create()
                    .table(WorkModes::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(WorkModes::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(WorkModes::Name).text().not_null())
                    .col(
                        ColumnDef::new(WorkModes::ToolAutoRun)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(
                        ColumnDef::new(WorkModes::ToolPolicies)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(
                        ColumnDef::new(WorkModes::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(WorkModes::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ── roles ───────────────────────────────────────────────
        // id 由应用层 Uuid::new_v4() 生成，不用 gen_random_uuid()（SQLite 没有）。
        manager
            .create_table(
                Table::create()
                    .table(Roles::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Roles::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Roles::Name).string_len(255).not_null().unique_key())
                    .col(
                        ColumnDef::new(Roles::SystemPrompt)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(Roles::Tools)
                            .json()
                            .not_null()
                            .default(Expr::cust("'[]'")),
                    )
                    .col(ColumnDef::new(Roles::DefaultModelId).text().null())
                    .col(ColumnDef::new(Roles::DefaultModeId).uuid().null())
                    .col(
                        ColumnDef::new(Roles::StateSelection)
                            .json()
                            .not_null()
                            .default(Expr::cust("'[]'")),
                    )
                    .col(
                        ColumnDef::new(Roles::MetaTools)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(ColumnDef::new(Roles::StartStepId).uuid().null())
                    .col(
                        ColumnDef::new(Roles::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_roles_default_mode")
                            .from(Roles::Table, Roles::DefaultModeId)
                            .to(WorkModes::Table, WorkModes::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_roles_name")
                    .table(Roles::Table)
                    .col(Roles::Name)
                    .to_owned(),
            )
            .await?;

        // ── sessions ────────────────────────────────────────────
        // state_selection 可空：NULL = 跟随角色默认，`[]` = 明确不要任何状态。
        // trust_level 可空：NULL = 跟随默认档，不是「第 1 档」。
        // win_from / win_summarize 是绝对轮次，0 = 不排除 / 不简写。
        manager
            .create_table(
                Table::create()
                    .table(Sessions::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Sessions::Id).uuid().not_null().primary_key())
                    .col(
                        ColumnDef::new(Sessions::Title)
                            .string_len(255)
                            .not_null()
                            .default(""),
                    )
                    .col(ColumnDef::new(Sessions::StateSelection).json().null())
                    .col(ColumnDef::new(Sessions::TrustLevel).small_integer().null())
                    .col(ColumnDef::new(Sessions::ModeId).uuid().null())
                    .col(ColumnDef::new(Sessions::ActiveBranchId).uuid().null())
                    .col(
                        ColumnDef::new(Sessions::WinFrom)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Sessions::WinSummarize)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Sessions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Sessions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_sessions_mode")
                            .from(Sessions::Table, Sessions::ModeId)
                            .to(WorkModes::Table, WorkModes::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_sessions_updated")
                    .table(Sessions::Table)
                    .col((Sessions::UpdatedAt, IndexOrder::Desc))
                    .to_owned(),
            )
            .await?;

        // ── branches：真分叉出来的分支（根分支不建行）────────────
        manager
            .create_table(
                Table::create()
                    .table(Branches::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Branches::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Branches::SessionId).uuid().not_null())
                    .col(ColumnDef::new(Branches::ForkAt).uuid().not_null())
                    .col(
                        ColumnDef::new(Branches::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_branches_session")
                            .from(Branches::Table, Branches::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_branches_session")
                    .table(Branches::Table)
                    .col(Branches::SessionId)
                    .to_owned(),
            )
            .await?;

        // ── messages ────────────────────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(Messages::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Messages::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Messages::SessionId).uuid().not_null())
                    // role 只有两个合法值（列级 CHECK）。
                    .col(
                        ColumnDef::new(Messages::Role)
                            .string_len(20)
                            .not_null()
                            .check(Expr::col(Messages::Role).is_in(["user", "assistant"])),
                    )
                    .col(
                        ColumnDef::new(Messages::Content)
                            .json()
                            .not_null()
                            .default(Expr::cust("'[]'")),
                    )
                    .col(ColumnDef::new(Messages::RoleId).uuid().null())
                    .col(ColumnDef::new(Messages::ModelId).text().null())
                    // action：NULL 合法（= 没标记，等价 keep）。
                    .col(
                        ColumnDef::new(Messages::Action)
                            .string_len(20)
                            .null()
                            .check(
                                Expr::col(Messages::Action).is_null().or(
                                    Expr::col(Messages::Action).is_in([
                                        "keep",
                                        "compress",
                                        "summarize",
                                        "exclude",
                                    ]),
                                ),
                            ),
                    )
                    .col(ColumnDef::new(Messages::CompressSummary).text().null())
                    .col(ColumnDef::new(Messages::SummarizeText).text().null())
                    .col(ColumnDef::new(Messages::Branch).uuid().null())
                    .col(
                        ColumnDef::new(Messages::InputTokens)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Messages::OutputTokens)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Messages::CacheReadInputTokens)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Messages::CacheCreationInputTokens)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Messages::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_messages_session")
                            .from(Messages::Table, Messages::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_messages_role")
                            .from(Messages::Table, Messages::RoleId)
                            .to(Roles::Table, Roles::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_messages_session")
                    .table(Messages::Table)
                    .col(Messages::SessionId)
                    .col(Messages::CreatedAt)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_messages_branch")
                    .table(Messages::Table)
                    .col(Messages::SessionId)
                    .col(Messages::Branch)
                    .col(Messages::CreatedAt)
                    .to_owned(),
            )
            .await?;

        // ── session_roles：会话内的角色切换历史 ────────────────
        manager
            .create_table(
                Table::create()
                    .table(SessionRoles::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(SessionRoles::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(SessionRoles::SessionId).uuid().not_null())
                    .col(ColumnDef::new(SessionRoles::RoleId).uuid().not_null())
                    .col(
                        ColumnDef::new(SessionRoles::SwitchedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_session_roles_session")
                            .from(SessionRoles::Table, SessionRoles::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_session_roles_role")
                            .from(SessionRoles::Table, SessionRoles::RoleId)
                            .to(Roles::Table, Roles::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_session_roles_session")
                    .table(SessionRoles::Table)
                    .col(SessionRoles::SessionId)
                    .col(SessionRoles::SwitchedAt)
                    .to_owned(),
            )
            .await?;

        // ── instructions：指令库 ───────────────────────────────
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
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Instructions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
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

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 逆外键依赖顺序删。
        manager
            .drop_table(Table::drop().table(Instructions::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(SessionRoles::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Messages::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Branches::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Sessions::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Roles::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(WorkModes::Table).if_exists().to_owned())
            .await?;
        Ok(())
    }
}

#[derive(Iden)]
enum WorkModes {
    Table,
    Id,
    Name,
    ToolAutoRun,
    ToolPolicies,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum Roles {
    Table,
    Id,
    Name,
    SystemPrompt,
    Tools,
    DefaultModelId,
    DefaultModeId,
    StateSelection,
    MetaTools,
    StartStepId,
    CreatedAt,
}

#[derive(Iden)]
enum Sessions {
    Table,
    Id,
    Title,
    StateSelection,
    TrustLevel,
    ModeId,
    ActiveBranchId,
    WinFrom,
    WinSummarize,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum Branches {
    Table,
    Id,
    SessionId,
    ForkAt,
    CreatedAt,
}

#[derive(Iden)]
enum Messages {
    Table,
    Id,
    SessionId,
    Role,
    Content,
    RoleId,
    ModelId,
    Action,
    CompressSummary,
    SummarizeText,
    Branch,
    InputTokens,
    OutputTokens,
    CacheReadInputTokens,
    CacheCreationInputTokens,
    CreatedAt,
}

#[derive(Iden)]
enum SessionRoles {
    Table,
    Id,
    SessionId,
    RoleId,
    SwitchedAt,
}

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
