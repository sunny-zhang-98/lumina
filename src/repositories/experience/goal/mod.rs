//! 目标（goal）域：DAG 节点 + 依赖边 + 防环。
//!
//! - [`entity`]：`exp_goals` 主表
//! - [`dep`]：`exp_goal_deps` 依赖边
//! - [`ready`]：就绪判定（可执行 / 被阻塞）纯算法
//! - [`crate::repositories::experience::dag`]：防环纯算法

pub mod dep;
pub mod entity;
pub mod ready;

pub use dep::Entity as GoalDep;
pub use entity::Entity as Goal;

use crate::repositories::experience::dag;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QuerySelect, Set, TransactionTrait,
};
use std::collections::{HashMap, HashSet};

/// 新增目标，返回新 id。`parent_id` 为 `None` 即顶层。
pub async fn create<C: ConnectionTrait>(
    db: &C,
    title: &str,
    description: &str,
    expected_value: f32,
    time_cost: f64,
    money_cost: f64,
    parent_id: Option<i32>,
    urgency: Option<i16>,
    importance: Option<i16>,
    difficulty: Option<i16>,
) -> Result<i32, sea_orm::DbErr> {
    let m = entity::ActiveModel {
        title: Set(title.to_string()),
        description: Set(description.to_string()),
        expected_value: Set(expected_value),
        time_cost: Set(time_cost),
        money_cost: Set(money_cost),
        parent_id: Set(parent_id),
        urgency: Set(urgency),
        importance: Set(importance),
        difficulty: Set(difficulty),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(m.id)
}

/// 读一条，不存在返回 `None`。
pub async fn find(
    db: &DatabaseConnection,
    id: i32,
) -> Result<Option<entity::Model>, sea_orm::DbErr> {
    Goal::find_by_id(id).one(db).await
}

/// 列全部目标。
pub async fn list(db: &DatabaseConnection) -> Result<Vec<entity::Model>, sea_orm::DbErr> {
    Goal::find().all(db).await
}

/// 改标题/描述/价值与成本。
pub async fn edit(
    db: &DatabaseConnection,
    id: i32,
    title: &str,
    description: &str,
    expected_value: f32,
    time_cost: f64,
    money_cost: f64,
    urgency: Option<i16>,
    importance: Option<i16>,
    difficulty: Option<i16>,
) -> Result<(), sea_orm::DbErr> {
    let m = Goal::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("goal {id}")))?;
    let mut am: entity::ActiveModel = m.into();
    am.title = Set(title.to_string());
    am.description = Set(description.to_string());
    am.expected_value = Set(expected_value);
    am.time_cost = Set(time_cost);
    am.money_cost = Set(money_cost);
    am.urgency = Set(urgency);
    am.importance = Set(importance);
    am.difficulty = Set(difficulty);
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 改状态（open / doing / done / dropped）。
pub async fn set_status(
    db: &DatabaseConnection,
    id: i32,
    status: &str,
) -> Result<(), sea_orm::DbErr> {
    let m = Goal::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("goal {id}")))?;
    let mut am: entity::ActiveModel = m.into();
    am.status = Set(status.to_string());
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 删除目标（依赖边随外键级联删除）。
pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<(), sea_orm::DbErr> {
    Goal::delete_by_id(id).exec(db).await?;
    Ok(())
}

/// 所有依赖边，形如 `(goal_id, depends_on_id)`。
pub async fn all_edges(db: &DatabaseConnection) -> Result<Vec<(i32, i32)>, sea_orm::DbErr> {
    Ok(GoalDep::find()
        .all(db)
        .await?
        .into_iter()
        .map(|d| (d.goal_id, d.depends_on_id))
        .collect())
}

