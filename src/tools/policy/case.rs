//! 测试用例 4 个工具。
//!
//! 用例现在内联在 `PolicyDef.cases`（`sop.yaml` 里），没有独立 id。
//! 定位方式是 `(策略 key, 用例下标)` —— 下标从 1 开始，与 `list` 输出一致。

use super::{opt_str_arg, str_arg, PolicyCtx};
use crate::sop::spec::PolicyCase;
use crate::tools::sopctx::{check_policy_key, valid_expect, SopTarget};
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

/// 本次要写的 SOP。
async fn target(ctx: &PolicyCtx, tctx: &ToolContext) -> Result<SopTarget, String> {
    SopTarget::resolve(&ctx.sops, &ctx.sea_db, &tctx.session_id).await
}

/// 用例下标：1-based，便于和 `list_test_cases` 的输出对齐。
fn case_index(input: &Value) -> Result<usize, String> {
    let raw = str_arg(input, "index");
    let n: usize = raw
        .trim()
        .parse()
        .map_err(|_| format!("`index` 必须是正整数（从 1 开始），实得：{raw}"))?;
    if n == 0 {
        return Err("`index` 从 1 开始".into());
    }
    Ok(n)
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
                "key": {"type": "string", "description": "策略 key（policy.list_policies 可查）"}
            },
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct ListCases(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for ListCases {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(list_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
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
            return Ok(ToolOutcome::text(format!("策略 `{key}` 还没有用例。")));
        }
        let mut out = format!("策略 `{key}` 的用例（kind={}）：\n", p.kind);
        for (i, c) in p.cases.iter().enumerate() {
            out.push_str(&format!(
                "- index={} expect={} params={}\n",
                i + 1,
                c.expect,
                c.params
            ));
        }
        Ok(ToolOutcome::text(out))
    }
}

fn add_def() -> ToolDef {
    ToolDef {
        name: "policy.add_test_case".into(),
        chinese_name: "添加用例".into(),
        group: "策略.用例".into(),
        description: "给当前 SOP 里的策略加一条测试用例：一段工具调用参数 + 期望的判定结果。\
blacklist / whitelist 的 expect 是 pass/ask/deny，danger 是 safe/risky。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "策略 key（policy.list_policies 可查）"},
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
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code><span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ expect }}</span></div>
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ params }}</pre>
</div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct AddCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for AddCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(add_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let expect = str_arg(&input, "expect").trim().to_string();
        let params = input.get("params").cloned().unwrap_or(Value::Null);

        let mut idx = 0usize;
        let idx_ref = &mut idx;
        let k0 = key.clone();
        t.edit(move |spec| {
            let Some(p) = spec.policies.get_mut(&k0) else {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            };
            if !valid_expect(&p.kind, &expect) {
                return Err(vec![format!(
                    "kind={} 的 expect 不合法：{expect}（可选 {}）",
                    p.kind,
                    if p.kind == "danger" {
                        "safe / risky"
                    } else {
                        "pass / ask / deny"
                    }
                )]);
            }
            p.cases.push(PolicyCase { params, expect });
            *idx_ref = p.cases.len();
            Ok(())
        })?;

        Ok(ToolOutcome::text(format!(
            "已给 SOP `{}` 里的策略 `{key}` 添加第 {idx} 条用例。",
            t.sop_name
        )))
    }
}

fn update_def() -> ToolDef {
    ToolDef {
        name: "policy.update_test_case".into(),
        chinese_name: "修改用例".into(),
        group: "策略.用例".into(),
        description: "修改当前 SOP 里某策略的第 N 条用例的参数或预期值（都可省略，只改给的字段）。\
expect 必须符合策略 kind：blacklist / whitelist 是 pass/ask/deny，danger 是 safe/risky。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "策略 key（policy.list_policies 可查）"},
                "index": {"type": "string", "description": "用例序号，从 1 开始（policy.list_test_cases 可查）"},
                "params": {
                    "type": "object",
                    "description": "可选，新参数对象；省略则不改"
                },
                "expect": {
                    "type": "string",
                    "description": "可选，新期望判定：blacklist / whitelist 用 pass/ask/deny，danger 用 safe/risky"
                }
            },
            "required": ["key", "index"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">用例</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }} #{{ index }}</code>{% if expect %}<span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ expect }}</span>{% endif %}</div>
  {% if params %}<pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ params }}</pre>{% endif %}
</div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct UpdateCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for UpdateCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let idx = case_index(&input)?;
        let new_expect = opt_str_arg(&input, "expect");
        let new_params = input.get("params").cloned();

        let k0 = key.clone();
        t.edit(move |spec| {
            let Some(p) = spec.policies.get_mut(&k0) else {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            };
            if idx > p.cases.len() {
                return Err(vec![format!(
                    "策略 `{k0}` 只有 {} 条用例，没有第 {idx} 条",
                    p.cases.len()
                )]);
            }
            if let Some(e) = &new_expect {
                if !valid_expect(&p.kind, e) {
                    return Err(vec![format!(
                        "kind={} 的 expect 不合法：{e}（可选 {}）",
                        p.kind,
                        if p.kind == "danger" {
                            "safe / risky"
                        } else {
                            "pass / ask / deny"
                        }
                    )]);
                }
            }
            let c = &mut p.cases[idx - 1];
            if let Some(e) = new_expect {
                c.expect = e;
            }
            if let Some(v) = new_params {
                c.params = v;
            }
            Ok(())
        })?;
        Ok(ToolOutcome::text(format!(
            "已更新 SOP `{}` 里策略 `{key}` 的第 {idx} 条用例。",
            t.sop_name
        )))
    }
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "policy.delete_test_case".into(),
        chinese_name: "删除用例".into(),
        group: "策略.用例".into(),
        description: "删除当前 SOP 里某策略的第 N 条测试用例。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "策略 key（policy.list_policies 可查）"},
                "index": {"type": "string", "description": "用例序号，从 1 开始（policy.list_test_cases 可查）"}
            },
            "required": ["key", "index"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">删除用例</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }} #{{ index }}</code></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct DeleteCase(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for DeleteCase {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let idx = case_index(&input)?;

        let k0 = key.clone();
        t.edit(move |spec| {
            let Some(p) = spec.policies.get_mut(&k0) else {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            };
            if idx > p.cases.len() {
                return Err(vec![format!(
                    "策略 `{k0}` 只有 {} 条用例，没有第 {idx} 条",
                    p.cases.len()
                )]);
            }
            p.cases.remove(idx - 1);
            Ok(())
        })?;
        Ok(ToolOutcome::text(format!(
            "已删除 SOP `{}` 里策略 `{key}` 的第 {idx} 条用例。",
            t.sop_name
        )))
    }
}
