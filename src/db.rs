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
///
/// 有待执行的迁移就先备份 —— 理由见 [`backup_before_migrate`]。
pub async fn run_migrations(conn: &DatabaseConnection) {
    backup_before_migrate(conn).await;

    crate::migration::Migrator::up(conn, None)
        .await
        .expect("Failed to run database migrations");
}

/// 有待执行的迁移时，先把当前库整份拷成一个带版本号的文件。
///
/// 用 `VACUUM INTO` 而不是 `cp`：库开着 WAL，直接拷主文件会漏掉还没合并的事务，
/// 拷出来的可能缺最近的改动、甚至不一致。`VACUUM INTO` 落的是**一个完整的
/// 数据库状态**。
///
/// 文件名带迁移名（`lumina.db.bak.m20261201_000001_message_step_id`），于是用户
/// 跨多个版本升级时，**每个版本迁移前的库都单独留一份** —— 事后发现数据不对，
/// 能定位是哪一步弄丢的。
///
/// 只有确实有待执行迁移才备份：否则每次启动都拷一遍库，纯属浪费。
/// 备份失败直接 panic —— 改了库却没有退路，不如干脆别启动。
async fn backup_before_migrate(conn: &DatabaseConnection) {
    let pending = crate::migration::Migrator::get_pending_migrations(conn)
        .await
        .unwrap_or_else(|e| panic!("检查待执行迁移失败: {e}"));
    let Some(first) = pending.first() else {
        return; // 没有待执行的迁移，不需要备份。
    };

    let dir = crate::config::data_dir();
    let src = dir.join(crate::config::db_file());

    // 库文件还不存在 = 全新安装，没有东西可备份。
    if !src.exists() {
        return;
    }

    let dst = dir.join(format!(
        "{}.bak.{}",
        crate::config::db_file(),
        first.name()
    ));

    // 已存在就跳过：同一版本重跑时，别把那份原始快照覆盖掉。
    if dst.exists() {
        eprintln!("ℹ️ 迁移前备份已存在，跳过：{}", dst.display());
        return;
    }

    let sql = format!(
        "VACUUM INTO '{}'",
        dst.display().to_string().replace('\'', "''")
    );
    if let Err(e) = conn
        .execute(Statement::from_string(DbBackend::Sqlite, sql))
        .await
    {
        panic!(
            "迁移前备份失败（{} -> {}）：{e}。为避免无退路地改库，启动中止。",
            src.display(),
            dst.display()
        );
    }
    eprintln!("✅ 迁移前已备份：{}", dst.display());
}