/// 新增依赖边：`goal` 依赖 `depends_on`。
///
/// 先做防环检测，成环则返回错误、不插入。
pub async fn add_dep(
    db: &DatabaseConnection,
    goal: i32,
    depends_on: i32,
) -> Result<(), sea_orm::DbErr> {
    let edges = all_edges(db).await?;
    if dag::would_cycle(&edges, goal, depends_on) {
        return Err(sea_orm::DbErr::Custom(format!(
            "会形成环：{goal} 依赖 {depends_on}"
        )));
    }
    GoalDep::insert(dep::ActiveModel {
        goal_id: Set(goal),
        depends_on_id: Set(depends_on),
    })
    .on_conflict(
        sea_orm::sea_query::OnConflict::columns([dep::Column::GoalId, dep::Column::DependsOnId])
            .do_nothing()
            .to_owned(),
    )
    .exec(db)
    .await?;
    Ok(())
}

/// 删除依赖边。
pub async fn remove_dep(
    db: &DatabaseConnection,
    goal: i32,
    depends_on: i32,
) -> Result<(), sea_orm::DbErr> {
    GoalDep::delete_many()
        .filter(dep::Column::GoalId.eq(goal))
        .filter(dep::Column::DependsOnId.eq(depends_on))
        .exec(db)
        .await?;
    Ok(())
}

/// 换父级（`None` = 提升到顶层）。防环：新父不能是自己，也不能在自己的子树里。
pub async fn set_parent(
    db: &DatabaseConnection,
    id: i32,
    parent_id: Option<i32>,
) -> Result<(), sea_orm::DbErr> {
    let m = Goal::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("goal {id}")))?;
    if let Some(p) = parent_id {
        if p == id {
            return Err(sea_orm::DbErr::Custom("目标不能以自己为父".into()));
        }
        // 沿 p 的祖先链往上走，遇到 id 说明 id 是 p 的祖先，p 挂到 id 下会成环
        let mut cur = Some(p);
        while let Some(c) = cur {
            if c == id {
                return Err(sea_orm::DbErr::Custom(format!(
                    "会形成环：{id} 是 {p} 的祖先"
                )));
            }
            cur = Goal::find_by_id(c).one(db).await?.and_then(|g| g.parent_id);
        }
    }
    let mut am: entity::ActiveModel = m.into();
    am.parent_id = Set(parent_id);
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 把 `child` 连同它依赖的那一串（沿依赖边向上）一起挂到 `parent` 下。
///
/// 上游 = `child` 直接或间接依赖的全部目标。整个操作在一个事务里。
pub async fn adopt_subtree(
    db: &DatabaseConnection,
    child: i32,
    parent: Option<i32>,
) -> Result<Vec<i32>, sea_orm::DbErr> {
    if let Some(p) = parent {
        if p == child {
            return Err(sea_orm::DbErr::Custom("目标不能以自己为父".into()));
        }
    }
    // 正向后继：goal_id → [depends_on_id]（它依赖谁）
    let mut fwd: HashMap<i32, Vec<i32>> = HashMap::new();
    for (g, d) in all_edges(db).await? {
        fwd.entry(g).or_default().push(d);
    }
    // 从 child 出发收集它依赖的全部上游
    let mut group = vec![child];
    let mut seen = HashSet::new();
    seen.insert(child);
    let mut stack = vec![child];
    while let Some(n) = stack.pop() {
        for &next in fwd.get(&n).into_iter().flatten() {
            if seen.insert(next) {
                group.push(next);
                stack.push(next);
            }
        }
    }
    // 父级若在被移动的这一串里，不能挂过去（会成环）
    if let Some(p) = parent {
        if group.contains(&p) {
            return Err(sea_orm::DbErr::Custom(format!(
                "{p} 在 {child} 的依赖链里，不能互相嵌套"
            )));
        }
    }

    let txn = db.begin().await?;
    for id in &group {
        if let Some(m) = Goal::find_by_id(*id).one(&txn).await? {
            if m.parent_id != parent {
                set_parent_id(&txn, *id, parent).await?;
            }
        }
    }
    txn.commit().await?;
    Ok(group)
}

