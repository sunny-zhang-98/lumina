// ── 数据库初始化 ────────────────────────────────────────────────────────
//
// 全项目只有一个句柄：`DatabaseConnection`。连哪个库完全由 `DATABASE_URL`
// 的前缀决定，上层代码不需要知道底下是 PostgreSQL 还是 SQLite。
//
//   postgres://…  → PostgreSQL（服务端 / 已有部署）
//   sqlite://…    → SQLite（桌面默认，开发与分发都用它）
//   其它 / 空      → 落到数据目录下的 agent.db

use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use sea_orm_migration::MigratorTrait;

/// 连接数据库。返回的 `DatabaseConnection` 是全项目唯一的库句柄。
pub async fn connect(database_url: &str) -> DatabaseConnection {
    let (url, is_sqlite) = normalize_url(database_url);

    let mut opt = ConnectOptions::new(url);
    // 打开 SQL 日志：每条落库语句连同参数打到 stderr，排查「子查询返回多行」这类问题。
    opt.sqlx_logging(true).sqlx_logging_level(log::LevelFilter::Debug).max_connections(5);

    // SQLite 跑桌面场景：单连接串行化，避开库级写锁的 `database is locked`。
    // 这不是性能妥协 —— 桌面应用的并发量根本不构成瓶颈。
    if is_sqlite {
        opt.max_connections(1).min_connections(1);
    }

    let db = Database::connect(opt)
        .await
        .unwrap_or_else(|e| panic!("连接数据库失败（{database_url}）: {e}"));

    if is_sqlite {
        tune_sqlite(&db).await;
    }
    db
}

/// 把 URL 补全成 SeaORM 认识的样子，并告诉调用方是不是 SQLite。
fn normalize_url(url: &str) -> (String, bool) {
    let url = url.trim();

    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        return (url.to_string(), false);
    }
    if url.starts_with("sqlite:") {
        return (url.to_string(), true);
    }
    if url.is_empty() {
        let path = crate::config::data_dir().join("agent.db");
        return (format!("sqlite://{}?mode=rwc", path.display()), true);
    }

    // 看起来像个文件路径（含 `/` 或 `.db`），当成 SQLite 文件。
    (format!("sqlite://{url}?mode=rwc"), true)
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
