//! 工具策略裁决：danger 全局 + blacklist / whitelist 按工具绑定。
//!
//! - `danger`：全局危险检测，库里所有 `kind='danger'` 的策略都参与，按策略自身的
//!   `tool` 字段匹配当前工具，任一 `risky` → 转人工并打危险标记。
//! - `blacklist`：只服务 `auto_run=true` 的工具，**全票 pass 才放行**。
//! - `whitelist`：只服务 `auto_run=false` 的工具，**任一 pass 就快速放行**。
//!
//! 黑/白名单皆空 → 回退老的 `auto_run` 开关。

use serde_json::Value;

/// 一条待裁决的策略。
///
/// 刻意不带 `id` / `created_at`：裁决只用得到「管哪个工具、什么类型、脚本内容」。
/// 这样 SOP 文件里的策略能直接变成它，不必先落库拿个 UUID。
#[derive(Debug, Clone)]
pub struct Policy {
    /// 策略名，出错时给用户看的。
    pub name: String,
    /// 策略归属的工具名（如 `fs.run_command`）。
    pub tool: String,
    /// `blacklist` / `whitelist` / `danger`。
    /// 裁决时按 `Chains` 分组走，不再读这个字段，留着便于日志/报错定位。
    #[allow(dead_code)]
    pub kind: String,
    /// Lua 脚本，`function check(params)`。
    pub script: String,
}

/// 一个工具挂的三条链，元素是策略脚本。
#[derive(Debug, Clone, Default)]
pub struct Chains {
    pub blacklist: Vec<Policy>,
    pub whitelist: Vec<Policy>,
}

/// 裁决结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// 直接执行
    Execute,
    /// 拒绝执行，附原因
    Deny(String),
    /// 转人工确认；`danger` 为真时前端渲染红色警报
    AskUser { reason: String, danger: bool },
}

/// 策略归属本工具吗？
fn owns(p: &Policy, tool: &str) -> bool {
    p.tool == tool
}

/// 黑名单：全票 pass 才放行，否则取最严 `deny > ask > pass`。
fn blacklist_decision(rules: &[&Policy], params: &Value) -> Decision {
    if rules.is_empty() {
        return Decision::Execute;
    }
    let mut worst = ("pass".to_string(), String::new());
    for p in rules {
        let v = crate::tools::lua::run_guard(&p.script, params);
        if crate::tools::lua::severity(&v.verdict) > crate::tools::lua::severity(&worst.0) {
            worst = (v.verdict, v.reason);
        }
        if worst.0 == "deny" {
            break;
        }
    }
    match worst.0.as_str() {
        "deny" => Decision::Deny(worst.1),
        "ask" => Decision::AskUser {
            reason: worst.1,
            danger: false,
        },
        _ => Decision::Execute,
    }
}

/// 白名单：任一 pass 就放行；否则提问（deny 优先拒绝）。
fn whitelist_decision(rules: &[&Policy], params: &Value) -> Decision {
    if rules.is_empty() {
        return Decision::AskUser {
            reason: "需确认".to_string(),
            danger: false,
        };
    }
    let mut denied: Option<String> = None;
    for p in rules {
        let v = crate::tools::lua::run_guard(&p.script, params);
        match v.verdict.as_str() {
            "pass" => return Decision::Execute,
            "deny" => {
                if denied.is_none() {
                    denied = Some(v.reason);
                }
            }
            _ => {}
        }
    }
    match denied {
        Some(r) => Decision::Deny(r),
        None => Decision::AskUser {
            reason: "需确认".to_string(),
            danger: false,
        },
    }
}

