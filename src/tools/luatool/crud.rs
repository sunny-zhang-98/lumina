//! 组合工具的 4 个 CRUD 管理工具：`luamgr.add / list / update / delete`。
//!
//! 全部读写**当前会话绑定的 SOP** 的 `scripts` 表。写成功后即时刷新 registry。

use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

use crate::sop::SopRegistry;
use crate::tools::luatool::tool::ScriptDef;
use crate::tools::sopctx::SopTarget;
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolRegistry};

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

/// 写完之后把这批脚本同步进 registry，并适配 `tools` 白名单。
///
/// 同步 registry 是必须的：新脚本不注册，模型根本看不见这个工具。
pub fn sync_after_write(ctx: &MgrCtx, sop_name: &str) {
    if let Some(sop) = ctx.sops.get(sop_name) {
        crate::tools::luatool::sync_spec(&ctx.registry, &ctx.sops, &sop.spec);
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
                "params_html": {"type": "string", "description": "可选：参数渲染模板"},
                "params_text": {"type": "string", "description": "可选：工具卡收起时的单行纯文本摘要模板"},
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
        params_text: "新增组合工具 {{ name }}".into(),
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
        let def = ScriptDef {
            chinese_name: opt_str_arg(&input, "chinese_name").unwrap_or_else(|| name.clone()),
            group: opt_str_arg(&input, "group").unwrap_or_default(),
            description: str_arg(&input, "description"),
            parameters: input
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({"type": "object", "properties": {}})),
            script,
            params_html: opt_str_arg(&input, "params_html"),
            params_text: opt_str_arg(&input, "params_text"),
            result_html: opt_str_arg(&input, "result_html"),
        };
        let raw = serde_json::to_value(&def).map_err(|e| format!("序列化失败: {e}"))?;

        let (k, r) = (name.clone(), raw.clone());
        t.edit(move |spec| {
            if spec.scripts.contains_key(&k) {
                return Err(vec![format!("`lua.{k}` 已存在，改用 luamgr.update")]);
            }
            spec.scripts.insert(k.clone(), r);
            Ok(())
        })?;
        sync_after_write(&self.0, &t.sop_name);

        Ok(ToolOutcome::text(format!(
            "已在 SOP `{}` 里创建组合工具 `{full}`。注意：它还要出现在该 SOP 的 `tools` 里\
             （或开启 meta_tools）才会下发给模型。",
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
        params_html: String::new(),
        params_text: String::new(),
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
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, _input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let Some(sop) = self.0.sops.get(&t.sop_name) else {
            return Err(format!("SOP `{}` 不在已加载列表里", t.sop_name));
        };
        if sop.spec.scripts.is_empty() {
            return Ok(ToolOutcome::text(format!(
                "SOP `{}` 里还没有任何组合工具。",
                t.sop_name
            )));
        }
        let mut out = format!("SOP `{}` 的组合工具：\n", t.sop_name);
        for (key, raw) in &sop.spec.scripts {
            let def = ScriptDef::parse(raw).unwrap_or_default();
            // 有没有进 tools 白名单，直接决定模型看不看得见它。
            let granted = sop.spec.tools.contains_key(&format!("lua.{key}"));
            out.push_str(&format!(
                "- key={} 中文名={} {}\n  描述：{}\n```lua\n{}\n```\n",
                key,
                def.chinese_name,
                if granted {
                    "已加入 tools"
                } else {
                    "⚠️ 不在 tools 里，模型看不见"
                },
                def.description,
                def.script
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
                "params_html": {"type": "string"},
                "params_text": {"type": "string"},
                "result_html": {"type": "string"}
            },
            "required": ["key"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:8px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">修改</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">lua.{{ key }}</code>{% if name %}<span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">→ {{ name }}</span>{% endif %}</div>
  <div style="color:var(--ds-text-soft)">{{ description }}</div>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:140px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ parameters }}</pre>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:200px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#.into(),
        params_text: "修改组合工具 {{ key }}{% if name %} → {{ name }}{% endif %}".into(),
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

        let (k0, nk) = (key.clone(), new_key.clone());
        // 一个字段都没给的话，`edit` 会原样写回 —— 用户以为改了、其实没改。
        // 白名单那几项空串也算「没给」，与下面的 `opt_str_arg` 一致。
        let has_change = new_key.is_some()
            || [
                "chinese_name",
                "group",
                "description",
                "script",
                "params_html",
                "params_text",
                "result_html",
            ]
            .iter()
            .any(|k| opt_str_arg(&input, k).is_some())
            || input.get("parameters").is_some();
        if !has_change {
            return Err(
                "没有要改的字段（可传 name / chinese_name / group / description / \
                 parameters / script / params_html / params_text / result_html）"
                    .into(),
            );
        }
        t.edit(move |spec| {
            let Some(old_raw) = spec.scripts.shift_remove(&k0) else {
                return Err(vec![format!("组合工具 `lua.{k0}` 不存在")]);
            };
            let mut def = ScriptDef::parse(&old_raw).unwrap_or_default();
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
                    return Err(vec!["script 不能为空".to_string()]);
                }
                def.script = v;
            }
            if let Some(v) = opt_str_arg(&input, "params_html") {
                def.params_html = Some(v);
            }
            if let Some(v) = opt_str_arg(&input, "params_text") {
                def.params_text = Some(v);
            }
            if let Some(v) = opt_str_arg(&input, "result_html") {
                def.result_html = Some(v);
            }

            let final_key = nk.clone().unwrap_or_else(|| k0.clone());
            if final_key != k0 {
                if spec.scripts.contains_key(&final_key) {
                    return Err(vec![format!("`lua.{final_key}` 已存在")]);
                }
                // 改名要连带改 `tools` 白名单，否则改名即等于「从模型视野里消失」。
                let old_full = format!("lua.{k0}");
                let new_full = format!("lua.{final_key}");
                if let Some(perm) = spec.tools.shift_remove(&old_full) {
                    spec.tools.insert(new_full, perm);
                }
            }
            let raw = serde_json::to_value(&def).map_err(|e| vec![format!("序列化失败: {e}")])?;
            spec.scripts.insert(final_key, raw);
            Ok(())
        })?;

        // 旧名字的注册由 `sync_spec` 按 spec 对齐摘掉 —— 它拿 `scripts` 的
        // 当前内容跟 registry 比，改名后的旧名自然落在差集里。
        sync_after_write(&self.0, &t.sop_name);

        Ok(ToolOutcome::text(format!(
            "已更新 SOP `{}` 里的组合工具 `lua.{}`，即时生效。",
            t.sop_name,
            new_key.unwrap_or(key)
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
        params_html: String::new(),
        params_text: String::new(),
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

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("组合工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        super::full_name(&key)?;

        let k0 = key.clone();
        t.edit(move |spec| {
            if spec.scripts.shift_remove(&k0).is_none() {
                return Err(vec![format!("组合工具 `lua.{k0}` 不存在")]);
            }
            // 白名单里留着死名字会让 `to_anthropic_tools_filtered` 白查一次。
            spec.tools.shift_remove(&format!("lua.{k0}"));
            Ok(())
        })?;

        // 摘注册交给 `sync_spec`：它按 `scripts` 的当前内容跟 registry 对齐，
        // 刚删掉的名字正好落在差集里。
        sync_after_write(&self.0, &t.sop_name);
        Ok(ToolOutcome::text(format!(
            "已从 SOP `{}` 删除组合工具 `lua.{key}`。",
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
