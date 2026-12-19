//! 去掉 `messages.action` 的 CHECK 约束，`action` 变回普通字符串。
//!
//! # 为什么需要
//!
//! `compress` 这个动作已经删了（不再有「压缩」按钮、不再有压缩任务）。
//! 而这条 CHECK 还写着 `('keep', 'compress', 'summarize', 'exclude')` ——
//! 一次删值就要重建整张表，维护成本已经超过收益。
//!
//! 和 `role` 同理（见 `m20261210_000001_message_role_drop_check`）：`action`
//! 的取值集合由代码决定，用户只能从按钮里选，写错是配置错误。数据库这层
//! 拦不住真正的错误，只会拦住正常的迭代 —— 以后加 / 删 action 不该再迁一次。
//!
//! 所以这里把它直接删掉。`action` 变成 `VARCHAR(64) NULL`，类型集合的唯一
//! 真源是 `models::context::MessageAction`。
//!
//! 顺带删掉 `compress_summary` 列 —— 它是「压缩」这个动作的产物字段，动作
//! 删了这个字段也没人读了。`down()` 不恢复它（历史摘要没意义）。
//!
//! # 库里已有的 `compress` 行
//!
//! 删 CHECK 的同时顺手清掉：新表没有约束拦它们，但 `from_str("compress")`
//! 已经不认这个词了，留着就是读出来报错 / 退化成 Keep 的脏数据。
//! 用 INSERT ... SELECT 的 WHERE 过滤，其余行照常原样抄。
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
//! # down 能回去吗
//!
//! 能，但有损：回去时 CHECK 收回
//! `('keep', 'compress', 'summarize', 'exclude')`，但 `compress` 行已经在
//! `up()` 里被过滤掉了，回滚不会把它们变回来。那只是一个已删除功能的历史标记，
//! 恢复它没有意义。`compress_summary` 列同理，不恢复。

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

/// 重建表时逐列抄的清单。两张表的列完全相同（本迁移只改 action 的 CHECK），
/// 所以 up / down 共用一份。
const COLUMNS: &str = "id, session_id, role, content, step_id, model_id, created_at, \
     input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, \
     action, summarize_text, branch";

/// `down` 回滚时恢复的 action 白名单（回到 `compress` 还没删之前）。
const LEGACY_ACTIONS: &str = "'keep', 'compress', 'summarize', 'exclude'";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // `None` = 不写 action 的 CHECK
        self.rebuild(manager, None).await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        self.rebuild(manager, Some(LEGACY_ACTIONS)).await
    }
}

impl Migration {
    /// 建新表 → 拷数据 → 换表 → 建索引。
    ///
    /// `actions` 为 `None` = 不写 CHECK（`up` 走这条）；`Some(...)` = 按它写
    /// CHECK（`down`）。用参数而不是两段 SQL：两份建表语句日后必然各自漂移，
    /// 改一处忘另一处。
    async fn rebuild(
        &self,
        manager: &SchemaManager<'_>,
        actions: Option<&str>,
    ) -> Result<(), DbErr> {
        let db = manager.get_connection();
        let messages = Messages::Table.to_string();

        db.execute_unprepared("PRAGMA foreign_keys = OFF").await?;
        db.execute_unprepared("BEGIN").await?;

        let result = async {
            db.execute_unprepared(&format!("DROP TABLE IF EXISTS {messages}_new"))
                .await?;

            let action_col = match actions {
                Some(a) => {
                    format!("action VARCHAR(64) NULL CHECK (action IS NULL OR action IN ({a}))")
                }
                None => "action VARCHAR(64) NULL".to_string(),
            };

            db.execute_unprepared(&format!(
                r#"
CREATE TABLE {messages}_new (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL,
    role VARCHAR(20) NOT NULL,
    content JSON NOT NULL DEFAULT '[]',
    step_id UUID NULL,
    model_id TEXT NULL,
    {action_col},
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

            // 已删除的 `compress` 动作：不抄过去。回滚到旧 CHECK 时新表也会拒它，
            // 这里一并过滤，免得 `down()` 半路被 CHECK 挡下来。
            db.execute_unprepared(&format!(
                "INSERT INTO {messages}_new ({COLUMNS}) \
                 SELECT {COLUMNS} FROM {messages} \
                 WHERE action IS NULL OR action <> 'compress'"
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