/// 只写 `parent_id`（+ updated_at）。用 `update_many` 显式给主键条件：
/// 实体 `update` 会把主键也塞进 SET，Postgres 因此报告 0 行而报错。
async fn set_parent_id<C: ConnectionTrait>(
    db: &C,
    id: i32,
    parent: Option<i32>,
) -> Result<(), sea_orm::DbErr> {
    Goal::update_many()
        .col_expr(
            entity::Column::ParentId,
            sea_orm::sea_query::Expr::value(parent),
        )
        .col_expr(
            entity::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(chrono::Utc::now()),
        )
        .filter(entity::Column::Id.eq(id))
        .exec(db)
        .await?;
    Ok(())
}

/// 把 `child` 提到与它的父同级，并让父依赖它（父 → child）。
///
/// 例：`B.parent = A`，执行后 `B.parent = A.parent`、新增依赖边 `A → B`。
/// 整个操作在一个事务里，任一步失败都不留半成品。
pub async fn promote_sibling(db: &DatabaseConnection, child: i32) -> Result<(), sea_orm::DbErr> {
    let c = find(db, child)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("goal {child}")))?;
    let parent_id = c
        .parent_id
        .ok_or_else(|| sea_orm::DbErr::Custom("目标已在顶层，没有父可提".into()))?;
    let p = find(db, parent_id)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("goal {parent_id}")))?;

    // 父依赖子：先在当前边集上校验是否成环
    let edges = all_edges(db).await?;
    if dag::would_cycle(&edges, p.id, c.id) {
        return Err(sea_orm::DbErr::Custom(format!(
            "会形成环：{} 依赖 {}",
            p.id, c.id
        )));
    }

    let txn = db.begin().await?;
    // 子目标升到父的同级
    set_parent_id(&txn, child, p.parent_id).await?;
    // 新增 父 → 子 依赖边（父依赖子）。边可能已存在，存在就跳过
    let exists = GoalDep::find()
        .filter(dep::Column::GoalId.eq(p.id))
        .filter(dep::Column::DependsOnId.eq(child))
        .one(&txn)
        .await?
        .is_some();
    if !exists {
        GoalDep::insert(dep::ActiveModel {
            goal_id: Set(p.id),
            depends_on_id: Set(child),
        })
        .exec(&txn)
        .await?;
    }
    txn.commit().await?;
    Ok(())
}

/// 每个目标的直接子目标数：`parent_id → 数量`。
pub async fn children_count(db: &DatabaseConnection) -> Result<HashMap<i32, i64>, sea_orm::DbErr> {
    use sea_orm::sea_query::Expr;
    let rows = Goal::find()
        .select_only()
        .column(entity::Column::ParentId)
        .column_as(Expr::col(entity::Column::Id).count(), "cnt")
        .filter(entity::Column::ParentId.is_not_null())
        .group_by(entity::Column::ParentId)
        .into_tuple::<(Option<i32>, i64)>()
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(p, c)| p.map(|p| (p, c)))
        .collect())
}

/// 从目标一路向上的祖先链（不含自身），顶层在前。
pub async fn ancestors(
    db: &DatabaseConnection,
    id: i32,
) -> Result<Vec<entity::Model>, sea_orm::DbErr> {
    let mut out = Vec::new();
    let mut cur = Goal::find_by_id(id)
        .one(db)
        .await?
        .and_then(|g| g.parent_id);
    while let Some(c) = cur {
        let Some(g) = Goal::find_by_id(c).one(db).await? else {
            break;
        };
        cur = g.parent_id;
        out.push(g);
    }
    out.reverse();
    Ok(out)
}

/// 全量就绪报告：哪些目标现在可以动手（含只剩翻状态的「收尾项」）、哪些被阻塞。
///
/// 只读 `exp_goals` + `exp_goal_deps`，判定逻辑在 [`ready::compute`]。
pub async fn readiness(db: &DatabaseConnection) -> Result<ready::Report, sea_orm::DbErr> {
    let all = list(db).await?;
    let edges = all_edges(db).await?;
    let lite: Vec<ready::GoalLite> = all
        .iter()
        .map(|g| ready::GoalLite {
            id: g.id,
            parent_id: g.parent_id,
            status: g.status.clone(),
        })
        .collect();
    Ok(ready::compute(&lite, &edges))
}
