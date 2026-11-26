//! 流程域 + 软工具：`flow_steps` / `flow_connects` / `flow_frames` / `lua_tools`。
//!
//! **角色即流**：没有独立的 `flows` 表，一张流就是一个角色；起点记在
//! `roles.start_step_id`。因此三张流程表的所有者列叫 `role_id`，外键指向 `roles(id)`。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ── flow_steps：节点（type + config）────────────────────
        manager
            .create_table(
                Table::create()
                    .table(FlowSteps::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(FlowSteps::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(FlowSteps::RoleId).uuid().not_null())
                    .col(ColumnDef::new(FlowSteps::Type).text().not_null())
                    .col(
                        ColumnDef::new(FlowSteps::Title)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(FlowSteps::Config)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(
                        ColumnDef::new(FlowSteps::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("flow_steps_role_id_fkey")
                            .from(FlowSteps::Table, FlowSteps::RoleId)
                            .to(Roles::Table, Roles::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_flow_steps_flow")
                    .table(FlowSteps::Table)
                    .col(FlowSteps::RoleId)
                    .to_owned(),
            )
            .await?;

        // ── flow_connects：有向边 ────────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(FlowConnects::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(FlowConnects::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(FlowConnects::RoleId).uuid().not_null())
                    .col(ColumnDef::new(FlowConnects::SourceStepId).uuid().not_null())
                    .col(ColumnDef::new(FlowConnects::TargetStepId).uuid().not_null())
                    .col(ColumnDef::new(FlowConnects::Label).text().null())
                    .foreign_key(
                        ForeignKey::create()
                            .name("flow_connects_role_id_fkey")
                            .from(FlowConnects::Table, FlowConnects::RoleId)
                            .to(Roles::Table, Roles::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_flow_connects_source")
                    .table(FlowConnects::Table)
                    .col(FlowConnects::SourceStepId)
                    .to_owned(),
            )
            .await?;

        // ── flow_frames：执行轨迹（只增不改，最后一条 = 当前位置）──
        // 不建外键：轨迹是日志，不该因为节点/会话被删而回滚。
        manager
            .create_table(
                Table::create()
                    .table(FlowFrames::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(FlowFrames::Id)
                            .big_integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(FlowFrames::SessionId).uuid().not_null())
                    .col(ColumnDef::new(FlowFrames::RoleId).uuid().not_null())
                    .col(ColumnDef::new(FlowFrames::StepId).uuid().not_null())
                    .col(
                        ColumnDef::new(FlowFrames::Payload)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(
                        ColumnDef::new(FlowFrames::CreatedAt)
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
                    .name("idx_flow_frames_session")
                    .table(FlowFrames::Table)
                    .col(FlowFrames::SessionId)
                    .col(FlowFrames::Id)
                    .to_owned(),
            )
            .await?;

        // ── lua_tools：Lua 组合工具（软工具）────────────────────
        // `group` 是 SQL 保留字，列名用 Iden 枚举的 Group，SeaORM 会自动加引号。
        manager
            .create_table(
                Table::create()
                    .table(LuaTools::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(LuaTools::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(LuaTools::Name).text().not_null().unique_key())
                    .col(
                        ColumnDef::new(LuaTools::ChineseName)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(LuaTools::Group)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(LuaTools::Description)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(ColumnDef::new(LuaTools::Parameters).json().not_null())
                    .col(ColumnDef::new(LuaTools::Script).text().not_null())
                    .col(ColumnDef::new(LuaTools::ParamsHtml).text().null())
                    .col(ColumnDef::new(LuaTools::ResultHtml).text().null())
                    .col(
                        ColumnDef::new(LuaTools::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(LuaTools::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(LuaTools::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(FlowFrames::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(FlowConnects::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(FlowSteps::Table).if_exists().to_owned())
            .await?;
        Ok(())
    }
}

// 引用 `000001_base` 里的 `roles` 表（外键目标），单独声明一份 Iden。
#[derive(Iden)]
enum Roles {
    Table,
    Id,
}

#[derive(Iden)]
enum FlowSteps {
    Table,
    Id,
    RoleId,
    Type,
    Title,
    Config,
    CreatedAt,
}

#[derive(Iden)]
enum FlowConnects {
    Table,
    Id,
    RoleId,
    SourceStepId,
    TargetStepId,
    Label,
}

#[derive(Iden)]
enum FlowFrames {
    Table,
    Id,
    SessionId,
    RoleId,
    StepId,
    Payload,
    CreatedAt,
}

#[derive(Iden)]
enum LuaTools {
    Table,
    Id,
    Name,
    ChineseName,
    Group,
    Description,
    Parameters,
    Script,
    ParamsHtml,
    ResultHtml,
    CreatedAt,
    UpdatedAt,
}
