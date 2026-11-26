//! 组合工具的 4 个 CRUD 管理工具：`luamgr.add / list / update / delete`。
//!
//! 写库成功后**即时刷新 registry**，新工具随即可被勾选。

use async_trait::async_trait;
use sea_orm::DatabaseConnection;
use serde_json::Value;
use std::sync::LazyLock;

use crate::repositories::lua_tool::{self, ActiveModel};
use crate::tools::{Tool, ToolDef};

/// CRUD 工具共享的上下文。
#[derive(Clone)]
pub struct MgrCtx {
    pub db: DatabaseConnection,
    pub registry: crate::tools::ToolRegistry,
}

fn add_def() -> ToolDef {
    ToolDef {
        name: "luamgr.add".into(),
        chinese_name: "新建组合工具".into(),
        group: "组合工具.管理".into(),
        description: "新建一个 Lua 组合工具：写一段脚本把已有工具编排成新工具。\
脚本必须定义 function run(input)，input 是该工具的参数 table。\
脚本内用 tool[\"内部名\"]({参数}) 调用其它已注册工具（如 fs.read_file、web.search），\
它返回该工具的结果字符串。run() 必须 return 一个字符串作为本工具的结果。\
脚本无 io/os/print 等能力。注意：新建后要在角色面板勾选才会对 LLM 生效。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "工具名（不含 lua. 前缀），如 research，最终注册为 lua.research"},
                "chinese_name": {"type": "string", "description": "中文显示名"},
                "group": {"type": "string", "description": "面板分组，形如 文件.读取"},
                "description": {"type": "string", "description": "发给 LLM 的工具描述"},
                "parameters": {"type": "object", "description": "本工具参数的 JSON Schema"},
                "script": {"type": "string", "description": "Lua 源码，须定义 function run(input)"},
                "params_html": {"type": "string", "description": "可选：参数渲染模板"},
                "result_html": {"type": "string", "description": "可选：结果渲染模板"}
            },
            "required": ["name", "description", "parameters", "script"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:8px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">工具</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">lua.{{ name }}</code><span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">{{ chinese_name }}</span></div>
  <div style="color:var(--ds-text-soft)">{{ description }}</div>
  <code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm);color:var(--ds-text-dim)">{{ group }}</code>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:140px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ parameters }}</pre>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#.into(),
        result_html: String::new(),
    }
}

pub struct Add(pub MgrCtx);

#[async_trait]
impl Tool for Add {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(add_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let name = str_arg(&input, "name").trim().to_string();
        let full = super::full_name(&name)?;
        if lua_tool::find_by_name(&self.0.db, &name).await.map_err(|e| e.to_string())?.is_some() {
            return Err(format!("工具 `{full}` 已存在，改用 luamgr.update"));
        }
        let row = create_row(&self.0.db, &input, &name).await?;
        super::register_row(&self.0.registry, &row, &self.0.db).map_err(|e| e.to_string())?;
        Ok(format!("已创建组合工具 `{full}`（id={}），记得在角色面板勾选它。", row.id))
    }
}

fn list_def() -> ToolDef {
    ToolDef {
        name: "luamgr.list".into(),
        chinese_name: "列出组合工具".into(),
        group: "组合工具.管理".into(),
        description: "列出全部 Lua 组合工具（id、名称、描述、脚本）。改之前先看现状。".into(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
        params_html: String::new(),
        result_html: String::new(),
    }
}

pub struct List(pub MgrCtx);

#[async_trait]
impl Tool for List {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(list_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        let rows = lua_tool::list(&self.0.db).await.map_err(|e| e.to_string())?;
        if rows.is_empty() {
            return Ok("当前没有任何组合工具。".into());
        }
        let mut out = String::new();
        for r in rows {
            out.push_str(&format!(
                "- id={} name={} 中文名={}\n  {}\n```lua\n{}\n```\n",
                r.id, r.name, r.chinese_name, r.description, r.script
            ));
        }
        Ok(out)
    }
}

fn update_def() -> ToolDef {
    ToolDef {
        name: "luamgr.update".into(),
        chinese_name: "修改组合工具".into(),
        group: "组合工具.管理".into(),
        description: "按 id 修改一个组合工具。只传要改的字段即可；传了 script 则整段替换。\
改名时会把旧名字的注册摘掉、按新名字重新注册。写库成功后立即生效。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "组合工具 id（luamgr.list 可查）"},
                "name": {"type": "string", "description": "新的工具名（不含 lua. 前缀）"},
                "chinese_name": {"type": "string"},
                "group": {"type": "string"},
                "description": {"type": "string"},
                "parameters": {"type": "object", "description": "新的参数 JSON Schema"},
                "script": {"type": "string"},
                "params_html": {"type": "string"},
                "result_html": {"type": "string"}
            },
            "required": ["id"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:8px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">修改</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">id={{ id }}</code><span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">{{ name }}</span></div>
  <div style="color:var(--ds-text-soft)">{{ description }}</div>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:140px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ parameters }}</pre>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#.into(),
        result_html: String::new(),
    }
}

