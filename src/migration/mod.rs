//! SeaORM 迁移入口。
//!
//! # 当前状态：只有一个「初始建库」迁移
//!
//! 项目未上线，没有需要保留的历史数据，所以**不写补丁式迁移**。
//! `m20261129_000001_initial` 一次建出全部表的最终形态，就是全部。
//!
//! 曾经有一批 `m20261128_00000{1..5}` 的「加列 → 改列 → 删表 → 重建表」迁移，
//! 已全部删除。它们唯一的作用是把老库改成新形状，而那个前提不成立；
//! 留着只会让人以为要兼容旧库。其中 `m20261128_000005` 还因为
//! `DROP TABLE sessions` 触发了 `ON DELETE CASCADE`，把真实的 `messages` 删空过。
//!
//! **本地已有的 `lumina.db` 需要手动删除重建**：它的 `seaql_migrations` 里
//! 记着 9 条已不存在的迁移记录，新迁移不会自动跑起来。
//!
//! # 只支持 SQLite
//!
//! 项目已放弃 PostgreSQL 兼容。迁移里可以直接用 SQLite 原生写法
//! （`PRAGMA`、`INSERT ... SELECT`），不需要为了方言无关而绕路。
//!
//! # 新增迁移的标准
//!
//! 后续真正的结构变更，仍然遵循下面几条：
//!
//! ## 1. 一律用 SchemaManager + Builder，禁止 execute_unprepared
//!
//! ```ignore
//! manager.create_table(Table::create().table(Foo::Table)
//!     .col(ColumnDef::new(Foo::Id).uuid().primary_key())
//!     .to_owned()).await?;
//! ```
//!
//! 加列用 `Table::alter().add_column(...)`；改列用 `change_column`；
//! 删列用 `drop_column`；建索引用 `Index::create()`。
//!
//! ## 2. 类型只用 SeaORM 的方言无关写法
//!
//! | 用途 | 用 |
//! |---|---|
//! | 字符串 | `.text()` / `.string_len(n)` |
//! | 布尔 | `.boolean()` |
//! | JSON | `.json()` |
//! | 时间 | `.timestamp_with_time_zone()` |
//! | UUID | `.uuid()` |
//! | 自增 | `.integer().auto_increment()` |
//!
//! ## 3. 主键值在应用层生成
//!
//! 主键 UUID 在 Rust 侧 `Uuid::new_v4()` 生成后写入，不依赖数据库函数
//! （SQLite 没有 `gen_random_uuid()`）。时间戳用 `Expr::current_timestamp()`
//! 或由应用层传值。
//!
//! ## 4. 必须实现 down()
//!
//! `down()` 要能真正回滚 `up()` 的改动。禁止 `Ok(())` 空实现或 `todo!()`。
//! 排查问题时靠它，写不出 down 说明这个迁移该拆小。
//!
//! ## 5. 一个迁移只做一件事
//!
//! 「加列 + 回填数据 + 删旧列」拆成三个迁移。每一步都能单独回滚，
//! 出问题只需重跑其中一步。
//!
//! ## 6. 重建表前必须查子表外键
//!
//! SQLite 的 `DROP TABLE` 会**逐行删除**并触发 `ON DELETE CASCADE`。
//! 重建一张被子表引用的表之前，先 grep 全库 `.to(<表名>::Table`，
//! 找出所有 `on_delete(Cascade)` 的引用方。必要时把流程包在
//! `PRAGMA foreign_keys = OFF` / `ON` 之间，并让迁移
//! `transactional()` 返回 `false`（该 PRAGMA 在事务内是空操作）。
//!
//! ## 7. 迁移文件的命名与注册
//!
//! - 文件名 `m{YYYYMMDD}_{6位序号}_{简短描述}.rs`，序号在同一日期内递增。
//! - 同时在 `mod.rs` 的 `mod` 列表和 `Migrator::migrations()` 的 `vec!` 里注册，
//!   两处顺序必须一致（漏一处会静默不执行）。

pub use sea_orm_migration::prelude::*;

mod m20261129_000001_initial;
mod m20261201_000001_message_step_id;
mod m20261205_000001_drop_legacy_policy_tables;
mod m20261206_000001_session_workspace_root;
mod m20261210_000001_message_role_drop_check;
mod m20261211_000001_message_action_drop_check;
mod m20261212_000001_drop_instructions_table;

/// 迁移集合。
///
/// 新增迁移时在这里注册，顺序即执行顺序，与上方 `mod` 列表保持一致。
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261129_000001_initial::Migration),
            Box::new(m20261201_000001_message_step_id::Migration),
            Box::new(m20261205_000001_drop_legacy_policy_tables::Migration),
            Box::new(m20261206_000001_session_workspace_root::Migration),
            Box::new(m20261210_000001_message_role_drop_check::Migration),
            Box::new(m20261211_000001_message_action_drop_check::Migration),
            Box::new(m20261212_000001_drop_instructions_table::Migration),
        ]
    }
}