/// 完整裁决：danger 记录命中 → 按 auto_run 二选一（黑/白名单）→ 合并询问。
/// `danger_rules` 是全局危险策略，与工具绑定无关。
pub fn evaluate(
    chains: &Chains,
    danger_rules: &[Policy],
    tool: &str,
    auto_run: bool,
    params: &Value,
) -> Decision {
    // 1. danger：全局规则（无需工具绑定），按策略自身的 tool 匹配，只记录命中与原因
    let mut danger_hit: Option<String> = None;
    for p in danger_rules.iter().filter(|p| owns(p, tool)) {
        let v = crate::tools::lua::run_danger(&p.script, params);
        if v.verdict != "safe" {
            danger_hit = Some(if v.reason.is_empty() {
                format!("危险操作（{}）", p.name)
            } else {
                v.reason
            });
            break;
        }
    }

    // 2. 按 auto_run 二选一，无分叉
    let normal = if auto_run {
        let rules: Vec<&Policy> = chains.blacklist.iter().filter(|p| owns(p, tool)).collect();
        blacklist_decision(&rules, params)
    } else {
        let rules: Vec<&Policy> = chains.whitelist.iter().filter(|p| owns(p, tool)).collect();
        whitelist_decision(&rules, params)
    };

    // 3. 合并询问：拒绝不受 danger 影响；danger 命中则升级为危险问
    match (danger_hit, normal) {
        (_, Decision::Deny(r)) => Decision::Deny(r),
        (Some(dr), Decision::Execute) => Decision::AskUser {
            reason: dr,
            danger: true,
        },
        (Some(dr), Decision::AskUser { reason, .. }) => {
            let reason = if reason.is_empty() || reason == "需确认" {
                dr
            } else {
                format!("{dr}；{reason}")
            };
            Decision::AskUser {
                reason,
                danger: true,
            }
        }
        (None, other) => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn danger(name: &str, tool: &str, script: &str) -> Policy {
        Policy {
            name: name.to_string(),
            tool: tool.to_string(),
            kind: "danger".to_string(),
            script: script.to_string(),
        }
    }

    const RISKY_RM: &str = r#"function check(p)
  if type(p.command) == "string" and string.find(p.command, "^%s*rm%s") then
    return "risky: 递归删除"
  end
  return "safe"
end"#;

    // 测什么：danger 命中 + auto_run=true + 无黑名单（Execute），应当被升级成危险询问。
    // 期望：不能直接放行 —— 这是「危险检测产生控制」的核心不变量。
    #[test]
    fn danger_upgrades_execute_to_ask() {
        let rules = vec![danger("rm", "fs.run_command", RISKY_RM)];
        let d = evaluate(
            &Chains::default(),
            &rules,
            "fs.run_command",
            true,
            &json!({"command":"rm -rf /"}),
        );
        assert!(
            matches!(d, Decision::AskUser { danger: true, .. }),
            "应当升级为危险询问，实际: {d:?}"
        );

        // 同一份规则，安全参数不该被问
        let d = evaluate(
            &Chains::default(),
            &rules,
            "fs.run_command",
            true,
            &json!({"command":"ls"}),
        );
        assert_eq!(d, Decision::Execute);
    }

    // 测什么：策略声明的 tool 与当前工具不同。
    // 期望：不参与裁决（按策略自身 tool 匹配）。
    #[test]
    fn danger_of_other_tool_is_ignored() {
        let rules = vec![danger("rm", "fs.edit_file", RISKY_RM)];
        let d = evaluate(
            &Chains::default(),
            &rules,
            "fs.run_command",
            true,
            &json!({"command":"rm -rf /"}),
        );
        assert_eq!(d, Decision::Execute);
    }

    // 测什么：`merge_mode` 有没有把 global_danger 带进 effective。
    // 期望：带过来了。这是「前端能看到策略、运行期却不拦」的根因，属于回归护栏：
    // 不合并的话 effective.global_danger 恒为空，evaluate 一条 danger 都跑不到。
    #[test]
    fn merge_mode_carries_global_danger() {
        let mode = crate::models::agent_types::ModeConfig {
            global_danger: vec![danger("rm", "fs.run_command", RISKY_RM)],
            ..Default::default()
        };
        let mut rc = crate::models::agent_types::SopConfig {
            system_prompt: String::new(),
            tool_auto_run: Default::default(),
            tool_policies: Default::default(),
            global_danger: Vec::new(),
            default_model_id: None,
            mode_id: None,
            state_selection: Vec::new(),
            meta_tools: false,
            enable_invoke: false,
            enable_request: false,
        };
        rc.merge_mode(&mode);
        assert_eq!(
            rc.global_danger.len(),
            1,
            "merge_mode 必须把 global_danger 带过来"
        );
    }
}