pub struct Update(pub MgrCtx);

#[async_trait]
impl Tool for Update {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "id")?;
        let old = lua_tool::find(&self.0.db, id).await.map_err(|e| e.to_string())?
            .ok_or_else(|| format!("组合工具 {id} 不存在"))?;
        let new_name = opt_str_arg(&input, "name").unwrap_or_else(|| old.name.clone());
        // 改名时确保新名字不撞别的行
        if new_name != old.name {
            let full = super::full_name(&new_name)?;
            if lua_tool::find_by_name(&self.0.db, &new_name).await.map_err(|e| e.to_string())?.is_some() {
                return Err(format!("工具 `{full}` 已存在"));
            }
        }
        let row = update_row(&self.0.db, old, &input, &new_name).await?;
        // 先摘旧名，再按新名注册（幂等覆盖）
        super::unregister_row(&self.0.registry, &row.0);
        super::register_row(&self.0.registry, &row.1, &self.0.db).map_err(|e| e.to_string())?;
        Ok(format!("已更新组合工具 `{}.{}`，即时生效。", super::tool::NAMESPACE, row.1.name))
    }
}

fn uuid_arg(v: &Value, key: &str) -> Result<uuid::Uuid, String> {
    let s = str_arg(v, key);
    uuid::Uuid::parse_str(s.trim()).map_err(|_| format!("{key} 不是合法 uuid: {s}"))
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "luamgr.delete".into(),
        chinese_name: "删除组合工具".into(),
        group: "组合工具.管理".into(),
        description: "按 id 删除一个组合工具：删库并立即从可用工具里摘掉。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "组合工具 id（luamgr.list 可查）"}
            },
            "required": ["id"]
        }),
        params_html: String::new(),
        result_html: String::new(),
    }
}

pub struct Delete(pub MgrCtx);

#[async_trait]
impl Tool for Delete {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "id")?;
        let name = lua_tool::find(&self.0.db, id).await.map_err(|e| e.to_string())?
            .ok_or_else(|| format!("组合工具 {id} 不存在"))?
            .name;
        let removed = lua_tool::delete(&self.0.db, id).await.map_err(|e| e.to_string())?;
        if !removed {
            return Err(format!("组合工具 {id} 删除失败（可能已不存在）"));
        }
        super::unregister_row(&self.0.registry, &name);
        Ok(format!("已删除组合工具 `{name}`（id={id}）。"))
    }
}

fn str_arg(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn opt_str_arg(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string())
}

/// 把输入里的非空字段覆盖到旧行上，返回 (旧名, 新行)。
async fn update_row(
    db: &DatabaseConnection,
    old: lua_tool::Model,
    input: &Value,
    new_name: &str,
) -> Result<(String, lua_tool::Model), String> {
    use sea_orm::{ActiveModelTrait, Set};
    let old_name = old.name.clone();
    let mut am: ActiveModel = old.into();
    if let Some(n) = opt_str_arg(input, "name").filter(|s| !s.trim().is_empty()) {
        am.name = Set(n);
    }
    if let Some(v) = opt_str_arg(input, "chinese_name") {
        am.chinese_name = Set(v);
    }
    if let Some(v) = opt_str_arg(input, "group") {
        am.group = Set(v);
    }
    if let Some(v) = opt_str_arg(input, "description") {
        am.description = Set(v);
    }
    if let Some(v) = input.get("parameters") {
        am.parameters = Set(v.clone());
    }
    if let Some(v) = opt_str_arg(input, "script").filter(|s| !s.trim().is_empty()) {
        am.script = Set(v);
    }
    am.params_html = Set(opt_str_arg(input, "params_html"));
    am.result_html = Set(opt_str_arg(input, "result_html"));
    am.updated_at = Set(chrono::Utc::now().into());
    let _ = new_name;
    let row = am.update(db).await.map_err(|e| e.to_string())?;
    Ok((old_name, row))
}

/// 从输入拼入库字段并 insert。
async fn create_row(
    db: &DatabaseConnection,
    input: &Value,
    name: &str,
) -> Result<lua_tool::Model, String> {
    use sea_orm::{ActiveModelTrait, Set};
    let params = input.get("parameters").cloned().unwrap_or(serde_json::json!({}));
    let script = str_arg(input, "script");
    if script.trim().is_empty() {
        return Err("缺少 script".into());
    }
    ActiveModel {
        name: Set(name.to_string()),
        chinese_name: Set(opt_str_arg(input, "chinese_name").unwrap_or_else(|| name.to_string())),
        group: Set(opt_str_arg(input, "group").unwrap_or_default()),
        description: Set(str_arg(input, "description")),
        parameters: Set(params),
        script: Set(script),
        params_html: Set(opt_str_arg(input, "params_html")),
        result_html: Set(opt_str_arg(input, "result_html")),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_err(|e| e.to_string())
}
