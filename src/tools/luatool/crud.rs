//! 组合工具的 4 个 CRUD 管理工具：`luamgr.add / list / update / delete`。
//!
//! 全部读写**当前会话绑定的 SOP** 的 `tools/<name>.yaml`。写成功后即时刷新 registry。

use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

use crate::sop::{SopRegistry, ToolSpec};
use crate::tools::sopctx::SopTarget;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolRegistry, ToolTpl};

/// 从工具入参里取 `tpl`。写坏了（不是对象 / 字段类型不对）就当没给 ——
/// 模板只影响展示，不该让整次 CRUD 失败。
fn tpl_arg(input: &Value) -> Option<ToolTpl> {
    input
        .get("tpl")
        .and_then(|v| serde_json::from_value::<ToolTpl>(v.clone()).ok())
}

/// CRUD 工具共享的上下文。
#[derive(Clone)]
pub struct MgrCtx {
    /// 读会话绑定用。
    pub sea_db: sea_orm::DatabaseConnection,
    pub sops: SopRegistry,
    pub registry: ToolRegistry,
}

/// 定位本次要写的 SOP。
async fn target(ctx: &MgrCtx, tctx: &ToolContext) -> Result<SopTarget, String> {
    SopTarget::resolve(&ctx.sops, &ctx.sea_db, &tctx.session_id).await
}

/// 写完之后把这批工具同步进 registry。
pub fn sync_after_write(ctx: &MgrCtx, sop_name: &str) {
    if let Some(sop) = ctx.sops.get(sop_name) {
        crate::tools::luatool::sync_sop(&ctx.registry, &ctx.sops, &sop);
    }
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
                "tpl": {"type": "object", "description": "可选：渲染模板组（jinja2）。字段：args 参数视图 / args_label 单行参数摘要 / result 结果视图 / preview 预览视图 / result_label 单行结果摘要"}
            },
            "required": ["name", "description", "parameters", "script"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:8px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">工具</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">lua.{{ name }}</code><span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">{{ chinese_name }}</span></div>
  <div style="color:var(--ds-text-soft)">{{ description }}</div>
  <code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm);color:var(--ds-text-dim)">{{ group }}</code>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:140px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ parameters }}</pre>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#
                    .into(),
            ),
            args_label: Some("新增组合工具 {{ name }}".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct Add(pub MgrCtx);

#[async_trait]
impl Tool for Add {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(add_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let name = str_arg(&input, "name").trim().to_string();
        let full = super::full_name(&name)?;
        let script = str_arg(&input, "script");
        if script.trim().is_empty() {
            return Err("缺少 script".into());
        }
        if t.tool(&name).is_some() {
            return Err(format!("`lua.{name}` 已存在，改用 luamgr.update"));
        }
        let spec = ToolSpec {
            api_version: 2,
            name: name.clone(),
            chinese_name: opt_str_arg(&input, "chinese_name").unwrap_or_else(|| name.clone()),
            group: opt_str_arg(&input, "group").unwrap_or_default(),
            description: str_arg(&input, "description"),
            parameters: input
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}})),
            script,
            tpl: tpl_arg(&input),
            resources: Vec::new(),
            write: false,
        };
        t.save_tool(&spec)?;
        sync_after_write(&self.0, &t.sop_name);

        Ok(ToolOutcome::text(format!(
            "已在 SOP `{}` 里创建工具 `{full}`。注意：它还要被某个场景引用（或开启 meta_tools）才会下发给模型。",
            t.sop_name
        )))
    }
}

