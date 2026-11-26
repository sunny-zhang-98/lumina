//! `LuaTool`：一段 Lua 脚本编排既有工具，对外表现为一个工具。
//!
//! - `def` 在构造时从 DB 行拼死；元信息改了要「删旧注册新」，不是原地改。
//! - `execute` 每次新建 Lua 实例、现读 DB 脚本，注入 `tool(name, args)` 宿主函数。

use async_trait::async_trait;
use serde_json::Value;

use crate::repositories::lua_tool::Model;
use crate::tools::{Tool, ToolDef, ToolRegistry};

pub struct LuaTool {
    def: ToolDef,
    /// 组合工具在 DB 里的 id，`execute` 时按它现读脚本。
    id: uuid::Uuid,
    db: sea_orm::DatabaseConnection,
    registry: ToolRegistry,
}

impl LuaTool {
    /// 从 DB 行拼出实例。`def` 在这里定死。
    pub fn from_model(
        row: &Model,
        db: sea_orm::DatabaseConnection,
        registry: ToolRegistry,
    ) -> Self {
        let def = ToolDef {
            // DB 里只存 local 名，命名空间由这里统一加
            name: format!("{NAMESPACE}.{}", row.name),
            chinese_name: row.chinese_name.clone(),
            group: row.group.clone(),
            description: row.description.clone(),
            parameters: row.parameters.clone(),
            params_html: row.params_html.clone().unwrap_or_default(),
            result_html: row.result_html.clone().unwrap_or_default(),
        };
        Self { def, id: row.id, db, registry }
    }
}

/// 组合工具固定的命名空间。
pub const NAMESPACE: &str = "lua";

#[async_trait]
impl Tool for LuaTool {
    fn def(&self) -> &ToolDef {
        &self.def
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        // 现读脚本：DB 是唯一真源，改了就这次生效
        let row = crate::repositories::lua_tool::find(&self.db, self.id)
            .await
            .map_err(|e| format!("读取组合工具失败: {e}"))?
            .ok_or_else(|| format!("组合工具 `{}` 已不存在", self.def.name))?;
        run_script(&row.script, input, self.registry.clone()).await
    }
}

/// JSON → Lua value。
fn json_to_lua(lua: &mlua::Lua, v: &Value) -> mlua::Result<mlua::Value> {
    use mlua::Value as LV;
    Ok(match v {
        Value::Null => LV::Nil,
        Value::Bool(b) => LV::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => LV::Integer(i),
            None => LV::Number(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => LV::String(lua.create_string(s)?),
        Value::Array(a) => {
            let t = lua.create_table()?;
            for (i, item) in a.iter().enumerate() {
                t.set(i + 1, json_to_lua(lua, item)?)?;
            }
            LV::Table(t)
        }
        Value::Object(o) => {
            let t = lua.create_table()?;
            for (k, item) in o {
                t.set(k.as_str(), json_to_lua(lua, item)?)?;
            }
            LV::Table(t)
        }
    })
}

/// Lua value → JSON。
fn lua_to_json(v: &mlua::Value) -> Result<Value, String> {
    use mlua::Value as LV;
    Ok(match v {
        LV::Nil => Value::Null,
        LV::Boolean(b) => Value::Bool(*b),
        LV::Integer(i) => Value::from(*i),
        LV::Number(n) => Value::from(*n),
        LV::String(s) => Value::String(s.to_string_lossy().to_string()),
        LV::Table(t) => {
            let len = t.raw_len();
            if len > 0 {
                let mut arr = Vec::with_capacity(len);
                for i in 1..=len {
                    arr.push(lua_to_json(&t.get::<mlua::Value>(i).map_err(|e| e.to_string())?)?);
                }
                Value::Array(arr)
            } else {
                let mut map = serde_json::Map::new();
                for pair in t.clone().pairs::<String, mlua::Value>() {
                    let (k, val) = pair.map_err(|e| e.to_string())?;
                    map.insert(k, lua_to_json(&val)?);
                }
                Value::Object(map)
            }
        }
        other => return Err(format!("无法转换的 Lua 值: {other:?}")),
    })
}

/// 新建 Lua 实例、注入 `tool()`、跑 `run(input)`、返回字符串。
async fn run_script(
    script: &str,
    input: Value,
    registry: ToolRegistry,
) -> Result<String, String> {
    let lua = mlua::Lua::new();

    // tool["fs.read_file"](args) -> string
    let tool_table = lua.create_table().map_err(|e| format!("创建 tool 表失败: {e}"))?;
    for name in registry.all_names() {
        let Some(tool) = registry.get(&name) else { continue };
        let f = lua
            .create_async_function(move |lua, args: mlua::Value| {
                let tool = tool.clone();
                async move {
                    let input = lua_to_json(&args).map_err(mlua::Error::RuntimeError)?;
                    tool.execute(input).await.map_err(mlua::Error::RuntimeError)
                }
            })
            .map_err(|e| format!("创建宿主函数失败: {e}"))?;
        tool_table.set(name.as_str(), f).map_err(|e| format!("写入 tool 表失败: {e}"))?;
    }
    lua.globals()
        .set("tool", tool_table)
        .map_err(|e| format!("注入 tool 失败: {e}"))?;

    lua.load(script)
        .set_name("lua_tool")
        .exec()
        .map_err(|e| format!("脚本加载失败: {e}"))?;

    let run: mlua::Function = lua
        .globals()
        .get("run")
        .map_err(|_| "脚本未定义 function run(input)".to_string())?;
    let arg = json_to_lua(&lua, &input).map_err(|e| format!("参数转换失败: {e}"))?;
    let ret: mlua::Value = run
        .call_async(arg)
        .await
        .map_err(|e| format!("脚本执行失败: {e}"))?;
    match ret {
        mlua::Value::String(s) => Ok(s.to_string_lossy().to_string()),
        other => Err(format!("run() 必须返回字符串，实得: {other:?}")),
    }
}
