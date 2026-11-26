//! `roles` 表（角色：提示词 + 工具白名单 + 默认工作模式 …）。
//!
//! 数据访问全量走 SeaORM（见 README 的硬性规定）。实体即 DTO —— 对外仍以
//! `models::role::Role` 的身份暴露，`Model::to_role` 负责这次转换，免得越界到
//! api / agent 那一层去改类型。

use crate::models::role::{Role, ToolSetting};
use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, DatabaseConnection, DbErr, EntityTrait, QueryOrder, Set};
use serde::{Deserialize, Serialize};

// 注意：`entity::prelude::*` 会把 `Iden` 带进来，使 `&str::to_string()` 在
// `Iden` 和 `ToString` 之间歧义。所以下面遇到字符串转换统一写成
// `ToString::to_string(x)`，不用方法调用形式。

// ── 实体 ──────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "roles")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub name: String,
    pub system_prompt: String,
    /// 工具白名单 + 每个工具的 auto_run 与策略引用。JSONB。
    pub tools: Json,
    pub default_model_id: Option<String>,
    /// 默认工作模式（放行策略）。可空 = 间接调用一律拒绝。
    pub default_mode_id: Option<Uuid>,
    /// 默认勾选的插件状态，完整名 `<plugin_id>.<state_key>`。
    pub state_selection: Json,
    /// 是否下发四个元工具。见 `crate::tools::meta`。
    pub meta_tools: bool,
    /// 这张流的起点节点。
    pub start_step_id: Option<Uuid>,
    pub created_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

impl Model {
    /// 转成对外模型。JSON 列在这里反序列化 —— 失败按「空」处理而不是报错，
    /// 和旧行可能是脏的这种情况保持一致。
    pub fn to_role(&self) -> Role {
        Role {
            id: self.id,
            name: self.name.clone(),
            system_prompt: self.system_prompt.clone(),
            tools: serde_json::from_value(self.tools.clone()).unwrap_or_default(),
            default_model_id: self.default_model_id.clone(),
            default_mode_id: self.default_mode_id,
            state_selection: serde_json::from_value(self.state_selection.clone())
                .unwrap_or_default(),
            meta_tools: self.meta_tools,
            created_at: self.created_at.into(),
        }
    }
}

/// 序列化失败退化成空数组：这些列 NOT NULL，写 NULL 会直接炸；而 `Vec<T>` 的序列化
/// 实际不可能失败，这个兜底只是不 panic。
fn json_of<T: serde::Serialize + ?Sized>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

// ── 数据访问 ──────────────────────────────────────────────────────────────

pub struct RoleRepository;

impl RoleRepository {
    /// 查询所有角色，按名称排序
    pub async fn find_all(db: &DatabaseConnection) -> Result<Vec<Role>, DbErr> {
        let rows = Entity::find().order_by_asc(Column::Name).all(db).await?;
        Ok(rows.iter().map(Model::to_role).collect())
    }

    pub async fn find_by_id(db: &DatabaseConnection, id: Uuid) -> Result<Option<Role>, DbErr> {
        let row = Entity::find_by_id(id).one(db).await?;
        Ok(row.map(|r| r.to_role()))
    }

    /// 新建角色。`default_mode_id` 不在这里写 —— 它落在 `role_flow::set_mode`，
    /// 保持和 update 同一条路径（那一列原本就是单独写入的）。
    pub async fn create(
        db: &DatabaseConnection,
        name: &str,
        system_prompt: &str,
        tools: &[ToolSetting],
        default_model_id: Option<&str>,
        state_selection: &[String],
        meta_tools: bool,
    ) -> Result<Role, DbErr> {
        let active = ActiveModel {
            id: Set(Uuid::new_v4()),
            name: Set(ToString::to_string(name)),
            system_prompt: Set(ToString::to_string(system_prompt)),
            tools: Set(json_of(tools)),
            default_model_id: Set(default_model_id.map(str::to_string)),
            state_selection: Set(json_of(state_selection)),
            meta_tools: Set(meta_tools),
            created_at: Set(chrono::Utc::now()),
            ..Default::default()
        };
        let row = active.insert(db).await?;
        Ok(row.to_role())
    }

    pub async fn delete(db: &DatabaseConnection, id: Uuid) -> Result<bool, DbErr> {
        let result = Entity::delete_by_id(id).exec(db).await?;
        Ok(result.rows_affected > 0)
    }

    pub async fn update(
        db: &DatabaseConnection,
        id: Uuid,
        system_prompt: &str,
        tools: &[ToolSetting],
        default_model_id: Option<&str>,
        state_selection: &[String],
        meta_tools: bool,
    ) -> Result<Option<Role>, DbErr> {
        let Some(row) = Entity::find_by_id(id).one(db).await? else {
            return Ok(None);
        };
        let mut active: ActiveModel = row.into();
        active.system_prompt = Set(ToString::to_string(system_prompt));
        active.tools = Set(json_of(tools));
        active.default_model_id = Set(default_model_id.map(str::to_string));
        active.state_selection = Set(json_of(state_selection));
        active.meta_tools = Set(meta_tools);
        let row = active.update(db).await?;
        Ok(Some(row.to_role()))
    }
}

/// 初始化预设角色（幂等：仅在 roles 表为空时插入）。
/// 提供 5 个内置角色：General Assistant、Code Expert、File Explorer、
/// System Operator、Web Researcher，每个角色有不同的工具白名单和 auto_run 设置。
pub async fn seed_default_roles(db: &DatabaseConnection) -> Result<(), DbErr> {
    if Entity::find().count(db).await? > 0 {
        return Ok(());
    }

    // Helper to build ToolSetting list
    fn ts(list: &[(&str, bool)]) -> Vec<ToolSetting> {
        list.iter()
            .map(|(name, auto_run)| ToolSetting {
                name: ToString::to_string(name),
                auto_run: *auto_run,
                policy_ids: Vec::new(),
            })
            .collect()
    }

    let defaults: Vec<(&str, &str, Vec<ToolSetting>)> = vec![
        (
            "General Assistant",
            "You are a helpful, general-purpose AI assistant.",
            ts(&[
                ("fs.read_file", true),
                ("fs.list_dir", true),
                ("fs.run_command", false),
                ("web.search", true),
            ]),
        ),
        (
            "Code Expert",
            "You are an expert software engineer.",
            ts(&[
                ("fs.read_file", true),
                ("fs.list_dir", true),
                ("fs.run_command", false),
            ]),
        ),
        (
            "File Explorer",
            "You are a file system navigator. Read-only access only.",
            ts(&[("fs.read_file", true), ("fs.list_dir", true)]),
        ),
        (
            "System Operator",
            "You are a system administrator and shell expert.",
            ts(&[
                ("fs.run_command", false),
                ("fs.read_file", true),
                ("fs.list_dir", true),
            ]),
        ),
        (
            "Web Researcher",
            "You are a web research specialist. No shell access.",
            ts(&[("web.search", true), ("fs.read_file", true)]),
        ),
    ];

    let now = chrono::Utc::now();
    for (name, system_prompt, tools) in &defaults {
        let active = ActiveModel {
            id: Set(Uuid::new_v4()),
            name: Set(ToString::to_string(name)),
            system_prompt: Set(ToString::to_string(system_prompt)),
            tools: Set(json_of(tools)),
            default_model_id: Set(None),
            state_selection: Set(serde_json::Value::Array(Vec::new())),
            meta_tools: Set(false),
            created_at: Set(now),
            ..Default::default()
        };
        active.insert(db).await?;
    }

    Ok(())
}
