//! `policy.test_policy`：跑某策略的全部用例，逐条比对。

use super::{uuid_arg, PolicyCtx};
use crate::repositories::{policy, policy_case};
use crate::tools::{lua, Tool, ToolDef};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "policy.test_policy".into(),
        chinese_name: "跑策略测试".into(),
        group: "策略.用例".into(),
        description: "跑某个策略的全部测试用例，返回逐条「实际 vs 预期」是否通过。\
脚本报错会以错误信息形式出现在实际值里。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"policy_id": {"type": "string", "description": "要跑测试的策略 id（policy.list_policies 可查）"}},
            "required": ["policy_id"]
        }),
        params_html: r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">跑测试</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ policy_id }}</code></div>"#
            .into(),
        result_html: String::new(),
    }
}

pub struct TestPolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for TestPolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let pid = uuid_arg(&input, "policy_id")?;
        let p = policy::find(&self.0.sea_db, pid)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("策略 {pid} 不存在"))?;
        let cases = policy_case::list(&self.0.sea_db, pid).await.map_err(|e| e.to_string())?;
        if cases.is_empty() {
            return Ok("该策略还没有用例，无法测试。".into());
        }
        let mut pass = 0;
        let mut out = String::new();
        for c in &cases {
            let v = if p.kind == "danger" {
                lua::run_danger(&p.script, &c.params)
            } else {
                lua::run_guard(&p.script, &c.params)
            };
            let ok = v.verdict == c.expect;
            if ok {
                pass += 1;
            }
            out.push_str(&format!(
                "{} expect={} actual={}{} params={}\n",
                if ok { "✓" } else { "✕" },
                c.expect,
                v.verdict,
                if v.reason.is_empty() { String::new() } else { format!("（{}）", v.reason) },
                c.params
            ));
        }
        Ok(format!("{}/{}\n{}", pass, cases.len(), out))
    }
}
