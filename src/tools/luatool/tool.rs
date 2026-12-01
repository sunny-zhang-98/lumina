//! `LuaTool`：一段 Lua 脚本编排既有工具，对外表现为一个工具。
//!
//! - **脚本来源是 SOP 文件**：`sop.yaml` 的 `scripts` 表里，key 就是工具名
//!   （注册为 `lua.<key>`）。DB 里没有组合工具了 —— 角色被 SOP 取代之后，
//!   组合工具也跟着进了文件。
//! - `def` 在构造时从 spec 里的定义拼死；改了元信息要「删旧注册新」。
//! - `execute` 每次现读 SOP（内存快照），脚本改了下次调用即生效。

use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;

use crate::sop::SopRegistry;
use crate::tools::{Tool, ToolDef, ToolRegistry};

pub struct LuaTool {
    def: ToolDef,
    /// 脚本在 `SopSpec.scripts` 里的 key（不带 `lua.` 前缀）。
    key: String,
    /// 脚本属于哪份 SOP。
    sop_name: String,
    sops: SopRegistry,
    registry: ToolRegistry,
}

/// 组合工具固定的命名空间。
pub const NAMESPACE: &str = "lua";

/// `SopSpec.scripts` 里一条定义的强类型视图。
///
/// 存成 `Value` 是为了让手写 `sop.yaml` 时不必凑齐所有字段；
/// 这里反序列化时全部给默认值，只要求 `script` 有内容。
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, Default)]
pub struct ScriptDef {
    #[serde(default)]
    pub chinese_name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: Value,
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub params_html: Option<String>,
    #[serde(default)]
    pub params_text: Option<String>,
    #[serde(default)]
    pub result_html: Option<String>,
}

impl ScriptDef {
    /// 从一个 `Value` 解析。解析失败返回可读错误。
    pub fn parse(v: &Value) -> Result<Self, String> {
        serde_json::from_value(v.clone())
            .map_err(|e| format!("scripts 里的定义格式不对：{e}"))
    }
}

impl LuaTool {
    /// 从 SOP + key 拼出实例。`def` 在这里定死。
    pub fn from_script(
        sop_name: &str,
        key: &str,
        def: &ScriptDef,
        sops: SopRegistry,
        registry: ToolRegistry,
    ) -> Self {
        let parameters = if def.parameters.is_object() {
            def.parameters.clone()
        } else {
            serde_json::json!({"type": "object", "properties": {}})
        };
        let tool_def = ToolDef {
            name: format!("{NAMESPACE}.{key}"),
            chinese_name: if def.chinese_name.is_empty() {
                key.to_string()
            } else {
                def.chinese_name.clone()
            },
            group: def.group.clone(),
            description: def.description.clone(),
            parameters,
            params_html: def.params_html.clone().unwrap_or_default(),
            params_text: def.params_text.clone().unwrap_or_default(),
            result_html: def.result_html.clone().unwrap_or_default(),
        };
        Self {
            def: tool_def,
            key: key.to_string(),
            sop_name: sop_name.to_string(),
            sops,
            registry,
        }
    }

    /// 脚本在 `SopSpec.scripts` 里的 key（不带 `lua.` 前缀）。
    pub fn key(&self) -> &str {
        &self.key
    }

    /// 脚本属于哪份 SOP。
    pub fn sop_name(&self) -> &str {
        &self.sop_name
    }
}

#[async_trait]
impl Tool for LuaTool {
    fn def(&self) -> &ToolDef {
        &self.def
    }

    fn as_lua(&self) -> Option<&LuaTool> {
        Some(self)
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        self.run(input, None).await
    }

    /// Lua 脚本里可以调别的工具（`tool["fs.read_file"](...)`），而那些工具
    /// 现在住在 hub 里、**必须有会话上下文**才跑得起来（工作目录来自
    /// `SessionLive.workspace_root`）。所以这里要把 `ctx` 一路传下去：
    /// 只走默认的 `execute_rich` → `execute` 的话，脚本一调 `fs.*` 就报
    /// 「本机工具需要会话上下文」。
    async fn execute_with(
        &self,
        input: Value,
        ctx: &crate::tools::ToolContext,
        _runner: &(dyn crate::tools::ToolRunner),
    ) -> Result<crate::tools::ToolOutcome, String> {
        self.run(input, Some(ctx))
            .await
            .map(crate::tools::ToolOutcome::text)
    }
}

