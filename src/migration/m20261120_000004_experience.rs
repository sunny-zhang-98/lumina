//! 经验域：灵感 / 目标 / 结论 / 标签 / 资本，及带权关联。
//!
//! 按**最终形态**建表：历史上的 `exp_actions` 已并入 `exp_goals`（行动的等级
//! 变成目标上的可空列，原 `goal_id` 变成 `parent_id`），所以这里不再建行动表。
//!
//! 主键用自增 int 而不是 UUID：这些 id 会作为工具参数直接暴露给 LLM，
//! 让模型在 tool_use 里填整数比填 UUID 更省 token、也更不容易抄错。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ── exp_ideas：零摩擦收件箱 ────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpIdeas::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpIdeas::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ExpIdeas::Content).text().not_null())
                    .col(
                        ColumnDef::new(ExpIdeas::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ExpIdeas::UpdatedAt)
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
                    .name("idx_exp_ideas_created")
                    .table(ExpIdeas::Table)
                    .col((ExpIdeas::CreatedAt, IndexOrder::Desc))
                    .to_owned(),
            )
            .await?;

        // ── exp_goals：目标 / 行动统一为一张表 ──────────────────
        // parent_id  嵌套父目标（NULL = 顶层）。原行动的 goal_id 映射到这里。
        // urgency / importance / difficulty  1-5，NULL = 非行动来源的节点。
        // 自引用外键指向本表。
        manager
            .create_table(
                Table::create()
                    .table(ExpGoals::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpGoals::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ExpGoals::Title).text().not_null())
                    .col(
                        ColumnDef::new(ExpGoals::Description)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(ExpGoals::Status)
                            .text()
                            .not_null()
                            .default("open"),
                    )
                    // 状态值域：open / doing / done / dropped / planned。
                    // planned 原本是行动的状态词，行动并入目标后一并允许。
                    .check(
                        Expr::col(ExpGoals::Status)
                            .is_in(["open", "doing", "done", "dropped", "planned"]),
                    )
                    .col(ColumnDef::new(ExpGoals::ParentId).integer().null())
                    .col(
                        ColumnDef::new(ExpGoals::TimeCost)
                            .double()
                            .not_null()
                            .default(0.0),
                    )
                    .col(
                        ColumnDef::new(ExpGoals::MoneyCost)
                            .double()
                            .not_null()
                            .default(0.0),
                    )
                    .col(
                        ColumnDef::new(ExpGoals::ExpectedValue)
                            .float()
                            .not_null()
                            .default(0.0),
                    )
                    .col(ColumnDef::new(ExpGoals::Urgency).small_integer().null())
                    .col(ColumnDef::new(ExpGoals::Importance).small_integer().null())
                    .col(ColumnDef::new(ExpGoals::Difficulty).small_integer().null())
                    .col(
                        ColumnDef::new(ExpGoals::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ExpGoals::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_goals_parent")
                            .from(ExpGoals::Table, ExpGoals::ParentId)
                            .to(ExpGoals::Table, ExpGoals::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_exp_goals_parent")
                    .table(ExpGoals::Table)
                    .col(ExpGoals::ParentId)
                    .to_owned(),
            )
            .await?;

        // ── exp_goal_deps：拆解依赖边（goal 依赖 depends_on）────
        manager
            .create_table(
                Table::create()
                    .table(ExpGoalDeps::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(ExpGoalDeps::GoalId).integer().not_null())
                    .col(ColumnDef::new(ExpGoalDeps::DependsOnId).integer().not_null())
                    .primary_key(
                        Index::create()
                            .col(ExpGoalDeps::GoalId)
                            .col(ExpGoalDeps::DependsOnId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_goal_deps_goal")
                            .from(ExpGoalDeps::Table, ExpGoalDeps::GoalId)
                            .to(ExpGoals::Table, ExpGoals::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_goal_deps_depends_on")
                            .from(ExpGoalDeps::Table, ExpGoalDeps::DependsOnId)
                            .to(ExpGoals::Table, ExpGoals::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    // 依赖边禁止自指。
                    .check(Expr::col(ExpGoalDeps::GoalId).ne(Expr::col(ExpGoalDeps::DependsOnId)))
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_exp_goal_deps_depends_on")
                    .table(ExpGoalDeps::Table)
                    .col(ExpGoalDeps::DependsOnId)
                    .to_owned(),
            )
            .await?;

        // `exp_goal_links`（目标间共现边）不再建：历史遗留表，代码里没有任何读写。

        // ── exp_conclusions：结论 ─────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpConclusions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpConclusions::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ExpConclusions::Title).text().not_null())
                    .col(
                        ColumnDef::new(ExpConclusions::Description)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(ExpConclusions::Status)
                            .text()
                            .not_null()
                            .default("unverified")
                            .check(
                                Expr::col(ExpConclusions::Status)
                                    .is_in(["unverified", "verified"]),
                            ),
                    )
                    .col(ColumnDef::new(ExpConclusions::GoalId).integer().null())
                    .col(
                        ColumnDef::new(ExpConclusions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ExpConclusions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_conclusions_goal")
                            .from(ExpConclusions::Table, ExpConclusions::GoalId)
                            .to(ExpGoals::Table, ExpGoals::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_exp_conclusions_status")
                    .table(ExpConclusions::Table)
                    .col(ExpConclusions::Status)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_exp_conclusions_goal")
                    .table(ExpConclusions::Table)
                    .col(ExpConclusions::GoalId)
                    .to_owned(),
            )
            .await?;

        // ── exp_conclusion_links：结论间带权边 ────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpConclusionLinks::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpConclusionLinks::ConclusionIdFrom)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionLinks::ConclusionIdTo)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionLinks::Weight)
                            .double()
                            .not_null()
                            .default(1.0),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionLinks::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionLinks::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .primary_key(
                        Index::create()
                            .col(ExpConclusionLinks::ConclusionIdFrom)
                            .col(ExpConclusionLinks::ConclusionIdTo),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_conclusion_links_from")
                            .from(
                                ExpConclusionLinks::Table,
                                ExpConclusionLinks::ConclusionIdFrom,
                            )
                            .to(ExpConclusions::Table, ExpConclusions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_conclusion_links_to")
                            .from(
                                ExpConclusionLinks::Table,
                                ExpConclusionLinks::ConclusionIdTo,
                            )
                            .to(ExpConclusions::Table, ExpConclusions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    // 两端已排序（小的当 from），保证 A-B 与 B-A 是同一条。
                    .check(
                        Expr::col(ExpConclusionLinks::ConclusionIdFrom)
                            .lt(Expr::col(ExpConclusionLinks::ConclusionIdTo)),
                    )
                    .to_owned(),
            )
            .await?;

        // ── exp_tags：标签 ────────────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpTags::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpTags::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ExpTags::Name).text().not_null().unique_key())
                    .to_owned(),
            )
            .await?;

        // `exp_action_tags` / `exp_sessions` / `exp_selections` 不再建：历史遗留表，代码零引用。

        // ── exp_conclusion_tags ──────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpConclusionTags::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(ExpConclusionTags::ConclusionId).integer().not_null())
                    .col(ColumnDef::new(ExpConclusionTags::TagId).integer().not_null())
                    .primary_key(
                        Index::create()
                            .col(ExpConclusionTags::ConclusionId)
                            .col(ExpConclusionTags::TagId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_conclusion_tags_conclusion")
                            .from(ExpConclusionTags::Table, ExpConclusionTags::ConclusionId)
                            .to(ExpConclusions::Table, ExpConclusions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_exp_conclusion_tags_tag")
                            .from(ExpConclusionTags::Table, ExpConclusionTags::TagId)
                            .to(ExpTags::Table, ExpTags::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        // `exp_sessions` / `exp_selections` 不再建：历史遗留表，代码零引用。

        // ── exp_capitals：资本 ─────────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpCapitals::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpCapitals::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ExpCapitals::Title).text().not_null())
                    .col(
                        ColumnDef::new(ExpCapitals::Description)
                            .text()
                            .not_null()
                            .default(""),
                    )
                    .col(
                        ColumnDef::new(ExpCapitals::Status)
                            .text()
                            .not_null()
                            .default("pending"),
                    )
                    .col(
                        ColumnDef::new(ExpCapitals::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ExpCapitals::UpdatedAt)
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
        // 逆外键依赖顺序删。
        manager
            .drop_table(Table::drop().table(ExpCapitals::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpConclusionTags::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpTags::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpConclusionLinks::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpConclusions::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpGoalDeps::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpGoals::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpIdeas::Table).if_exists().to_owned())
            .await?;
        Ok(())
    }
}

#[derive(Iden)]
enum ExpIdeas {
    Table,
    Id,
    Content,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum ExpGoals {
    Table,
    Id,
    Title,
    Description,
    Status,
    ParentId,
    TimeCost,
    MoneyCost,
    ExpectedValue,
    Urgency,
    Importance,
    Difficulty,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum ExpGoalDeps {
    Table,
    GoalId,
    DependsOnId,
}

#[derive(Iden)]
enum ExpConclusions {
    Table,
    Id,
    Title,
    Description,
    Status,
    GoalId,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum ExpConclusionLinks {
    Table,
    ConclusionIdFrom,
    ConclusionIdTo,
    Weight,
    CreatedAt,
    UpdatedAt,
}

#[derive(Iden)]
enum ExpTags {
    Table,
    Id,
    Name,
}

#[derive(Iden)]
enum ExpConclusionTags {
    Table,
    ConclusionId,
    TagId,
}

#[derive(Iden)]
enum ExpCapitals {
    Table,
    Id,
    Title,
    Description,
    Status,
    CreatedAt,
    UpdatedAt,
}
