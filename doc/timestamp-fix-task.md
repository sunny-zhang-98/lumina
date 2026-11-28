# 修复会话排序问题：统一 SQLite 时间戳格式

> 交给执行 Agent 的任务说明。所有行号基于当前代码，执行前请以实际内容为准（文件可能已变动）。

## 背景：问题是什么

`src/repositories/session/mod.rs` 里，会话的 `updated_at` 有两种写法混存：

| 写入路径 | 代码 | 存进 SQLite 的格式 | 长度 |
|---|---|---|---|
| 新建会话 `create` | `Set(now.into())` → chrono | `2026-11-28T12:15:00.762003+00:00` | 32 |
| `touch` / `set_step` / `update_title` 等 | `Expr::current_timestamp()` → SQLite 函数 | `2026-11-28 12:33:40` | 19 |

`sessions` 表的时间列类型是 `timestamp_with_timezone_text`（**TEXT**），SQLite 按**字符串字典序**排序。
`'T'`(0x54) > `' '`(0x20)，导致同一天内 19 字符格式的行可能排到 32 字符格式的行**后面**，顺序错乱。

实际库里已确认有 2 行是 19 字符的脏数据。

## 修复方案：统一由 Rust（chrono）生成时间戳

核心原则：**时间戳只由一层产生**，全项目统一用 `chrono::Utc::now()`，不用 SQL 的 `CURRENT_TIMESTAMP`。

---

## 任务一：改 `src/repositories/session/mod.rs` 的 8 处

把这些行（当前约 250/267/280/323/344/386/418/441 行）：

```rust
                sea_orm::sea_query::Expr::current_timestamp().into(),
```

全部替换为：

```rust
                sea_orm::sea_query::Expr::value(chrono::Utc::now()),
```

**验证**：改完后 `grep -c "current_timestamp()" src/repositories/session/mod.rs` 应为 0，
`grep -c "Expr::value(chrono::Utc::now())" src/repositories/session/mod.rs` 应为 8。

> 涉及函数：`set_step` / `update_title` / `touch` / `set_state_selection` / `set_mode` /
> `set_trust_level` / `set_active_branch` / `set_windows`

---

## 任务二：给 6 处依赖 DEFAULT 的 INSERT 补显式时间

**为什么必须做**：migration 里这些列有 `DEFAULT CURRENT_TIMESTAMP`。任务三会删掉它。
而这些 INSERT 用了 `..Default::default()` 没给时间，删掉 DEFAULT 后会触发
`NOT NULL constraint failed` 运行时错误。**必须先补时间，再删 DEFAULT。**

### 2.1 `src/repositories/instruction.rs` — `create`（约 105 行）

```rust
pub async fn create(
    db: &DatabaseConnection,
    content: &str,
    note: &str,
) -> Result<Model, DbErr> {
    let now = chrono::Utc::now();
    ActiveModel {
        content: Set(content.to_string()),
        note: Set(note.to_string()),
        use_count: Set(0),
        created_at: Set(now.into()),   // 新增
        updated_at: Set(now.into()),   // 新增
        ..Default::default()
    }
    .insert(db)
    .await
}
```

### 2.2 `src/repositories/flow/mod.rs` — 新建 frame（约 25 行）

表 `flow_frames` 只有 `created_at`，**没有 `updated_at`**。

```rust
    let am = entity::frame::ActiveModel {
        session_id: Set(session_id),
        step_id: Set(step_id),
        payload: Set(payload),
        created_at: Set(chrono::Utc::now()),   // 新增
        ..Default::default()
    };
```

### 2.3 `src/repositories/experience/idea.rs` — `create`（约 30 行）

```rust
    let m = ActiveModel {
        content: Set(content.to_string()),
        created_at: Set(chrono::Utc::now()),   // 新增
        updated_at: Set(chrono::Utc::now()),   // 新增
        ..Default::default()
    }
```

### 2.4 `src/repositories/experience/capital.rs` — `create`（约 29 行）

```rust
    let m = ActiveModel {
        title: Set(title.to_string()),
        description: Set(description.to_string()),
        created_at: Set(chrono::Utc::now()),   // 新增
        updated_at: Set(chrono::Utc::now()),   // 新增
        ..Default::default()
    }
```

