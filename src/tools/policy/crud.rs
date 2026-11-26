//! 策略增删改查 4 个工具。

use super::{str_arg, uuid_arg, PolicyCtx};
use crate::repositories::{policy, policy_case};
use crate::tools::{Tool, ToolContext, ToolDef};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn list_def() -> ToolDef {
    ToolDef {
        name: "policy.list_policies".into(),
        chinese_name: "列出策略".into(),
        group: "策略.管理".into(),
        description: "列出全部工具策略（id、归属工具 tool、名称、kind、脚本），以及它们的用例数量。\
用于在修改前查看现状；tool 字段表示该策略只对那个工具生效。"
            .into(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
        params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">范围</span><span>全部策略</span></div>"#
            .into(),
        result_html: String::new(),
    }
}

pub struct ListPolicies(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for ListPolicies {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(list_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        let rows = policy::list(&self.0.sea_db).await.map_err(|e| e.to_string())?;
        if rows.is_empty() {
            return Ok("当前没有任何策略。".into());
        }
        let mut out = String::new();
        for p in rows {
            let n = policy_case::list(&self.0.sea_db, p.id).await.map_err(|e| e.to_string())?.len();
            out.push_str(&format!(
                "- id={} tool={} name={} kind={} 用例{}条\n```lua\n{}\n```\n",
                p.id, p.tool, p.name, p.kind, n, p.script
            ));
        }
        Ok(out)
    }
}

fn create_def() -> ToolDef {
    ToolDef {
        name: "policy.create_policy".into(),
        chinese_name: "新建策略".into(),
        group: "策略.管理".into(),
        description: "新建一个工具策略（不绑定角色，需用户在角色面板手动选择才生效）。\
脚本是一段 Lua，必须定义 function check(params)：params 就是该工具调用时的参数 table，\
例如 fs.run_command 的 params.command。脚本只能读 params，没有 io/os/print，\
必须 return 一个字符串：danger 返回 \"safe\"/\"risky\"，blacklist / whitelist 返回 \"pass\"/\"ask\"/\"deny\"，\
可带原因如 \"deny: 禁止删除\"。出错或返回值不认识按不通过处理。\
不确定某个工具的 params 有哪些字段时，先用 fs 工具或历史调用确认，再写脚本。\
建完建议用 policy.add_test_case + policy.test_policy 验证。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "description": "策略生效的工具名，必须是已注册工具，如 fs.run_command、fs.read_file"
                },
                "kind": {
                    "type": "string",
                    "enum": ["danger", "blacklist", "whitelist"],
                    "description": "danger=危险检测，返回 safe/risky；blacklist=自动工具放行判定（全票 pass 才放行），返回 pass/ask/deny；whitelist=需审批工具的快速放行（任一 pass 就放行），返回 pass/ask/deny"
                },
                "name": {"type": "string", "description": "策略名称，全局唯一"},
                "script": {
                    "type": "string",
                    "description": "Lua 脚本源码，必须定义 function check(params) 并 return 判定字符串"
                }
            },
            "required": ["tool", "kind", "name", "script"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">工具</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ tool }}</code><span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ kind }}</span></div>
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">名称</span><span>{{ name }}</span></div>
  {% if script %}<pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>{% endif %}
</div>"#
        .into(),
        result_html: String::new(),
    }
}

pub struct CreatePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for CreatePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(create_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        self.create(input).await
    }

    async fn execute_rich(
        &self,
        input: Value,
        _ctx: &ToolContext,
    ) -> Result<crate::tools::ToolOutcome, String> {
        self.create(input).await.map(crate::tools::ToolOutcome::text)
    }
}

impl CreatePolicy {
    async fn create(&self, input: Value) -> Result<String, String> {
        let tool = str_arg(&input, "tool");
        if tool.is_empty() {
            return Err("必须指定 tool（策略所属的工具名，如 fs.run_command）".into());
        }
        let kind = str_arg(&input, "kind");
        if !policy::kind_ok(&kind) {
            return Err("kind 只能是 danger / blacklist / whitelist".into());
        }
        let name = str_arg(&input, "name");
        let script = str_arg(&input, "script");
        let p = policy::create(&self.0.sea_db, &name, &tool, &kind, &script)
            .await
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "已创建策略「{}」（id={}，tool={}，kind={}）。未绑定到任何角色，请用户在角色面板里选择它。",
            p.name, p.id, p.tool, p.kind
        ))
    }
}

fn update_def() -> ToolDef {
    ToolDef {
        name: "policy.update_policy".into(),
        chinese_name: "修改策略".into(),
        group: "策略.管理".into(),
        description: "修改策略的脚本，可选改名 / 改 kind / 改归属工具。改动对所有引用它的角色立即生效。\
改 kind 时注意：danger 与 black/whitelist 的脚本返回值不同（safe/risky vs pass/ask/deny），脚本也要一起改。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "policy_id": {"type": "string", "description": "策略 id（policy.list_policies 可查）"},
                "script": {"type": "string", "description": "新的 Lua 完整脚本（整段替换）"},
                "name": {"type": "string", "description": "可选，新名称"},
                "kind": {
                    "type": "string",
                    "enum": ["danger", "blacklist", "whitelist"],
                    "description": "可选，改策略类型；脚本返回值语义需同步调整"
                },
                "tool": {"type": "string", "description": "可选，改归属的工具名"}
            },
            "required": ["policy_id", "script"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ policy_id }}</code></div>
  {% if name %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">改名</span><span>{{ name }}</span></div>{% endif %}
  {% if tool %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">归属</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ tool }}</code></div>{% endif %}
  {% if kind %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">类型</span><span style="font-size:.7rem;color:var(--ds-accent)">{{ kind }}</span></div>{% endif %}
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#
        .into(),
        result_html: String::new(),
    }
}

pub struct UpdatePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for UpdatePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "policy_id")?;
        let script = str_arg(&input, "script");
        let name = input.get("name").and_then(Value::as_str).map(str::to_string);
        let kind = input.get("kind").and_then(Value::as_str).map(str::to_string);
        if let Some(k) = kind.as_deref().filter(|k| !k.is_empty()) {
            if !policy::kind_ok(k) {
                return Err("kind 只能是 danger / blacklist / whitelist".into());
            }
        }
        let tool = input.get("tool").and_then(Value::as_str).map(str::to_string);
        let p = policy::update_script(
            &self.0.sea_db,
            id,
            name.as_deref(),
            tool.as_deref(),
            kind.as_deref(),
            &script,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(format!("已更新策略「{}」（id={}，tool={}，kind={}）", p.name, p.id, p.tool, p.kind))
    }
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "policy.delete_policy".into(),
        chinese_name: "删除策略".into(),
        group: "策略.管理".into(),
        description: "删除策略，同时级联删除其全部用例。所有引用它的角色链会留下失效 id。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"policy_id": {"type": "string", "description": "要删除的策略 id（policy.list_policies 可查）"}},
            "required": ["policy_id"]
        }),
        params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">删除</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ policy_id }}</code></div>"#
            .into(),
        result_html: String::new(),
    }
}

pub struct DeletePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for DeletePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "policy_id")?;
        policy_case::delete_by_policy(&self.0.sea_db, id).await.map_err(|e| e.to_string())?;
        let ok = policy::delete(&self.0.sea_db, id).await.map_err(|e| e.to_string())?;
        Ok(if ok { format!("已删除策略 {id}") } else { format!("策略 {id} 不存在") })
    }
}
