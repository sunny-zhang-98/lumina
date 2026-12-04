//! 结论（conclusion）域实体。
//!
//! - [`entity`]：`exp_conclusions` 主表
//! - [`tag`]：`exp_conclusion_tags`（结论↔标签）
//! - [`link`]：`exp_conclusion_links`（结论↔结论，带权）

pub mod entity;
pub mod link;
pub mod tag;

pub use entity::Entity as Conclusion;
pub use tag::Entity as ConclusionTag;

use crate::models::experience::ExperienceConclusion;
use crate::repositories::experience::tag::{self as exp_tag, Entity as Tag};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

/// 标签写：把名字数组 upsert 进 `exp_tags`，返回 id 列表。
async fn upsert_tags(
    db: &DatabaseConnection,
    names: &[String],
) -> Result<Vec<i32>, sea_orm::DbErr> {
    let mut ids = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        // name 唯一：先查，没有则插
        let existing = Tag::find()
            .filter(exp_tag::Column::Name.eq(name))
            .one(db)
            .await?;
        let id = match existing {
            Some(t) => t.id,
            None => {
                let m = exp_tag::ActiveModel {
                    name: Set(name.to_string()),
                    ..Default::default()
                }
                .insert(db)
                .await?;
                m.id
            }
        };
        ids.push(id);
    }
    Ok(ids)
}

/// 读某结论的标签名（按名排序）。
async fn tags_of(db: &DatabaseConnection, id: i32) -> Result<Vec<String>, sea_orm::DbErr> {
    let rows = ConclusionTag::find()
        .filter(tag::Column::ConclusionId.eq(id))
        .all(db)
        .await?;
    let ids: Vec<i32> = rows.into_iter().map(|r| r.tag_id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = Tag::find()
        .filter(exp_tag::Column::Id.is_in(ids))
        .all(db)
        .await?
        .into_iter()
        .map(|t| t.name)
        .collect();
    names.sort();
    Ok(names)
}

/// 整体替换某结论的标签。
async fn set_tags(
    db: &DatabaseConnection,
    id: i32,
    names: &[String],
) -> Result<(), sea_orm::DbErr> {
    ConclusionTag::delete_many()
        .filter(tag::Column::ConclusionId.eq(id))
        .exec(db)
        .await?;
    for tag_id in upsert_tags(db, names).await? {
        ConclusionTag::insert(tag::ActiveModel {
            conclusion_id: Set(id),
            tag_id: Set(tag_id),
        })
        .on_conflict(
            sea_orm::sea_query::OnConflict::columns([
                tag::Column::ConclusionId,
                tag::Column::TagId,
            ])
            .do_nothing()
            .to_owned(),
        )
        .exec(db)
        .await?;
    }
    Ok(())
}

/// 组装 DTO：Model + 标签。
async fn to_dto(
    db: &DatabaseConnection,
    m: entity::Model,
) -> Result<ExperienceConclusion, sea_orm::DbErr> {
    let tags = tags_of(db, m.id).await?;
    Ok(ExperienceConclusion {
        id: m.id,
        title: m.title,
        description: m.description,
        status: m.status,
        created_at: m.created_at,
        updated_at: m.updated_at,
        goal_id: m.goal_id,
        tags,
    })
}

/// 新增结论，返回新 id。
pub async fn add(
    db: &DatabaseConnection,
    title: &str,
    description: &str,
    tags: &[String],
    goal_id: Option<i32>,
) -> Result<i32, sea_orm::DbErr> {
    let am = entity::ActiveModel {
        title: Set(title.to_string()),
        description: Set(description.to_string()),
        goal_id: Set(goal_id),
        created_at: Set(chrono::Utc::now()),
        updated_at: Set(chrono::Utc::now()),
        ..Default::default()
    };
    let m = am.insert(db).await?;
    set_tags(db, m.id, tags).await?;
    Ok(m.id)
}

/// 读一条（含标签），不存在返回 `None`。
pub async fn find(
    db: &DatabaseConnection,
    id: i32,
) -> Result<Option<ExperienceConclusion>, sea_orm::DbErr> {
    match Conclusion::find_by_id(id).one(db).await? {
        Some(m) => Ok(Some(to_dto(db, m).await?)),
        None => Ok(None),
    }
}

/// 列结论，可选按 `status` / `tag` / `keyword`（标题/描述）过滤，按 `updated_at` 倒序。
pub async fn list(
    db: &DatabaseConnection,
    status: Option<&str>,
    tag: Option<&str>,
    keyword: Option<&str>,
) -> Result<Vec<ExperienceConclusion>, sea_orm::DbErr> {
    let mut q = Conclusion::find();
    if let Some(s) = status {
        q = q.filter(entity::Column::Status.eq(s));
    }
    let models = q.order_by_desc(entity::Column::UpdatedAt).all(db).await?;

    let kw = keyword.map(|k| k.to_lowercase());
    let mut out = Vec::new();
    for m in models {
        let dto = to_dto(db, m).await?;
        if let Some(t) = tag {
            if !dto.tags.iter().any(|x| x == t) {
                continue;
            }
        }
        if let Some(k) = &kw {
            let hit =
                dto.title.to_lowercase().contains(k) || dto.description.to_lowercase().contains(k);
            if !hit {
                continue;
            }
        }
        out.push(dto);
    }
    Ok(out)
}

/// 列某目标下的结论（含标签），按 `updated_at` 倒序。
pub async fn list_by_goal(
    db: &DatabaseConnection,
    goal_id: i32,
) -> Result<Vec<ExperienceConclusion>, sea_orm::DbErr> {
    let models = Conclusion::find()
        .filter(entity::Column::GoalId.eq(goal_id))
        .order_by_desc(entity::Column::UpdatedAt)
        .all(db)
        .await?;
    let mut out = Vec::new();
    for m in models {
        out.push(to_dto(db, m).await?);
    }
    Ok(out)
}

/// 改标题/描述/挂靠目标。
pub async fn edit(
    db: &DatabaseConnection,
    id: i32,
    title: &str,
    description: &str,
    goal_id: Option<i32>,
) -> Result<(), sea_orm::DbErr> {
    let m = Conclusion::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("conclusion {id}")))?;
    let mut am: entity::ActiveModel = m.into();
    am.title = Set(title.to_string());
    am.description = Set(description.to_string());
    am.goal_id = Set(goal_id);
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 部分更新：标题/描述必改，标签「给了才改」，目标总是应用。
pub async fn update(
    db: &DatabaseConnection,
    id: i32,
    title: &str,
    description: &str,
    tags: Option<&[String]>,
    goal_id: Option<i32>,
) -> Result<(), sea_orm::DbErr> {
    let m = Conclusion::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("conclusion {id}")))?;
    let mut am: entity::ActiveModel = m.into();
    am.title = Set(title.to_string());
    am.description = Set(description.to_string());
    am.goal_id = Set(goal_id);
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    if let Some(tags) = tags {
        set_tags(db, id, tags).await?;
    }
    Ok(())
}

/// 改状态。
pub async fn set_status(
    db: &DatabaseConnection,
    id: i32,
    status: &str,
) -> Result<(), sea_orm::DbErr> {
    let m = Conclusion::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound(format!("conclusion {id}")))?;
    let mut am: entity::ActiveModel = m.into();
    am.status = Set(status.to_string());
    am.updated_at = Set(chrono::Utc::now());
    am.update(db).await?;
    Ok(())
}

/// 删除。
pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<(), sea_orm::DbErr> {
    Conclusion::delete_by_id(id).exec(db).await?;
    Ok(())
}
