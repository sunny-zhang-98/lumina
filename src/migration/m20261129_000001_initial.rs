//! 初始建库：一次性建出项目**当前最终形态**的全部表。
//!
//! # 为什么只有这一个迁移
//!
//! 之前那批「加列 / 改列 / 删表 / 重建表」的补丁式迁移（`m20261128_00000{1..5}`）
//! 已全部删除 —— 它们存在的唯一意义是「把老库改成新形状」。
//!
//! 直接按最终形态建表，好处不只是少几个文件：
//!
//! - 没有 `DROP TABLE`，就不会触发 `ON DELETE CASCADE` 把子表数据删光。
//!   （旧方案里的 `m20261128_000005` 就因为这个，把真实的 `messages` 删空过。）
//! - 没有「先建错再改对」的中间态，读代码的人不需要在脑子里跑一遍历史。
//!
//! # 数据库删除说明（重要）
//!
//! **绝对禁止删库重建。** 库文件 `data/lumina.db` 里是真实的对话与经验数据，
//! 删掉就没了。任何形状变更都必须写成**增量迁移**：
//!
//! - 加列 → `ALTER TABLE ... ADD COLUMN`（SQLite 支持，不重建表）
//! - 改列名 → `ALTER TABLE ... RENAME COLUMN`（SQLite ≥ 3.25，不重建表）
//! - 确实要重建表 → 必须先 `PRAGMA foreign_keys=OFF`（且要在事务外），
//!   否则 `DROP TABLE` 会顺着 `ON DELETE CASCADE` 把子表数据删光。
//!
//! 下面这个迁移是**历史**，只为解释"当初形状怎么来的"；新改动一律另起迁移文件。
//!
//! # 与角色体系的切割
//!
//! `roles` / `session_roles` / `work_modes` / `flow_steps` / `flow_connects`
//! 五张表**不再创建**。流程与工具策略都已搬进 `sop.yaml`：
//!
//! - 会话用 `sessions.sop_name` 绑定 SOP；
//! - 流程节点和连线在文件里，不在库里；
//! - 工具策略在文件的 `spec.policies` 里。
//!
//! 库里只留「进度」：`flow_frames`。它只增不改，最后一条 = 当前位置。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        self.create_sessions(manager).await?;
        self.create_branches(manager).await?;
        self.create_messages(manager).await?;
        self.create_instructions(manager).await?;
        self.create_plugins(manager).await?;
        self.create_policies(manager).await?;
        self.create_policy_test_cases(manager).await?;
        self.create_flow_frames(manager).await?;
        self.create_lua_tools(manager).await?;
        self.create_experience(manager).await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 逆外键依赖顺序删。
        //
        // 每张表是独立的 Iden 枚举，不能塞进同一个数组（元素类型不同），
        // 所以逐条写。顺序不能乱：子表必须排在父表前面。
        manager
            .drop_table(
                Table::drop()
                    .table(ExpCapitals::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(ExpConclusionTags::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(ExpTags::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(ExpConclusionLinks::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(ExpConclusions::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(ExpGoalDeps::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(ExpGoals::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ExpIdeas::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(LuaTools::Table).if_exists().to_owned())
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(FlowFrames::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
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
        manager
            .drop_table(
                Table::drop()
                    .table(Instructions::Table)
                    .if_exists()
                    .to_owned(),
            )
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
        Ok(())
    }
}

impl Migration {
    /// `sessions`：一个会话 = 一段对话 + 绑定的 SOP + 当前位置。
    ///
    /// `mode_id` **不加外键**：它指向的是 `sop.yaml` 里 `spec.modes` 的 UUID，
    /// 那些模式只存在于文件里，库里没有对应的行。加了外键就会在
    /// `switch_mode` 节点写入时触发 `FOREIGN KEY constraint failed`——
    /// 表现是「流程走到切模式节点就停住」。
    ///
    /// `sop_name` / `step_id` 都允许为空：还没绑定 SOP 的空会话是合法状态。
    async fn create_sessions(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                    // NULL = 跟随 SOP 默认；`[]` = 明确不要任何状态。
                    .col(ColumnDef::new(Sessions::StateSelection).json().null())
                    .col(ColumnDef::new(Sessions::TrustLevel).small_integer().null())
                    // SOP 里的模式 UUID，无外键。
                    .col(ColumnDef::new(Sessions::ModeId).uuid().null())
                    .col(ColumnDef::new(Sessions::ActiveBranchId).uuid().null())
                    // 绝对轮次，0 = 不排除 / 不简写。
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
                    // 绑定的 SOP 名（= `sop.yaml` 的 `name` = 目录名）。
                    .col(ColumnDef::new(Sessions::SopName).text().null())
                    // 当前所在节点 id，对应 SOP 里的节点 UUID。
                    .col(ColumnDef::new(Sessions::StepId).uuid().null())
                    .col(
                        ColumnDef::new(Sessions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Sessions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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

        Ok(())
    }

    /// `branches`：真分叉出来的分支。根分支不建行，由 `list_with_stats` 补。
    async fn create_branches(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                            .not_null(),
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

        Ok(())
    }

    /// `messages`：会话消息。
    ///
    /// `role_id` 保留，但**不是角色 id，也不加外键**：它现在存的是工作模式 id
    /// （SOP 里的 UUID）。模式可以被改掉，历史消息不该被牵连。
    async fn create_messages(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Messages::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Messages::Id).uuid().not_null().primary_key())
                    .col(ColumnDef::new(Messages::SessionId).uuid().not_null())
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
                    // 存 work mode id（SOP 的 UUID），无外键。
                    .col(ColumnDef::new(Messages::RoleId).uuid().null())
                    .col(ColumnDef::new(Messages::ModelId).text().null())
                    // NULL = 没标记，等价 keep。
                    .col(
                        ColumnDef::new(Messages::Action)
                            .string_len(20)
                            .null()
                            .check(Expr::col(Messages::Action).is_null().or(
                                Expr::col(Messages::Action).is_in([
                                    "keep",
                                    "compress",
                                    "summarize",
                                    "exclude",
                                ]),
                            )),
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
                            .not_null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_messages_session")
                            .from(Messages::Table, Messages::SessionId)
                            .to(Sessions::Table, Sessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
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

        Ok(())
    }

    /// `instructions`：指令库，按使用频率排序取用。
    async fn create_instructions(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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

    /// `plugins`：插件类型级缓存，只记「曾经接入过谁」。
    ///
    /// 工具和运行时状态都来自活的 WebSocket 连接，不在库里。
    async fn create_plugins(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                    .col(
                        ColumnDef::new(Plugins::LastSeenAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Plugins::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    /// `policies`：全局策略（安全底线，不属于任何一份 SOP）。
    ///
    /// SOP 自己的策略在 `sop.yaml` 的 `spec.policies` 里，不进这张表。
    /// `kind` 不写 CHECK：三种 kind 的语义还在变，DDL 里钉死反而碍事。
    async fn create_policies(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Policies::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(Policies::Id).uuid().not_null().primary_key())
                    .col(
                        ColumnDef::new(Policies::Name)
                            .text()
                            .not_null()
                            .unique_key(),
                    )
                    .col(ColumnDef::new(Policies::Tool).text().not_null().default(""))
                    .col(ColumnDef::new(Policies::Kind).text().not_null())
                    .col(ColumnDef::new(Policies::Script).text().not_null())
                    .col(
                        ColumnDef::new(Policies::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    /// `policy_test_cases`：全局策略的测试用例。
    async fn create_policy_test_cases(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                            .not_null(),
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

    /// `flow_frames`：流程执行轨迹。**只增不改，最后一条 = 当前位置。**
    ///
    /// 没有 `role_id`（角色体系已删），也**故意不存 `sop_name`**：
    /// 那是冗余，顺着 `session_id` 查 `sessions.sop_name` 就有。
    ///
    /// 不建外键：轨迹是日志，不该因为会话被删而回滚。
    async fn create_flow_frames(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                    .col(ColumnDef::new(FlowFrames::StepId).uuid().not_null())
                    // 出错时这里会带 `error` 字段，让失败原因在刷新后仍然可见。
                    .col(
                        ColumnDef::new(FlowFrames::Payload)
                            .json()
                            .not_null()
                            .default(Expr::cust("'{}'")),
                    )
                    .col(
                        ColumnDef::new(FlowFrames::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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

        Ok(())
    }

    /// `lua_tools`：Lua 组合工具（软工具）。
    ///
    /// `group` 是 SQL 保留字，经 Iden 枚举自动加引号。
    async fn create_lua_tools(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(LuaTools::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(LuaTools::Id).uuid().not_null().primary_key())
                    .col(
                        ColumnDef::new(LuaTools::Name)
                            .text()
                            .not_null()
                            .unique_key(),
                    )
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
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(LuaTools::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    /// 经验域全部 7 张表。
    ///
    /// 主键用自增 int 而非 UUID：这些 id 会作为工具参数直接暴露给 LLM，
    /// 填整数比填 UUID 省 token 也更不容易抄错。
    async fn create_experience(&self, manager: &SchemaManager<'_>) -> Result<(), DbErr> {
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
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpIdeas::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpGoals::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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

        // ── exp_goal_deps：拆解依赖边 ──────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpGoalDeps::Table)
                    .if_not_exists()
                    .col(ColumnDef::new(ExpGoalDeps::GoalId).integer().not_null())
                    .col(
                        ColumnDef::new(ExpGoalDeps::DependsOnId)
                            .integer()
                            .not_null(),
                    )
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
                                Expr::col(ExpConclusions::Status).is_in(["unverified", "verified"]),
                            ),
                    )
                    .col(ColumnDef::new(ExpConclusions::GoalId).integer().null())
                    .col(
                        ColumnDef::new(ExpConclusions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpConclusions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionLinks::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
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
                    // 两端已排序，保证 A-B 与 B-A 是同一条。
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

        // ── exp_conclusion_tags ──────────────────────────────
        manager
            .create_table(
                Table::create()
                    .table(ExpConclusionTags::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ExpConclusionTags::ConclusionId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpConclusionTags::TagId)
                            .integer()
                            .not_null(),
                    )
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
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ExpCapitals::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}

// ── 表与列定义 ─────────────────────────────────────────────────────────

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
    SopName,
    StepId,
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

#[derive(Iden)]
enum FlowFrames {
    Table,
    Id,
    SessionId,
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
