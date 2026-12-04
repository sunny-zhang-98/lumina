//! `messages.role_id` → `step_id`，并把 `role` 的 CHECK 放宽到允许 `scene`。
//!
//! # 为什么改名
//!
//! `role_id` 这个列名是「角色」时代的遗留。角色体系删掉之后它实际存的是
//! 工作模式 id，而现在要存的是**产生这条消息的流程节点 id**（`switch_mode`
//! 节点的 id）。语义和名字都对不上，直接改掉。
//!
//! 不存模式 id 是有意的：同一个模式可以挂在多个节点上（前端编辑 / 后端编辑 /
//! 用例编辑），只有节点才区分得出「这一次在干什么」。
//!
//! # 为什么要重建表
//!
//! SQLite **不支持修改 CHECK 约束**（没有 `ALTER TABLE ... DROP CONSTRAINT`）。
//! `role` 从 `user / assistant` 放宽到 `user / assistant / scene`，只能
//! 「建新表 → 拷数据 → 删旧表 → 改名」。
//!
//! 这是本迁移唯一有风险的地方：`messages` 有 `sessions` 外键（`ON DELETE CASCADE`），
//! 而 `DROP TABLE` 会触发行级级联，把 `sessions` 一起带走 ——
//! 项目历史上真出过这件事（`m20261128_000005` 把真实消息删空）。
//!
//! 所以这里：
//! 1. `transactional()` 返回 `false` —— `PRAGMA foreign_keys` 在事务内是空操作；
//! 2. 重建全程包在 `PRAGMA foreign_keys = OFF` / `ON` 之间；
//! 3. 整个 `up()` 在 `BEGIN` / `COMMIT` 里做，出错回滚，不留半张表。
//!
//! 另外 `db::connect()` 在跑迁移前会先 `VACUUM INTO` 一份快照，出问题还能捞回来。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// **没有** `#[derive(Iden)]` 的 `RoleId` / `StepId` 两套枚举：
/// 列名在 up 里是前者、在 down 里是后者，同一张表的列名会变。
/// Iden 是编译期定死的，改名的迁移本来就没法只靠它表达，
/// 所以这里对这两列直接用裸字符串（表名仍走 Iden，避免拼错）。
#[derive(Iden)]
enum Messages {
    Table,
}

#[derive(Iden)]
enum Sessions {
    Table,
}

/// 旧表的列（顺序必须与 `m20261129_000001_initial` 建表时**完全一致**，
/// 因为 `INSERT INTO ... SELECT *` 依赖位置对应）。
const OLD_COLUMNS: &str = "id, session_id, role, content, role_id, model_id, created_at, \
     input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, \
     action, compress_summary, summarize_text, branch";

/// 新表的列。和旧表的唯一差别：`role_id` 改名 `step_id`。
const NEW_COLUMNS: &str = "id, session_id, role, content, step_id, model_id, created_at, \
     input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, \
     action, compress_summary, summarize_text, branch";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // 1. 关外键，否则下面 DROP TABLE messages 会级联删光 sessions。
        //    再包一层显式事务：中途失败能整体回滚，不会留下半张表。
        db.execute_unprepared("PRAGMA foreign_keys = OFF").await?;
        db.execute_unprepared("BEGIN").await?;

        let result = self.rebuild(db).await;

        // 无论成败，先把事务收掉，再把外键打开 —— 绝不能因为报错就把连接
        // 留在 foreign_keys=OFF 的状态，那会让后续所有会话删除都不再级联。
        match &result {
            Ok(()) => {
                db.execute_unprepared("COMMIT").await?;
            }
            Err(_) => {
                let _ = db.execute_unprepared("ROLLBACK").await;
            }
        }
        db.execute_unprepared("PRAGMA foreign_keys = ON").await?;

        result
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        db.execute_unprepared("PRAGMA foreign_keys = OFF").await?;
        db.execute_unprepared("BEGIN").await?;

        let result = self.rebuild_back(db).await;

        match &result {
            Ok(()) => {
                db.execute_unprepared("COMMIT").await?;
            }
            Err(_) => {
                let _ = db.execute_unprepared("ROLLBACK").await;
            }
        }
        db.execute_unprepared("PRAGMA foreign_keys = ON").await?;

        result
    }
}

