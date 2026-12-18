//! 策略增删改查 4 个工具。
//!
//! 全部读写**当前会话绑定的 SOP** 的 `policies` 表。身份是 key（名字），
//! 与 `modes.*.policies` 的引用一致 —— 改名会连带改所有引用它的模式。

use super::{opt_str_arg, str_arg, PolicyCtx};
use crate::sop::spec::PolicyDef;
use crate::tools::sopctx::{check_policy_key, kind_ok, valid_expect, SopTarget};
use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolTpl};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

/// 定位到本次要写的 SOP。所有工具的第一步都是它。
async fn target(ctx: &PolicyCtx, tctx: &ToolContext) -> Result<SopTarget, String> {
    SopTarget::resolve(&ctx.sops, &ctx.sea_db, &tctx.session_id).await
}

fn list_def() -> ToolDef {
    ToolDef {
        name: "policy.list_policies".into(),
        chinese_name: "列出策略".into(),
        group: "策略.管理".into(),
        description: "列出当前会话所绑定 SOP 里定义的全部策略（key、归属工具 tool、kind、脚本、\
用例条数），以及每个模式引用了哪些策略。key 就是 `modes` 引用它时写的名字，\
删改都按它定位。"
            .into(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">范围</span><span>当前 SOP 的全部策略</span></div>"#
                    .into(),
            ),
            ..Default::default()
        },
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
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, _input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let sop = self
            .0
            .sops
            .get(&t.sop_name)
            .ok_or_else(|| format!("SOP `{}` 不在已加载列表里", t.sop_name))?;
        let spec = &sop.spec;

        if spec.policies.is_empty() {
            return Ok(ToolOutcome::text(format!(
                "SOP `{}` 里还没有任何策略。",
                t.sop_name
            )));
        }

        let mut out = format!("SOP `{}` 的策略：\n", t.sop_name);
        for (key, p) in &spec.policies {
            // 谁在用：不列出来，模型很容易写出「定义了但谁都没挂」的策略。
            let mut used_by: Vec<String> = Vec::new();
            for (id, m) in &spec.modes {
                for (mtool, names) in &m.policies {
                    if names.iter().any(|n| n == key) {
                        used_by.push(format!("{mtool}（模式 {} / {id}）", m.name));
                    }
                }
            }
            let usage = if used_by.is_empty() {
                "⚠️ 未被任何模式引用，永不生效".to_string()
            } else {
                used_by.join("、")
            };
            out.push_str(&format!(
                "- key={} tool={} kind={} name={} 用例{}条\n  引用：{}\n```lua\n{}\n```\n",
                key,
                p.tool,
                p.kind,
                p.name,
                p.cases.len(),
                usage,
                p.script
            ));
        }
        Ok(ToolOutcome::text(out))
    }
}