impl LuaTool {
    /// 执行脚本。`ctx` 为 `None` 时脚本里调本机工具会失败 —— 只有测试和
    /// 不碰工具的纯计算脚本走这条路。
    async fn run(
        &self,
        input: Value,
        ctx: Option<&crate::tools::ToolContext>,
    ) -> Result<String, String> {
        // 现读内存快照：SOP 改了（热加载 / 工具写入）这次就生效。
        let sop = self
            .sops
            .get(&self.sop_name)
            .ok_or_else(|| format!("组合工具所属的 SOP `{}` 已不存在", self.sop_name))?;
        let raw = sop
            .spec
            .scripts
            .get(&self.key)
            .ok_or_else(|| format!("SOP `{}` 里已没有脚本 `{}`", self.sop_name, self.key))?;
        let def = ScriptDef::parse(raw)?;
        run_script(&def.script, input, self.registry.clone(), ctx).await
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

struct NoRunner;

#[async_trait]
impl crate::tools::ToolRunner for NoRunner {
    async fn list(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }
    async fn detail(&self, _name: &str) -> Option<Value> {
        None
    }
    async fn invoke(
        &self,
        name: &str,
        _params: Value,
    ) -> Result<crate::tools::ToolOutcome, String> {
        Err(format!("Lua 脚本里不能通过元工具调用 `{name}`，请直接调用它"))
    }
}

/// 新建 Lua 实例、注入 `tool()`、跑 `run(input)`、返回字符串。
async fn run_script(
    script: &str,
    input: Value,
    registry: ToolRegistry,
    ctx: Option<&crate::tools::ToolContext>,
) -> Result<String, String> {
    let lua = mlua::Lua::new();
    // 克隆一份带进闭包：`ctx` 是借用，而下面的闭包是 `'static`。
    let ctx = ctx.cloned();

    // tool["fs.read_file"](args) -> string
    let tool_table = lua.create_table().map_err(|e| format!("创建 tool 表失败: {e}"))?;
    for name in registry.all_names() {
        let Some(tool) = registry.get(&name) else { continue };
        let ctx = ctx.clone();
        let f = lua
            .create_async_function(move |lua, args: mlua::Value| {
                let tool = tool.clone();
                let ctx = ctx.clone();
                async move {
                    let input = lua_to_json(&args).map_err(mlua::Error::RuntimeError)?;
                    // 有上下文就走 `execute_with` —— 本机工具（`fs.*`）只能从这条路进来，
                    // 它要从中拿会话的工作目录。没有上下文时退回 `execute`，
                    // 让纯计算型工具和不需要上下文的场景照常能用。
                    match ctx {
                        Some(ref c) => tool
                            .execute_with(input, c, &NoRunner)
                            .await
                            .map(|o| o.content)
                            .map_err(mlua::Error::RuntimeError),
                        None => tool.execute(input).await.map_err(mlua::Error::RuntimeError),
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{ToolContext, ToolRegistry, shell};

    /// 脚本里能调 `fs.*`，且拿得到会话的工作目录。
    /// 钉住一个真实故障：`fs.*` 搬回 hub 后必须从 `ToolContext` 拿工作目录，
    /// 而脚本原来走的是不带上下文的 `tool.execute(input)`。
    #[tokio::test]
    async fn script_can_call_builtin_tools_with_session_context() {
        let dir = std::env::temp_dir().join(format!("lumina-lua-ctx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hello.txt"), "来自脚本的内容").unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();

        let registry = ToolRegistry::new();
        shell::register_all(&registry);

        let script = "function run(input)\n  return tool[\"fs.read_file\"]({ path = input.path })\nend\n";

        let ctx = ToolContext {
            session_id: "s".into(),
            tool_use_id: "t1".into(),
            workspace_root: Some(dir.to_string_lossy().into_owned()),
            staging: std::sync::Arc::new(shell::Staging::default()),
        };

        let out = run_script(
            script,
            serde_json::json!({"path": "hello.txt"}),
            registry.clone(),
            Some(&ctx),
        )
        .await
        .expect("脚本里调 fs.read_file 应当成功");
        assert_eq!(out, "来自脚本的内容");

        // 没有上下文时必须失败，而不是悄悄用别的工作目录。
        let err = run_script(script, serde_json::json!({"path": "hello.txt"}), registry, None)
            .await
            .expect_err("没有会话上下文时不该成功");
        assert!(err.contains("工作目录") || err.contains("会话上下文"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
