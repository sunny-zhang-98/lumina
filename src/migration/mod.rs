//! SeaORM 迁移入口。
//!
//! 新表与加列一律用 SeaORM 迁移（Rust 代码）创建，不再写 `migrations/*.sql`
//! （旧 SQL 迁移不再执行，仅作历史）。记账表为 `seaql_migrations`。
//!
//! # 新增迁移的标准（自本文件头起生效，必须遵守）
//!
//! 目标：**同一份迁移能在 PostgreSQL 和 SQLite 上跑通**。因此禁止裸 SQL。
//!
//! ## 1. 一律用 SchemaManager + Builder，禁止 execute_unprepared
//!
//! ```ignore
//! manager.create_table(Table::create().table(Foo::Table)
//!     .col(ColumnDef::new(Foo::Id).uuid().primary_key())
//!     .to_owned()).await?;
//! ```
//!
//! `execute_unprepared("ALTER TABLE ...")` 一律不允许：它把方言写死在字符串里，
//! 换后端必炸。加列用 `Table::alter().add_column(...)`；改列用
//! `change_column` / 删列用 `drop_column`；建索引用 `Index::create()`。
//!
//! ## 2. 类型只用方言无关的写法
//!
//! | 用途 | 用 | 不用 |
//! |---|---|---|
//! | 字符串 | `.text()` / `.string()` | `VARCHAR(255)` |
//! | 布尔 | `.boolean()` | `BOOLEAN NOT NULL DEFAULT false` |
//! | JSON | `.json()` | `JSONB` |
//! | 时间 | `.timestamp_with_time_zone()` | `TIMESTAMPTZ` |
//! | UUID | `.uuid()` | `UUID DEFAULT gen_random_uuid()` |
//! | 自增 | `.integer().auto_increment()` | `SERIAL` / `BIGSERIAL` |
//!
//! ## 3. 主键值在应用层生成，不依赖数据库函数
//!
//! 禁止 `gen_random_uuid()` / `DEFAULT now()` 这类**数据库端**默认值承担业务语义。
//! 主键 UUID 在 Rust 侧 `Uuid::new_v4()` 生成后写入；时间戳用 `Utils::current_timestamp()`
//! （SeaORM 的方言无关写法），或干脆由应用层传值。
//!
//! 原因：SQLite 没有 `gen_random_uuid()`，这个函数在迁移里写死就等于锁死 PG。
//!
//! ## 4. 幂等判断走 Builder，不写 IF NOT EXISTS 字符串
//!
//! `.if_not_exists()` 是 SeaORM 提供的，SQLite 下能正确降级；
//! 裸 SQL 的 `ADD COLUMN IF NOT EXISTS` SQLite 不认。
//!
//! ## 5. 必须实现 down()
//!
//! `down()` 要能真正回滚 `up()` 的改动。禁止 `Ok(())` 空实现或 `todo!()`。
//! 排查问题时靠它，写不出 down 说明这个迁移该拆小。
//!
//! ## 6. 一个迁移只做一件事
//!
//! 「加列 + 回填数据 + 删旧列」拆成三个迁移（参考 `m20261023` ~ `m20261025`）。
//! 每一步都能单独回滚，出问题只需重跑其中一步。
//!
//! ## 7. 数据回填用 Query/Update 构造器，不拼 SQL
//!
//! 要搬数据时用 `Query::update().value(...).and_where(...)` 或在 SeaORM 里写
//! 类型化查询，让占位符由后端适配（PG `$1` / SQLite `?`）。
//!
//! ## 8. 迁移文件的命名与注册
//!
//! - 文件名 `m{YYYYMMDD}_{6位序号}_{简短描述}.rs`，序号在同一日期内递增。
//! - 同时在 `mod.rs` 的 `mod` 列表和 `Migrator::migrations()` 的 `vec!` 里注册，
//!   两处顺序必须一致（漏一处会静默不执行）。
//! - 已合并到主干的迁移**不再修改**：结构变更一律新增迁移。
//!
//! ## 9. 版本已重置为 0
//!
//! 历史迁移（含裸 SQL 那一批）已全部移除，`Migrator::migrations()` 目前为空。
//! 这意味着**全新库建不出任何表**，所有表结构必须按本文件头的标准重新写成迁移。
//! 重建时不要回头抄旧迁移里的裸 SQL，那是被废弃的写法。
//!
//! 旧的 `migrations/*.sql` 仍留在仓库里作历史记录，但不参与执行。

pub use sea_orm_migration::prelude::*;

mod m20261120_000001_base;
mod m20261120_000002_plugins_and_policies;
mod m20261120_000003_flows_and_lua_tools;
mod m20261120_000004_experience;

#[cfg(test)]
mod tests;

/// 迁移集合。
///
/// 新增迁移时在这里注册，顺序即执行顺序，与上方 `mod` 列表保持一致。
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261120_000001_base::Migration),
            Box::new(m20261120_000002_plugins_and_policies::Migration),
            Box::new(m20261120_000003_flows_and_lua_tools::Migration),
            Box::new(m20261120_000004_experience::Migration),
        ]
    }
}