fn list_def() -> ToolDef {
    ToolDef {
        name: "luamgr.list".into(),
        chinese_name: "列出组合工具".into(),
        group: "组合工具.管理".into(),
        description:
            "列出当前会话所绑定 SOP 里定义的全部 Lua 组合工具（key、中文名、描述、脚本）。\
改之前先看现状。"
                .into(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
        tpl: Default::default(),
        resources: Vec::new(),
        write: false,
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
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, _input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let names = t.tool_names();
        if names.is_empty() {
            return Ok(ToolOutcome::text(format!(
                "SOP `{}` 里还没有任何工具。",
                t.sop_name
            )));
        }
        let mut out = format!("SOP `{}` 的工具：\n", t.sop_name);
        for key in names {
            let Some(def) = t.tool(&key) else { continue };
            out.push_str(&format!(
                "- name={} 中文名={}\n  描述：{}\n```lua\n{}\n```\n",
                key, def.chinese_name, def.description, def.script
            ));
        }
        Ok(ToolOutcome::text(out))
    }
}

fn update_def() -> ToolDef {
    ToolDef {
        name: "luamgr.update".into(),
        chinese_name: "修改组合工具".into(),
        group: "组合工具.管理".into(),
        description: "按 key 修改当前 SOP 里的一个组合工具（脚本在 sop.yaml 的 scripts 里）。\
只传要改的字段即可；传了 script 则整段替换。改名时会把旧名字的注册摘掉、\
按新名字重新注册，并把它在 `tools` 白名单里的位置一起挪过去。改完立即生效。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "要改的组合工具 key（不含 lua. 前缀，luamgr.list 可查）"},
                "name": {"type": "string", "description": "可选，改名后的新 key（不含 lua. 前缀）"},
                "chinese_name": {"type": "string"},
                "group": {"type": "string"},
                "description": {"type": "string"},
                "parameters": {"type": "object", "description": "新的参数 JSON Schema"},
                "script": {"type": "string"},
                "tpl": {"type": "object", "description": "可选：渲染模板组（jinja2）：args 参数视图 / args_label 单行参数摘要 / result 结果视图 / preview 预览视图 / result_label 单行结果摘要"}
            },
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:8px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">修改</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">lua.{{ key }}</code>{% if name %}<span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">→ {{ name }}</span>{% endif %}</div>
  <div style="color:var(--ds-text-soft)">{{ description }}</div>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:140px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ parameters }}</pre>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#
                    .into(),
            ),
            args_label: Some(
                "修改组合工具 {{ key }}{% if name %} → {{ name }}{% endif %}".into(),
            ),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct Update(pub MgrCtx);

#[async_trait]
impl Tool for Update {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        super::full_name(&key)?;
        let new_key = opt_str_arg(&input, "name").map(|s| s.trim().to_string());
        if let Some(k) = &new_key {
            super::full_name(k)?;
        }

        let has_change = new_key.is_some()
            || ["chinese_name", "group", "description", "script"]
                .iter()
                .any(|k| opt_str_arg(&input, k).is_some())
            || input.get("parameters").is_some()
            || input.get("tpl").is_some();
        if !has_change {
            return Err(
                "没有要改的字段（可传 name / chinese_name / group / description / \
                 parameters / script / tpl）"
                    .into(),
            );
        }

        let Some(mut def) = t.tool(&key) else {
            return Err(format!("工具 `lua.{key}` 不存在"));
        };
        if let Some(v) = opt_str_arg(&input, "chinese_name") {
            def.chinese_name = v;
        }
        if let Some(v) = opt_str_arg(&input, "group") {
            def.group = v;
        }
        if let Some(v) = opt_str_arg(&input, "description") {
            def.description = v;
        }
        if let Some(v) = input.get("parameters") {
            def.parameters = v.clone();
        }
        if let Some(v) = opt_str_arg(&input, "script") {
            if v.trim().is_empty() {
                return Err("script 不能为空".into());
            }
            def.script = v;
        }
        if let Some(v) = tpl_arg(&input) {
            def.tpl = Some(v);
        }

        let final_key = new_key.clone().unwrap_or_else(|| key.clone());
        if final_key != key {
            if t.tool(&final_key).is_some() {
                return Err(format!("`lua.{final_key}` 已存在"));
            }
            def.name = final_key.clone();
        }

        t.save_tool(&def)?;
        if final_key != key {
            t.remove_tool(&key)?;
        }
        sync_after_write(&self.0, &t.sop_name);

        Ok(ToolOutcome::text(format!(
            "已更新 SOP `{}` 里的工具 `lua.{final_key}`，即时生效。",
            t.sop_name
        )))
    }
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "luamgr.delete".into(),
        chinese_name: "删除组合工具".into(),
        group: "组合工具.管理".into(),
        description: "按 key 删除一个组合工具：从 SOP 的 `scripts` 里删掉、\
从 `tools` 白名单里摘掉，并立即从可用工具里移除。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "组合工具 key（不含 lua. 前缀，luamgr.list 可查）"}
            },
            "required": ["key"]
        }),
        tpl: Default::default(),
        resources: Vec::new(),
        write: false,
    }
}

pub struct Delete(pub MgrCtx);

#[async_trait]
impl Tool for Delete {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        super::full_name(&key)?;

        if t.tool(&key).is_none() {
            return Err(format!("工具 `lua.{key}` 不存在"));
        }
        t.remove_tool(&key)?;
        sync_after_write(&self.0, &t.sop_name);
        Ok(ToolOutcome::text(format!(
            "已从 SOP `{}` 删除工具 `lua.{key}`。",
            t.sop_name
        )))
    }
}

fn str_arg(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn opt_str_arg(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string())
}
