//! 去掉 `messages.role` 的 CHECK 约束，`role` 变回普通字符串。
//!
//! # 为什么需要
//!
//! `switch_mode` 现在写一条自己的「模式切换记录」（`role = 'mode'`），
//! `scene` 则是独立的分段记录。每加一种展示型 role 都要重建一次表 ——
//! 这条 CHECK 的维护成本已经超过了收益：**role 的取值由代码决定，不是用户输入**，
//! 数据库这层拦不住真正的错误，只会拦住正常的迭代。
//!
//! 所以这里直接把它删掉。`role` 变成 `VARCHAR(20) NOT NULL`，类型集合的唯一真源
//! 是代码（`repositories::message::DISPLAY_ROLES` + `user` / `assistant`），
//! 以后加新类型**不再需要迁移**。
//!
//! # 为什么还是要重建表
//!
//! SQLite 不支持 `ALTER TABLE ... DROP CONSTRAINT`。要让 CHECK 消失只能
//! 「建新表 → 拷数据 → 删旧表 → 改名」。
//!
//! `messages` 有 `sessions` 外键（`ON DELETE CASCADE`），`DROP TABLE` 会
//! 触发行级级联把 `sessions` 一起带走 —— 项目历史上真出过。所以：
//!
//! 1. `PRAGMA foreign_keys = OFF` / `ON` 包住全程；
//! 2. 整个 `up()` 在 `BEGIN` / `COMMIT` 里，出错回滚；
//! 3. 索引随表消失，重建时原样补回（名字与 `m20261129_000001_initial` 一致）。
//!
//! # `action` 那条 CHECK 为什么留着
//!
//! 它拦的是**用户可选的值**（界面上的保留 / 排除 / 压缩 / 简写四颗按钮），
//! 写错了是配置错误，不是迭代。`role` 不是这个性质 —— 它只有代码会写。
//!
//! # down 能回去吗
//!
//! 能，但有损：回去时 CHECK 收回 `user / assistant / scene`，`mode` 行
//! 会被丢掉。它们只是展示记录，不是对话内容 —— 删掉不影响任何一方的上下文。

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(Iden)]
enum Messages {
    Table,
}

#[derive(Iden)]
enum Sessions {
    Table,
}

/// 重建表时逐列抄的清单。两张表的列完全相同（本迁移只改 role 的 CHECK），
/// 所以 up / down 共用一份。
const COLUMNS: &str = "id, session_id, role, content, step_id, model_id, created_at, \
     input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, \
     action, compress_summary, summarize_text, branch";

/// `down` 回滚时恢复的 role 白名单。
const LEGACY_ROLES: &str = "'user', 'assistant', 'scene'";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // `None` = 不写 role 的 CHECK
        self.rebuild(manager, None).await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        self.rebuild(manager, Some(LEGACY_ROLES)).await
    }
}

impl Migration {
    /// 建新表 → 拷数据 → 换表 → 建索引。
    ///
    /// `roles` 为 `None` = 不写 CHECK（`up` 走这条）；`Some(...)` = 按它写 CHECK（`down`）。
    /// 用参数而不是两段 SQL：两份建表语句日后必然各自漂移，改一处忘另一处。
    async fn rebuild(
        &self,
        manager: &SchemaManager<'_>,
        roles: Option<&str>,
    ) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let messages = Messages::Table.to_string();

        db.execute_unprepared("PRAGMA foreign_keys = OFF").await?;
        db.execute_unprepared("BEGIN").await?;

        let result = async {
            db.execute_unprepared(&format!("DROP TABLE IF EXISTS {messages}_new"))
                .await?;

            let role_col = match roles {
                Some(r) => format!("role VARCHAR(20) NOT NULL CHECK (role IN ({r}))"),
                None => "role VARCHAR(20) NOT NULL".to_string(),
            };

            db.execute_unprepared(&format!(
                r#"
CREATE TABLE {messages}_new (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL,
    {role_col},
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

            // 回滚到收窄的 CHECK 时，`mode` 行会被新表拒绝 —— 只捞能进去的行。
            let role_filter = match roles {
                Some(r) => format!(" WHERE role IN ({r})"),
                None => String::new(),
            };
            db.execute_unprepared(&format!(
                "INSERT INTO {messages}_new ({COLUMNS}) SELECT {COLUMNS} FROM {messages}{role_filter}"
            ))
            .await?;

            db.execute_unprepared(&format!("DROP TABLE {messages}")).await?;
            db.execute_unprepared(&format!("ALTER TABLE {messages}_new RENAME TO {messages}"))
                .await?;

            self.create_indexes(db).await
        }
        .await;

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

    /// 两张索引随表消失，这里原样补回（名字与 `m20261129_000001_initial` 一致）。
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