fn create_def() -> ToolDef {
    ToolDef {
        name: "policy.create_policy".into(),
        chinese_name: "新建策略".into(),
        group: "策略.管理".into(),
        description: "在当前会话所绑定 SOP 里新建一条工具策略（写进 sop.yaml 的 policies 表，立即落盘）。\
脚本是一段 Lua，必须定义 function check(params)：params 就是该工具调用时的参数 table，\
例如 fs.run_command 的 params.command。脚本只能读 params，没有 io/os/print，\
必须 return 一个字符串：danger 返回 \"safe\"/\"risky\"，blacklist / whitelist 返回 \"pass\"/\"ask\"/\"deny\"，\
可带原因如 \"deny: 禁止删除\"。出错或返回值不认识按不通过处理。\
注意：新建后默认不挂在任何模式上，要生效还需用 policy.bind_policy 挂到某个模式。\
建完建议用 policy.add_test_case + policy.test_policy 验证。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {
                    "type": "string",
                    "description": "策略的 key，在本 SOP 内唯一，如 no_rm_rf。modes 引用它时写的就是这个名字"
                },
                "tool": {
                    "type": "string",
                    "description": "策略生效的工具名，必须是已注册工具，如 fs.run_command、fs.read_file"
                },
                "kind": {
                    "type": "string",
                    "enum": ["danger", "blacklist", "whitelist"],
                    "description": "danger=危险检测，返回 safe/risky；blacklist=自动工具放行判定（全票 pass 才放行），返回 pass/ask/deny；whitelist=需审批工具的快速放行（任一 pass 就放行），返回 pass/ask/deny"
                },
                "name": {"type": "string", "description": "策略的中文显示名（可省略，默认同 key）"},
                "script": {
                    "type": "string",
                    "description": "Lua 脚本源码，必须定义 function check(params) 并 return 判定字符串"
                }
            },
            "required": ["key", "kind", "tool", "script"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">工具</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ tool }}</code><span style="font-size:.7rem;color:var(--ds-accent);margin-left:auto">{{ kind }}</span></div>
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">key</span><span>{{ key }}</span></div>
  {% if script %}<pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>{% endif %}
</div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct CreatePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for CreatePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(create_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<crate::tools::ToolOutcome, String> {
        self.create(input, ctx)
            .await
            .map(crate::tools::ToolOutcome::text)
    }
}

impl CreatePolicy {
    async fn create(&self, input: Value, ctx: &ToolContext) -> Result<String, String> {
        let t = target(&self.0, ctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let tool = str_arg(&input, "tool").trim().to_string();
        if tool.is_empty() {
            return Err("必须指定 tool（策略归属的工具名，如 fs.run_command）".into());
        }
        if !tool.contains('.') {
            return Err(format!("`{tool}` 不是内部名，应形如 fs.run_command"));
        }
        let kind = str_arg(&input, "kind").trim().to_string();
        if !kind_ok(&kind) {
            return Err("kind 只能是 danger / blacklist / whitelist".into());
        }
        let script = str_arg(&input, "script");
        if script.trim().is_empty() {
            return Err("缺少 script".into());
        }
        let name = opt_str_arg(&input, "name").unwrap_or_else(|| key.clone());

        let mk = key.clone();
        t.edit(move |spec| {
            if spec.policies.contains_key(&mk) {
                return Err(vec![format!(
                    "策略 `{mk}` 已存在，改用 policy.update_policy"
                )]);
            }
            spec.policies.insert(
                mk.clone(),
                PolicyDef {
                    kind,
                    tool,
                    name,
                    script,
                    cases: Vec::new(),
                },
            );
            Ok(())
        })?;

        Ok(format!(
            "已在 SOP `{}` 里创建策略 `{key}`。它还没挂到任何模式上，\
             要真正生效请用 policy.bind_policy 挂到某个模式。",
            t.sop_name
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
                "key": {"type": "string", "description": "要改的策略 key（policy.list_policies 可查）"},
                "new_key": {"type": "string", "description": "可选，改名后的新 key（所有模式里的引用会自动跟着改）"},
                "script": {"type": "string", "description": "可选，新的 Lua 完整脚本（整段替换）"},
                "name": {"type": "string", "description": "可选，新的中文显示名"},
                "kind": {
                    "type": "string",
                    "enum": ["danger", "blacklist", "whitelist"],
                    "description": "可选，改策略类型；脚本返回值语义需同步调整"
                },
                "tool": {"type": "string", "description": "可选，改归属的工具名"}
            },
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;flex-direction:column;gap:6px;font-size:.8rem">
  <div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">策略</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code>{% if new_key %}<span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">→ {{ new_key }}</span>{% endif %}</div>
  {% if name %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">改名</span><span>{{ name }}</span></div>{% endif %}
  {% if tool %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">归属</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ tool }}</code></div>{% endif %}
  {% if kind %}<div style="display:flex;align-items:center;gap:8px"><span style="color:var(--ds-text-dim)">类型</span><span style="font-size:.7rem;color:var(--ds-accent)">{{ kind }}</span></div>{% endif %}
  <pre style="margin:0;padding:8px 10px;background:var(--ds-surface-2);border:1px solid var(--ds-border);border-radius:var(--ds-r-sm);font-family:var(--ds-font-mono);font-size:.75rem;line-height:1.5;max-height:160px;overflow:auto;white-space:pre-wrap;word-break:break-all">{{ script }}</pre>
</div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct UpdatePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for UpdatePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(update_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<crate::tools::ToolOutcome, String> {
        let t = target(&self.0, ctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let new_key = opt_str_arg(&input, "new_key").map(|s| s.trim().to_string());
        if let Some(k) = &new_key {
            check_policy_key(k)?;
        }
        let script = opt_str_arg(&input, "script");
        let name = opt_str_arg(&input, "name");
        let kind = opt_str_arg(&input, "kind");
        if let Some(k) = &kind {
            if !kind_ok(k) {
                return Err("kind 只能是 danger / blacklist / whitelist".into());
            }
        }
        let tool = opt_str_arg(&input, "tool");
        if script.is_none()
            && name.is_none()
            && kind.is_none()
            && new_key.is_none()
            && tool.is_none()
        {
            return Err("没有要改的字段（可传 new_key / name / kind / tool / script）".into());
        }

        let k0 = key.clone();
        let nk = new_key.clone();
        t.edit(move |spec| {
            let Some(mut def) = spec.policies.shift_remove(&k0) else {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            };

            // 改 kind 后旧用例的 expect 可能整批失效 —— 在这里拦住。
            if let Some(nk) = &kind {
                if *nk != def.kind {
                    for (i, c) in def.cases.iter().enumerate() {
                        if !valid_expect(nk, &c.expect) {
                            return Err(vec![format!(
                                "改成 kind={nk} 后，第 {} 条用例的 expect `{}` 不再合法，请先改掉它",
                                i + 1,
                                c.expect
                            )]);
                        }
                    }
                    def.kind = nk.clone();
                }
            }
            if let Some(s) = &script {
                if s.trim().is_empty() {
                    return Err(vec!["script 不能为空".to_string()]);
                }
                def.script = s.clone();
            }
            if let Some(n) = &name {
                def.name = n.clone();
            }
            if let Some(tl) = &tool {
                if !tl.contains('.') {
                    return Err(vec![format!("`{tl}` 不是内部名，应形如 fs.run_command")]);
                }
                // 归属工具改了，旧工具下的挂载就成了死引用，一并摘掉。
                let old_tool = def.tool.clone();
                if old_tool != *tl {
                    for m in spec.modes.values_mut() {
                        if let Some(list) = m.policies.get_mut(&old_tool) {
                            list.retain(|n| n != &k0);
                            if list.is_empty() {
                                m.policies.shift_remove(&old_tool);
                            }
                        }
                    }
                }
                def.tool = tl.clone();
            }

            let final_key = nk.clone().unwrap_or_else(|| k0.clone());
            if final_key != k0 {
                if spec.policies.contains_key(&final_key) {
                    return Err(vec![format!("策略 `{final_key}` 已存在")]);
                }
                // 改名要连带改所有模式引用，否则会留下指向不存在 key 的死引用。
                for m in spec.modes.values_mut() {
                    for names in m.policies.values_mut() {
                        for n in names.iter_mut() {
                            if *n == k0 {
                                *n = final_key.clone();
                            }
                        }
                    }
                }
            }
            spec.policies.insert(final_key, def);
            Ok(())
        })?;

        let shown = new_key.unwrap_or(key);
        Ok(crate::tools::ToolOutcome::text(format!(
            "已更新 SOP `{}` 里的策略 `{shown}`，立即生效。",
            t.sop_name
        )))
    }
}

// ── 挂载 / 卸载：让策略真正生效的那一步 ─────────────────────────────────
//
// 单独两个工具，而不是让 create 顺手挂上：挂到哪个模式是用户的决定，
// default_mode 可能没设、也可能有多个模式，模型不该替用户猜。

fn bind_def() -> ToolDef {
    ToolDef {
        name: "policy.bind_policy".into(),
        chinese_name: "挂载策略".into(),
        group: "策略.管理".into(),
        description: "把一条策略挂到某个模式的某个工具下（写进该模式的 `modes.*.policies`），\
这是策略真正生效的必要一步。策略自身的 tool 必须与挂载的工具一致，否则永远不会命中。\
danger 类型不需要挂载，定义即生效。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "策略 key（policy.list_policies 可查）"},
                "mode_id": {"type": "string", "description": "可选，模式 id；省略则挂到本 SOP 的 default_mode"},
                "tool": {"type": "string", "description": "可选，挂到哪个工具下；省略则用策略自己的 tool"}
            },
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">挂载</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code>{% if mode_id %}<span style="font-size:.7rem;color:var(--ds-text-soft);margin-left:auto">{{ mode_id }}</span>{% endif %}</div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct BindPolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for BindPolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(bind_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let mode_arg = opt_str_arg(&input, "mode_id");
        let tool_arg = opt_str_arg(&input, "tool");
        let mut bound = String::new();

        let (k0, bound_ref) = (key.clone(), &mut bound);
        t.edit(move |spec| {
            let Some(def) = spec.policies.get(&k0) else {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            };
            if def.kind == "danger" {
                return Err(vec![format!(
                    "`{k0}` 是 danger 策略，定义即生效，不需要挂到模式上"
                )]);
            }
            let tool = tool_arg.clone().unwrap_or_else(|| def.tool.clone());
            if tool != def.tool {
                return Err(vec![format!(
                    "策略 `{k0}` 归属工具是 `{}`，不能挂到 `{tool}` 下（裁决按策略自身的 tool 匹配）",
                    def.tool
                )]);
            }
            let mode_id = match &mode_arg {
                Some(raw) => uuid::Uuid::parse_str(raw.trim())
                    .map_err(|_| vec![format!("mode_id 不是合法 uuid: {raw}")])?,
                None => spec.default_mode.ok_or_else(|| {
                    vec!["本 SOP 没有 default_mode，请显式传 mode_id".to_string()]
                })?,
            };
            let Some(mode) = spec.modes.get_mut(&mode_id) else {
                return Err(vec![format!("模式 {mode_id} 不存在")]);
            };
            let list = mode.policies.entry(tool).or_default();
            if !list.contains(&k0) {
                list.push(k0.clone());
            }
            *bound_ref = format!("{}（{mode_id}）", mode.name);
            Ok(())
        })?;

        Ok(ToolOutcome::text(format!(
            "已把策略 `{key}` 挂到 SOP `{}` 的模式 {bound}，立即生效。",
            t.sop_name
        )))
    }
}

fn unbind_def() -> ToolDef {
    ToolDef {
        name: "policy.unbind_policy".into(),
        chinese_name: "卸载策略".into(),
        group: "策略.管理".into(),
        description: "把策略从**所有**模式的引用里摘掉（定义保留）。用于临时停用一条策略。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"key": {"type": "string", "description": "策略 key"}},
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">卸载</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct UnbindPolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for UnbindPolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(unbind_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(&self, input: Value, tctx: &ToolContext) -> Result<ToolOutcome, String> {
        let t = target(&self.0, tctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;
        let mut removed = 0usize;
        let (k0, rm) = (key.clone(), &mut removed);
        t.edit(move |spec| {
            if !spec.policies.contains_key(&k0) {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            }
            for m in spec.modes.values_mut() {
                for names in m.policies.values_mut() {
                    let before = names.len();
                    names.retain(|x| x != &k0);
                    *rm += before - names.len();
                }
                m.policies.retain(|_, names| !names.is_empty());
            }
            Ok(())
        })?;
        Ok(ToolOutcome::text(if removed == 0 {
            format!("策略 `{key}` 本来就没挂在任何模式上。")
        } else {
            format!(
                "已把策略 `{key}` 从 {removed} 处模式引用里摘掉（定义仍保留在 SOP `{}`）。",
                t.sop_name
            )
        }))
    }
}

fn delete_def() -> ToolDef {
    ToolDef {
        name: "policy.delete_policy".into(),
        chinese_name: "删除策略".into(),
        group: "策略.管理".into(),
        description: "按 key 删除当前 SOP 里的一条策略，连同它的全部用例。\
所有模式里对它的引用会一并摘掉（不留死引用）。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {"key": {"type": "string", "description": "要删除的策略 key（policy.list_policies 可查）"}},
            "required": ["key"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">删除</span><code style="font-family:var(--ds-font-mono);font-size:.75rem;background:var(--ds-overlay-soft);padding:1px 6px;border-radius:var(--ds-r-sm)">{{ key }}</code></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct DeletePolicy(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for DeletePolicy {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(delete_def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("策略工具要靠会话上下文确定改哪份 SOP，没有会话信息无法执行。".into())
    }

    async fn execute_rich(
        &self,
        input: Value,
        ctx: &ToolContext,
    ) -> Result<crate::tools::ToolOutcome, String> {
        let t = target(&self.0, ctx).await?;
        let key = str_arg(&input, "key").trim().to_string();
        check_policy_key(&key)?;

        let k0 = key.clone();
        t.edit(move |spec| {
            if spec.policies.shift_remove(&k0).is_none() {
                return Err(vec![format!("策略 `{k0}` 不存在")]);
            }
            // 引用一并摘掉，否则加载期校验会判这份 SOP 非法。
            for m in spec.modes.values_mut() {
                for names in m.policies.values_mut() {
                    names.retain(|n| n != &k0);
                }
                m.policies.retain(|_, names| !names.is_empty());
            }
            Ok(())
        })?;

        Ok(crate::tools::ToolOutcome::text(format!(
            "已从 SOP `{}` 删除策略 `{key}`，模式里的引用也一并摘掉了。",
            t.sop_name
        )))
    }
}
