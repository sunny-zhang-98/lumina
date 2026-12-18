//! `policy.test_policy`：跑某策略的全部用例，逐条比对。

use super::{str_arg, PolicyCtx};
use crate::tools::sopctx::{check_policy_key, SopTarget};
use crate::tools::{lua, Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "policy.test_policy".into(),
        chinese_name: "跑策略测试".into(),
        group: "策略.用例".into(),
        description: "跑当前 SOP 里某个策略的全部测试用例，返回逐条「实际 vs 预期」是否通过。\
脚本报错会以错误信息形式出现在实际值里。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"key": {"type": "string", "description": "要跑测试的策略 key（policy.list_policies 可查）"}},
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">跑测试</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct TestPolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for TestPolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = SopTarget::resolve(&self.0.sops, &self.0.sea_db, &tctx.session_id).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let sop = t
            .sops
            .get(&t.sop_name)
            .ok_or_else(|| format!("SOP `{}` 不在已加载列表里", t.sop_name))?;
        let Some(p) = sop.spec.policies.get(&key) else {
            return Err(format!("策略 `{key}` 不存在"));
        };
        if p.cases.is_empty() {
            return Ok(ToolOutcome::text("该策略还没有用例，无法测试。"));
        }
        let mut pass = 0;
        let mut out = String::new();
        for (i, c) in p.cases.iter().enumerate() {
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
                "{} #{} expect={} actual={}{} params={}\n",
                if ok { "✓" } else { "✕" },
                i + 1,
                c.expect,
                v.verdict,
                if v.reason.is_empty() {
                    String::new()
                } else {
                    format!("（{}）", v.reason)
                },
                c.params
            ));
        }
        Ok(ToolOutcome::text(format!(
            "{}/{}\n{}",
            pass,
            p.cases.len(),
            out
        )))
    }
}
