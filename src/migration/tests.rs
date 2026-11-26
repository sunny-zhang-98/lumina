//! 迁移的集成测试。
//!
//! **只在内存 SQLite 上跑**，不碰任何真实数据库。目的不是验证业务逻辑，
//! 而是验证「这套迁移是否方言无关」—— SQLite 比 PG 严格得多（没有
//! `gen_random_uuid()`、`IF NOT EXISTS` 加列、`ALTER COLUMN`），能在它上面
//! 跑通，基本就说明没写死 PG。

use sea_orm::{Database, DatabaseConnection, ConnectionTrait, DbBackend};
use sea_orm_migration::MigratorTrait;

use super::Migrator;

/// 建一个内存 SQLite 库。每次 `Database::connect` 都是全新的。
async fn mem_db() -> DatabaseConnection {
    Database::connect("sqlite::memory:")
        .await
        .expect("连接内存 SQLite 失败")
}

/// 拿库里所有的表名（排除 sqlite 内部表）。
async fn table_names(db: &DatabaseConnection) -> Vec<String> {
    let rows = db
        .query_all(sea_orm::Statement::from_string(
            DbBackend::Sqlite,
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' ORDER BY name"
                .to_string(),
        ))
        .await
        .expect("查表名失败");
    rows.iter()
        .map(|r| r.try_get_by_index::<String>(0).unwrap())
        .collect()
}

/// 全部迁移能跑完，且建出预期数量的表。
#[tokio::test]
async fn up_creates_all_tables() {
    let db = mem_db().await;
    Migrator::up(&db, None)
        .await
        .expect("迁移 up 失败（看错误信息里是哪一句 DDL）");

    let tables = table_names(&db).await;

    // 22 张业务表 + seaql_migrations 记账表。
    assert!(
        tables.contains(&"seaql_migrations".to_string()),
        "缺少迁移记账表"
    );
    assert_eq!(
        tables.len(),
        23,
        "表数量不对，实际建出：{tables:#?}"
    );

    // 抽查几张关键表都在。
    for expected in [
        "roles",
        "sessions",
        "messages",
        "plugins",
        "policies",
        "flow_steps",
        "lua_tools",
        "exp_goals",
        "exp_conclusions",
    ] {
        assert!(
            tables.contains(&expected.to_string()),
            "缺少表 {expected}"
        );
    }
}

/// 已经确认不要的旧表不应该被建出来。
#[tokio::test]
async fn dropped_legacy_tables_are_absent() {
    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("up 失败");

    let tables = table_names(&db).await;
    for gone in [
        "exp_goal_links",
        "exp_action_tags",
        "exp_sessions",
        "exp_selections",
        "exp_actions",
        "exp_directions",
        "flows",
        "context_views",
        "context_view_items",
    ] {
        assert!(
            !tables.contains(&gone.to_string()),
            "表 {gone} 已废弃，不该再建"
        );
    }
}

/// up 之后能完整 down 回去。
#[tokio::test]
async fn down_rolls_everything_back() {
    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("up 失败");
    Migrator::down(&db, None)
        .await
        .expect("down 失败（看错误信息里是哪一句 DDL）");

    let tables = table_names(&db).await;
    assert_eq!(
        tables,
        vec!["seaql_migrations".to_string()],
        "down 之后应只剩记账表，实际：{tables:#?}"
    );
}

/// up → down → up，确认可重复（没有残留约束 / 索引撞名）。
#[tokio::test]
async fn migrations_are_repeatable() {
    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("首次 up 失败");
    Migrator::down(&db, None).await.expect("down 失败");
    Migrator::up(&db, None).await.expect("二次 up 失败");

    let tables = table_names(&db).await;
    assert_eq!(tables.len(), 23, "二次 up 后表数不对：{tables:#?}");
}

/// `roles` 的关键列都在（抽查一张复杂表）。
#[tokio::test]
async fn roles_columns() {
    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("up 失败");

    let cols = db
        .query_all(sea_orm::Statement::from_string(
            DbBackend::Sqlite,
            "SELECT name FROM pragma_table_info('roles')".to_string(),
        ))
        .await
        .expect("查 roles 列失败");

    let names: Vec<String> = cols
        .iter()
        .map(|r| r.try_get_by_index::<String>(0).unwrap())
        .collect();

    for expected in [
        "id",
        "name",
        "system_prompt",
        "tools",
        "default_model_id",
        "default_mode_id",
        "state_selection",
        "meta_tools",
        "start_step_id",
        "created_at",
    ] {
        assert!(names.contains(&expected.to_string()), "roles 缺列 {expected}");
    }
    assert_eq!(names.len(), 10, "roles 列数不对：{names:#?}");
}

