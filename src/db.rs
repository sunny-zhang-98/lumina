// ── 数据库初始化 ────────────────────────────────────────────────────────
//
// 全项目只有一个句柄：`DatabaseConnection`。
//
// 本项目**只支持 SQLite**，没有其它后端。库文件固定落在数据目录的
// `lumina.db`，不存在连接串，也没有可配置的余地。

use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use sea_orm_migration::MigratorTrait;

/// 连接数据库。返回的 `DatabaseConnection` 是全项目唯一的库句柄。
pub async fn connect() -> DatabaseConnection {
    let path = crate::config::data_dir().join(crate::config::db_file());
    let url = format!("sqlite://{}?mode=rwc", path.display());

    // 打开 SQL 日志：每条落库语句连同参数打到 stderr，排查「子查询返回多行」这类问题。
    // 单连接串行化，避开库级写锁的 `database is locked`。
    // 这不是性能妥协 —— 桌面应用的并发量根本不构成瓶颈。
    let mut opt = ConnectOptions::new(url);
    opt.sqlx_logging(true)
        .sqlx_logging_level(log::LevelFilter::Debug)
        .max_connections(1)
        .min_connections(1);

    let db = Database::connect(opt)
        .await
        .unwrap_or_else(|e| panic!("连接数据库失败（{}）: {e}", path.display()));

    tune_sqlite(&db).await;
    db
}

/// SQLite 必开的几条 PRAGMA。
///
/// `foreign_keys=ON` 是最容易漏的一条：SQLite 默认 **关闭** 外键，
/// 漏了的话删会话不会级联删消息 —— 而且悄无声息，很久之后才发现。
async fn tune_sqlite(db: &DatabaseConnection) {
    for pragma in [
        "PRAGMA journal_mode=WAL",
        "PRAGMA synchronous=NORMAL",
        "PRAGMA foreign_keys=ON",
        "PRAGMA busy_timeout=5000",
    ] {
        let stmt = Statement::from_string(DbBackend::Sqlite, pragma.to_string());
        if let Err(e) = db.execute(stmt).await {
            eprintln!("⚠️ 设置 {pragma} 失败：{e}");
        }
    }
}

/// 运行 SeaORM 迁移（`src/migration/` 下的 Rust 迁移）。
///
/// 旧的 SQL 迁移不再执行，仅作历史。
pub async fn run_migrations(conn: &DatabaseConnection) {
    crate::migration::Migrator::up(conn, None)
        .await
        .expect("Failed to run database migrations");
}
