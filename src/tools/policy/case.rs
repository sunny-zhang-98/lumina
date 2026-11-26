//! 测试用例 4 个工具。

use super::{str_arg, uuid_arg, PolicyCtx};
use crate::repositories::{policy, policy_case};
use crate::tools::{Tool, ToolDef};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

/// `expect` 按 kind 校验。
fn valid_expect(kind: &str, v: &str) -> bool {
    match kind {
        "danger" => v == "safe" || v == "risky",
        _ => matches!(v, "pass" | "ask" | "deny"),
    }
}

fn list_def() -> ToolDef {
    ToolDef {
        name: "policy.list_test_cases".into(),
        chinese_name: "列出用例".into(),
        group: "策略.用例".into(),
        description: "列出某个策略的全部测试用例（id、工具、参数、预期、来源）。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "policy_id": {"type": "string", "description": "策略 id（policy.list_policies 可查）"}
            },
            "required": ["policy_id"]
        }),
        params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ policy_id }}</code></div>"#
            .into(),
        result_html: String::new(),
    }
}

pub struct ListCases(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for ListCases {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(list_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "policy_id")?;
        let rows = policy_case::list(&self.0.sea_db, id).await.map_err(|e| e.to_string())?;
        if rows.is_empty() {
            return Ok("该策略还没有用例。".into());
        }
        let mut out = String::new();
        for c in rows {
            out.push_str(&format!(
                "- id={} expect={} source={} params={}\n",
                c.id, c.expect, c.source, c.params
            ));
        }
        Ok(out)
    }
}

fn add_def() -> ToolDef {
    ToolDef {
        name: "policy.add_test_case".into(),
        chinese_name: "添加用例".into(),
        group: "策略.用例".into(),
        description: "给策略加一条测试用例：一段工具调用参数 + 期望的判定结果。\
blacklist / whitelist 的 expect 是 pass/ask/deny，danger 是 safe/risky。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "policy_id": {"type": "string", "description": "策略 id（policy.list_policies 可查）"},
                "params": {
                    "type": "object",
                    "description": "要喂给 check(params) 的工具调用参数对象，例如 {\"command\": \"rm -rf /\"}"
                },
                "expect": {
                    "type": "string",
                    "description": "期望判定：blacklist / whitelist 用 pass/ask/deny，danger 用 safe/risky"
                }
            },
            "required": ["policy_id", "params", "expect"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ policy_id }}</code><span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ expect }}</span></div>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ params }}</pre>
</div>"#
        .into(),
        result_html: String::new(),
    }
}

pub struct AddCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for AddCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(add_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let pid = uuid_arg(&input, "policy_id")?;
        let p = policy::find(&self.0.sea_db, pid)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("策略 {pid} 不存在"))?;
        let expect = str_arg(&input, "expect");
        if !valid_expect(&p.kind, &expect) {
            return Err(format!("kind={} 的 expect 不合法：{expect}", p.kind));
        }
        let params = input.get("params").cloned().unwrap_or(Value::Null);
        let c = policy_case::add(&self.0.sea_db, pid, params.clone(), &expect, "ai")
            .await
            .map_err(|e| e.to_string())?;
        Ok(format!("已添加用例 id={}（expect={expect}）", c.id))
    }
}

fn update_def() -> ToolDef {
    ToolDef {
        name: "policy.update_test_case".into(),
        chinese_name: "修改用例".into(),
        group: "策略.用例".into(),
        description: "修改用例的参数或预期值（都可省略，只改给的字段）。\
expect 必须符合策略 kind：blacklist / whitelist 是 pass/ask/deny，danger 是 safe/risky。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "case_id": {"type": "string", "description": "用例 id（policy.list_test_cases 可查）"},
                "params": {
                    "type": "object",
                    "description": "可选，新参数对象；省略则不改"
                },
                "expect": {
                    "type": "string",
                    "description": "可选，新期望判定：blacklist / whitelist 用 pass/ask/deny，danger 用 safe/risky"
                }
            },
            "required": ["case_id"]
        }),
        params_html: r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">用例</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ case_id }}</code>{% if expect %}<span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ expect }}</span>{% endif %}</div>
  {% if params %}<pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ params }}</pre>{% endif %}
</div>"#
        .into(),
        result_html: String::new(),
    }
}

pub struct UpdateCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for UpdateCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "case_id")?;
        let expect = input.get("expect").and_then(Value::as_str).map(str::to_string);
        if let Some(e) = &expect {
            let c = policy_case::find(&self.0.sea_db, id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("用例 {id} 不存在"))?;
            let p = policy::find(&self.0.sea_db, c.policy_id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "用例所属策略已不存在".to_string())?;
            if !valid_expect(&p.kind, e) {
                return Err(format!("kind={} 的 expect 不合法：{e}", p.kind));
            }
        }
        policy_case::update(
            &self.0.sea_db,
            id,
            input.get("params").cloned(),
            expect.as_deref(),
        )
            .await
            .map_err(|e| e.to_string())?;
        Ok(format!("已更新用例 {id}"))
    }
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "policy.delete_test_case".into(),
        chinese_name: "删除用例".into(),
        group: "策略.用例".into(),
        description: "删除一条测试用例。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"case_id": {"type": "string", "description": "要删除的用例 id（policy.list_test_cases 可查）"}},
            "required": ["case_id"]
        }),
        params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">删除用例</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ case_id }}</code></div>"#
            .into(),
        result_html: String::new(),
    }
}

pub struct DeleteCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for DeleteCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let id = uuid_arg(&input, "case_id")?;
        let ok = policy_case::delete(&self.0.sea_db, id).await.map_err(|e| e.to_string())?;
        Ok(if ok { format!("已删除用例 {id}") } else { format!("用例 {id} 不存在") })
    }
}