/// `SessionRepository::list_with_stats` 在 SQLite 上能跑，且聚合值正确。
///
/// 这条守的是「标量子查询写法在两个库上都成立」—— 原实现用的是 PG 专属的
/// `LEFT JOIN LATERAL`，SQLite 直接语法错误。
#[tokio::test]
async fn list_with_stats_works_on_sqlite() {
    use crate::repositories::session::SessionRepository;
    use sea_orm::{ActiveModelTrait, Set};

    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("up 失败");

    // 一个角色
    let role_id = uuid::Uuid::new_v4();
    crate::repositories::role::ActiveModel {
        id: Set(role_id),
        name: Set("测试角色".to_string()),
        system_prompt: Set(String::new()),
        tools: Set(serde_json::json!([])),
        default_model_id: Set(None),
        default_mode_id: Set(None),
        state_selection: Set(serde_json::json!([])),
        meta_tools: Set(false),
        start_step_id: Set(None),
        created_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("插角色失败");

    // 一个会话
    let session_id = uuid::Uuid::new_v4();
    crate::repositories::session::entity::ActiveModel {
        id: Set(session_id),
        title: Set("测试会话".to_string()),
        state_selection: Set(None),
        trust_level: Set(None),
        mode_id: Set(None),
        active_branch_id: Set(None),
        win_from: Set(0),
        win_summarize: Set(0),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
    }
    .insert(&db)
    .await
    .expect("插会话失败");

    // 一条 session_roles（决定 role_name）
    crate::repositories::session::role_entity::ActiveModel {
        id: Set(uuid::Uuid::new_v4()),
        session_id: Set(session_id),
        role_id: Set(role_id),
        switched_at: Set(chrono::Utc::now()),
    }
    .insert(&db)
    .await
    .expect("插 session_roles 失败");

    // 一条 assistant 消息，token 合计 10 + 20 + 3 + 0 = 33
    crate::repositories::message::entity::ActiveModel {
        id: Set(uuid::Uuid::new_v4()),
        session_id: Set(session_id),
        role: Set("assistant".to_string()),
        content: Set(serde_json::json!([])),
        role_id: Set(Some(role_id)),
        model_id: Set(None),
        created_at: Set(chrono::Utc::now()),
        input_tokens: Set(10),
        output_tokens: Set(20),
        cache_read_input_tokens: Set(3),
        cache_creation_input_tokens: Set(0),
        action: Set(None),
        compress_summary: Set(None),
        summarize_text: Set(None),
        branch: Set(None),
    }
    .insert(&db)
    .await
    .expect("插消息失败");

    let items = SessionRepository::list_with_stats(&db)
        .await
        .expect("list_with_stats 失败（SQL 方言问题看这里）");
    assert_eq!(items.len(), 1, "应该只有一个会话");
    let it = &items[0];
    assert_eq!(it.session.id, session_id);
    assert_eq!(it.role_name.as_deref(), Some("测试角色"), "角色名不对");
    assert_eq!(it.branch_count, 1, "没分支时应为 1（根分支）");
    assert_eq!(it.total_tokens, 33, "token 合计不对");
}

/// `instruction::mine` 在 SQLite 上能跑：从 JSONB 内容里抽文本、模糊过滤、计数。
///
/// 原实现用的是 PG 专属的整数下标 `content -> 0 ->> 'text'`；
/// SQLite 需要 `content -> '$[0]' ->> 'text'`。这条测试就是守这个差异。
#[tokio::test]
async fn instruction_mine_works_on_sqlite() {
    use crate::repositories::instruction;
    use sea_orm::{ActiveModelTrait, Set};

    let db = mem_db().await;
    Migrator::up(&db, None).await.expect("up 失败");

    let session_id = uuid::Uuid::new_v4();
    crate::repositories::session::entity::ActiveModel {
        id: Set(session_id),
        title: Set("s".to_string()),
        state_selection: Set(None),
        trust_level: Set(None),
        mode_id: Set(None),
        active_branch_id: Set(None),
        win_from: Set(0),
        win_summarize: Set(0),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
    }
    .insert(&db)
    .await
    .expect("插会话失败");

    // 两条相同的 user 消息 + 一条不匹配的 + 一条 assistant（不该被统计）
    for (role, text) in [
        ("user", "帮我看看日志"),
        ("user", "帮我看看日志"),
        ("user", "别的话"),
        ("assistant", "帮我看看日志"),
    ] {
        crate::repositories::message::entity::ActiveModel {
            id: Set(uuid::Uuid::new_v4()),
            session_id: Set(session_id),
            role: Set(role.to_string()),
            content: Set(serde_json::json!([{ "type": "text", "text": text }])),
            role_id: Set(None),
            model_id: Set(None),
            created_at: Set(chrono::Utc::now()),
            input_tokens: Set(0),
            output_tokens: Set(0),
            cache_read_input_tokens: Set(0),
            cache_creation_input_tokens: Set(0),
            action: Set(None),
            compress_summary: Set(None),
            summarize_text: Set(None),
            branch: Set(None),
        }
        .insert(&db)
        .await
        .expect("插消息失败");
    }

    let hits = instruction::mine(&db, "看看", 10)
        .await
        .expect("mine 失败（JSON 取值方言问题看这里）");

    assert_eq!(hits.len(), 1, "应该只命中一种文本：{hits:?}");
    assert_eq!(hits[0].text, "帮我看看日志");
    assert_eq!(hits[0].frequency, 2, "应统计到 2 次（assistant 不算）");
}