### 2.5 `src/repositories/experience/goal/mod.rs` — 建 goal（约 33 行）

在 `difficulty: Set(difficulty),` 之后新增：

```rust
        created_at: Set(chrono::Utc::now()),   // 新增
        updated_at: Set(chrono::Utc::now()),   // 新增
```

### 2.6 `src/repositories/experience/conclusion/mod.rs` — `add`（约 124 行）

```rust
    let am = entity::ActiveModel {
        title: Set(title.to_string()),
        description: Set(description.to_string()),
        goal_id: Set(goal_id),
        created_at: Set(chrono::Utc::now()),   // 新增
        updated_at: Set(chrono::Utc::now()),   // 新增
        ..Default::default()
    };
```

### 不需要改的

- `src/repositories/experience/tag.rs` — `exp_tags` 表只有 `id` + `name`，无时间字段。
- `src/repositories/message/mod.rs` 两处 — 都已显式给 `created_at`。
- 其余 `..Default::default()` 处 — 均已显式给时间（policy_case / policy / branch / session）。

---

## 任务三：删 `src/migration/m20261129_000001_initial.rs` 的 22 处 default

删除以下 22 个行号上的整行：

```
156, 162, 195, 289, 364, 370, 433, 466, 501, 559, 616,
622, 654, 660, 732, 738, 841, 847, 906, 912, 1031, 1037
```

要删的内容形如：

```rust
                            .default(Expr::current_timestamp()),
```

**⚠️ 注意**：删完后 `Expr` 这个 import 可能变成未使用，如果编译报 `unused import: Expr`，
检查文件里是否还有其他地方用 `Expr::`；若没有则删掉对应的 `use`。

**⚠️ 重要说明**：这个 migration 已经跑过了，改它**对现有数据库没有影响**，
只影响「全新空库从零建表」的情况。这一点要理解清楚，不要以为改了就修好了现有库。

**验证**：`grep -c "default(Expr::current_timestamp())" src/migration/m20261129_000001_initial.rs` 应为 0。

---

## 任务四：洗数据库里的 2 行脏数据

```bash
cd ~/.local/share/lumina
# 先备份（若尚未备份）
cp lumina.db lumina.db.bak-$(date +%Y%m%d-%H%M%S)

# 把 19 字符格式补成 32 字符 RFC3339
sqlite3 lumina.db "UPDATE sessions SET updated_at = replace(updated_at,' ','T')||'.000000+00:00' WHERE length(updated_at)=19;"

# 验证：应只剩 32 一种长度
sqlite3 lumina.db "SELECT length(updated_at), count(*) FROM sessions GROUP BY 1;"
```

**期望输出**：只有一行 `32|238`（或类似的总数），不再有 `19|...`。

### 遗留项（可选，需用户决定）

`messages.created_at` 有 132 行是 **35 字符**（纳秒精度 9 位，其余是微秒 6 位）。
`plugins.updated_at` 有 1 行同样是 35 字符。

这**不影响跨秒排序**，但同一秒内多条消息的先后可能不稳定。若要彻底统一，
可再做一步把纳秒截断成微秒：

```sql
-- 把 .123456789+00:00 截成 .123456+00:00（35 -> 32 字符）
UPDATE messages SET created_at = substr(created_at,1,26)||'+00:00' WHERE length(created_at)=35;
UPDATE plugins SET updated_at = substr(updated_at,1,26)||'+00:00' WHERE length(updated_at)=35;
```

> 这一步**默认不做**，先问用户。

---

## 验证清单

1. `cargo build` 通过，无新增 error。
2. `cargo test sop::` 通过（确认没碰到 SOP 相关逻辑）。
3. 上面各任务的 grep / sqlite 验证命令输出符合预期。
4. 启动应用，会话列表按「最近活动」排序正常——新建一个会话、发条消息后再看它是否排到最前面。

## 注意事项

- 项目是 Rust **bin crate**（不是 lib），跑测试用 `cargo test <pattern>`，不要加 `--lib`。
- 数据库路径：`~/.local/share/lumina/lumina.db`（由 `config.rs` 的 `APP_NAME` 派生，不是项目里的 `data/`）。
- 改数据前务必先 `PRAGMA wal_checkpoint(TRUNCATE)` 再备份，否则 WAL 里的新数据不在 `.db` 文件里。