impl Migration {
    /// 建新表（`step_id` + 放宽的 role CHECK）→ 拷数据 → 换掉旧表 → 重建索引。
    async fn rebuild(&self, db: &SchemaManagerConnection<'_>) -> Result<(), DbErr> {
        let messages = Messages::Table.to_string();

        // 旧表的索引随表一起没了，所以下面要重建（名字与 initial 迁移保持一致）。
        db.execute_unprepared(&format!("DROP TABLE IF EXISTS {messages}_new"))
            .await?;

        db.execute_unprepared(&format!(
            r#"
CREATE TABLE {messages}_new (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL,
    role VARCHAR(20) NOT NULL
        CHECK (role IN ('user', 'assistant', 'scene')),
    content JSON NOT NULL DEFAULT '[]',
    step_id UUID NULL,
    model_id TEXT NULL,
    action VARCHAR(20) NULL
        CHECK (action IS NULL OR action IN ('keep', 'compress', 'summarize', 'exclude')),
    compress_summary TEXT NULL,
    summarize_text TEXT NULL,
    branch UUID NULL,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    cache_read_input_tokens BIGINT NOT NULL DEFAULT 0,
    cache_creation_input_tokens BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL,
    CONSTRAINT fk_messages_session FOREIGN KEY (session_id)
        REFERENCES {sessions} (id) ON DELETE CASCADE
)
"#,
            sessions = Sessions::Table.to_string()
        ))
        .await?;

        db.execute_unprepared(&format!(
            "INSERT INTO {messages}_new ({NEW_COLUMNS}) SELECT {OLD_COLUMNS} FROM {messages}"
        ))
        .await?;

        db.execute_unprepared(&format!("DROP TABLE {messages}"))
            .await?;
        db.execute_unprepared(&format!("ALTER TABLE {messages}_new RENAME TO {messages}"))
            .await?;

        self.create_indexes(db).await
    }

    /// 回滚：再重建一次，把列名改回 `role_id`、CHECK 收回 `user / assistant`。
    async fn rebuild_back(&self, db: &SchemaManagerConnection<'_>) -> Result<(), DbErr> {
        let messages = Messages::Table.to_string();

        db.execute_unprepared(&format!("DROP TABLE IF EXISTS {messages}_new"))
            .await?;

        db.execute_unprepared(&format!(
            r#"
CREATE TABLE {messages}_new (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL,
    role VARCHAR(20) NOT NULL CHECK (role IN ('user', 'assistant')),
    content JSON NOT NULL DEFAULT '[]',
    role_id UUID NULL,
    model_id TEXT NULL,
    action VARCHAR(20) NULL
        CHECK (action IS NULL OR action IN ('keep', 'compress', 'summarize', 'exclude')),
    compress_summary TEXT NULL,
    summarize_text TEXT NULL,
    branch UUID NULL,
    input_tokens BIGINT NOT NULL DEFAULT 0,
    output_tokens BIGINT NOT NULL DEFAULT 0,
    cache_read_input_tokens BIGINT NOT NULL DEFAULT 0,
    cache_creation_input_tokens BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL,
    CONSTRAINT fk_messages_session FOREIGN KEY (session_id)
        REFERENCES {sessions} (id) ON DELETE CASCADE
)
"#,
            sessions = Sessions::Table.to_string()
        ))
        .await?;

        // 回滚时 `scene` 行会撞上收窄后的 CHECK —— 它们在旧结构里没有对应物，
        // 直接丢掉（它们是纯展示记录，不是对话内容）。
        db.execute_unprepared(&format!(
            "INSERT INTO {messages}_new ({OLD_COLUMNS}) \
             SELECT {OLD_COLUMNS} FROM {messages} WHERE role IN ('user', 'assistant')"
        ))
        .await?;

        db.execute_unprepared(&format!("DROP TABLE {messages}"))
            .await?;
        db.execute_unprepared(&format!("ALTER TABLE {messages}_new RENAME TO {messages}"))
            .await?;

        self.create_indexes(db).await
    }

    /// 两张索引：`(session_id, created_at)` 与 `(session_id, branch, created_at)`。
    /// 名字必须与 `m20261129_000001_initial` 里的完全一致 —— 它们随重建消失，
    /// 这里原样补回来。
    async fn create_indexes(&self, db: &SchemaManagerConnection<'_>) -> Result<(), DbErr> {
        let messages = Messages::Table.to_string();
        db.execute_unprepared(&format!(
            "CREATE INDEX IF NOT EXISTS idx_messages_session \
             ON {messages} (session_id, created_at)"
        ))
        .await?;
        db.execute_unprepared(&format!(
            "CREATE INDEX IF NOT EXISTS idx_messages_branch \
             ON {messages} (session_id, branch, created_at)"
        ))
        .await?;
        Ok(())
    }
}
