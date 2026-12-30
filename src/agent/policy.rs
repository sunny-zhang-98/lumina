//! 工具策略裁决：danger 全局 + blacklist / whitelist 按工具绑定。
//!
//! # 职责
//!
//! 黑白名单只管「放行 / 问人」，**不产生拒绝**：guard 的 `deny` 一律翻成
//! 「转人工询问」。拒绝有两个来源：danger 的 `deny`，以及场景资源规则的
//! `mode: deny`。前者优先于一切。
//!
//! - `danger`：全局危险检测，库里所有 `kind='danger'` 的策略都参与，按策略自身的
//!   `tool` 字段匹配当前工具，多条取最严：`deny > risky > safe`。
//! - `blacklist`：只服务 `auto_run=true` 的工具，**全票 pass 才放行**，任一 deny 询问。
//! - `whitelist`：只服务 `auto_run=false` 的工具，**任一 pass 就快速放行**，否则询问。
//! - `resource`（资源规则）：场景内联，按工具声明的资源字段抽值 → glob 匹配 → 四档
//!   `deny > risky > ask > allow`，与上一层的结论取最严。
//!
//! 黑/白名单皆空 → 回退老的 `auto_run` 开关。

use serde_json::Value;

use crate::sop::spec::{ResourceAccess, ResourceDecl, ResourceMode, ResourceRule};

/// 一次工具调用里抽出来的一条资源命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceHit {
    pub kind: String,
    pub value: String,
    pub access: ResourceAccess,
}

/// 从 `params` 里按 `decls` 抽出资源命中。
///
/// - `param` 支持 `a.b` 嵌套（逐层取对象字段）；
/// - 值不是字符串（或不存在）就跳过，不报错 —— 参数校验是另一层的事。
pub fn extract_resources(decls: &[ResourceDecl], params: &Value) -> Vec<ResourceHit> {
    let mut out = Vec::new();
    for d in decls {
        let mut cur = params;
        for seg in d.param.split('.') {
            match cur.get(seg) {
                Some(v) => cur = v,
                None => {
                    cur = &Value::Null;
                    break;
                }
            }
        }
        if let Some(s) = cur.as_str() {
            if !s.is_empty() {
                out.push(ResourceHit {
                    kind: d.kind.clone(),
                    value: s.to_string(),
                    access: d.access,
                });
            }
        }
    }
    out
}

/// 一条资源规则是否命中某个 hit。
///
/// `access` 为空 = 该种类的全部操作；否则要求 hit.access 在列表里。
/// `match_` 用 glob（`*` 不跨 `/`，`**` 跨目录），任意一条命中即算。
fn rule_matches(rule: &ResourceRule, hit: &ResourceHit) -> bool {
    if !rule.access.is_empty() && !rule.access.contains(&hit.access) {
        return false;
    }
    rule.match_
        .iter()
        .any(|pat| glob_match(pat, &hit.value))
}

/// 极简 glob：`**` 跨目录、`*` 不跨 `/`、`?` 单字符、`[...]` 字符类。
///
/// 手写是为了零依赖（`globset` 没在 Cargo.toml 里）。行为与常见 glob 一致：
/// `doc/**` 匹配 `doc/a.md` 与 `doc/x/y.md`，`doc/*.md` 不匹配 `doc/x/y.md`。
fn glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    // 记忆化：dp[i][j] = pat[i..] 是否匹配 text[j..]
    let mut memo = vec![vec![None::<bool>; t.len() + 1]; p.len() + 1];
    fn go(
        i: usize,
        j: usize,
        p: &[char],
        t: &[char],
        memo: &mut Vec<Vec<Option<bool>>>,
    ) -> bool {
        if let Some(v) = memo[i][j] {
            return v;
        }
        let res = if i == p.len() {
            j == t.len()
        } else if p[i] == '*' && i + 1 < p.len() && p[i + 1] == '*' {
            // `**`：可以跨 `/`，匹配任意字符序列（含空）
            // 跳过 `**` 本身，或吃掉一个字符继续（但 `/**` 的边界语义见下）
            let mut ok = go(i + 2, j, p, t, memo);
            if !ok && j < t.len() {
                ok = go(i, j + 1, p, t, memo);
            }
            ok
        } else if p[i] == '*' {
            // `*`：不跨 `/`
            let mut ok = go(i + 1, j, p, t, memo);
            if !ok && j < t.len() && t[j] != '/' {
                ok = go(i, j + 1, p, t, memo);
            }
            ok
        } else if p[i] == '?' {
            j < t.len() && t[j] != '/' && go(i + 1, j + 1, p, t, memo)
        } else if p[i] == '[' {
            // 字符类：[abc] / [!abc]
            let negate = i + 1 < p.len() && (p[i + 1] == '!' || p[i + 1] == '^');
            let start = i + 1 + usize::from(negate);
            let mut k = start;
            let mut matched = false;
            let mut hit_end = false;
            while k < p.len() && p[k] != ']' {
                // 支持 a-z 区间
                if k + 2 < p.len() && p[k + 1] == '-' && p[k + 2] != ']' {
                    let (lo, hi) = (p[k], p[k + 2]);
                    if j < t.len() && t[j] >= lo && t[j] <= hi {
                        matched = true;
                    }
                    k += 3;
                } else {
                    if j < t.len() && t[j] == p[k] {
                        matched = true;
                    }
                    k += 1;
                }
            }
            if k < p.len() && p[k] == ']' {
                hit_end = true;
            }
            if !hit_end {
                // 没闭合：当成普通字符 `[`
                j < t.len() && t[j] == '[' && go(i + 1, j + 1, p, t, memo)
            } else {
                (matched != negate && j < t.len()) && go(k + 1, j + 1, p, t, memo)
            }
        } else {
            j < t.len() && t[j] == p[i] && go(i + 1, j + 1, p, t, memo)
        };
        memo[i][j] = Some(res);
        res
    }
    go(0, 0, &p, &t, &mut memo)
}

/// 对每条 hit 跑一遍资源规则，取最严的 mode。
///
/// 返回 `None` = 没有规则命中（等价 allow）。
pub fn resource_decision(
    rules: &[ResourceRule],
    hits: &[ResourceHit],
) -> Option<(ResourceMode, String)> {
    let mut best: Option<(ResourceMode, String)> = None;
    for hit in hits {
        for rule in rules {
            if !rule_matches(rule, hit) {
                continue;
            }
            let better = best
                .as_ref()
                .is_none_or(|(m, _)| rule.mode.severity() > m.severity());
            if better {
                best = Some((rule.mode, rule.reason.clone()));
            }
        }
    }
    best
}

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
    /// 拒绝执行，附原因。来源：danger 的 `deny` 或资源规则的 `mode: deny`。
    Deny(String),
    /// 转人工确认；`danger` 为真时前端渲染红色警报
    AskUser { reason: String, danger: bool },
}

/// 策略归属本工具吗？
fn owns(p: &Policy, tool: &str) -> bool {
    p.tool == tool
}

/// 没有给出原因时的兜底文案。
const ASK_DEFAULT: &str = "需确认";

/// 黑名单（`auto_run=true` 的工具）：**全票 pass 才放行**，任一 deny 就转人工。
///
/// 取第一个 deny 的原因 —— 后面的规则无论说什么，结论都已经是「问人」了。
fn blacklist_decision(rules: &[&Policy], params: &Value) -> Decision {
    if rules.is_empty() {
        return Decision::Execute;
    }
    for p in rules {
        let v = crate::tools::lua::run_guard(&p.script, params);
        if v.verdict != "pass" {
            return Decision::AskUser {
                reason: if v.reason.is_empty() {
                    ASK_DEFAULT.to_string()
                } else {
                    v.reason
                },
                danger: false,
            };
        }
    }
    Decision::Execute
}

/// 白名单（`auto_run=false` 的工具）：任一 pass 就放行；否则转人工。
///
/// 全都不 pass 时，用第一个 deny 的原因 —— 同样只是给人看的说明。
fn whitelist_decision(rules: &[&Policy], params: &Value) -> Decision {
    if rules.is_empty() {
        return Decision::AskUser {
            reason: ASK_DEFAULT.to_string(),
            danger: false,
        };
    }
    let mut reason: Option<String> = None;
    for p in rules {
        let v = crate::tools::lua::run_guard(&p.script, params);
        if v.verdict == "pass" {
            return Decision::Execute;
        }
        if reason.is_none() {
            reason = Some(v.reason);
        }
    }
    Decision::AskUser {
        reason: reason
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| ASK_DEFAULT.to_string()),
        danger: false,
    }
}

/// 把资源规则的结论与黑白名单的结论取最严合并。
///
/// 优先级：`Deny > AskUser(danger) > AskUser(普通) > Execute`。
fn merge_resource(normal: Decision, res: Option<Decision>) -> Decision {
    let Some(res) = res else { return normal };
    fn rank(d: &Decision) -> u8 {
        match d {
            Decision::Execute => 0,
            Decision::AskUser { danger: false, .. } => 1,
            Decision::AskUser { danger: true, .. } => 2,
            Decision::Deny(_) => 3,
        }
    }
    if rank(&res) > rank(&normal) {
        res
    } else {
        normal
    }
}

/// 完整裁决：danger 取最严 → 按 auto_run 二选一（黑/白名单）→ 资源规则 → 合并。
/// `danger_rules` 是全局危险策略，与工具绑定无关。
pub fn evaluate(
    chains: &Chains,
    danger_rules: &[Policy],
    tool: &str,
    auto_run: bool,
    params: &Value,
) -> Decision {
    evaluate_with_resources(chains, danger_rules, tool, auto_run, params, &[], &[])
}

/// 同 `evaluate`，额外带上场景资源规则与工具资源声明。
pub fn evaluate_with_resources(
    chains: &Chains,
    danger_rules: &[Policy],
    tool: &str,
    auto_run: bool,
    params: &Value,
    resources: &[ResourceRule],
    decls: &[ResourceDecl],
) -> Decision {
    // 1. danger：全局规则（无需工具绑定），按策略自身的 tool 匹配，多条取最严
    //    `deny > risky > safe`。空原因用策略名兜底，让用户知道是哪条规则拦的。
    let mut danger: Option<(u8, String, String)> = None; // (severity, verdict, reason)
    for p in danger_rules.iter().filter(|p| owns(p, tool)) {
        let v = crate::tools::lua::run_danger(&p.script, params);
        let sev = crate::tools::lua::severity(&v.verdict);
        if sev == 0 {
            continue; // safe：不构成命中
        }
        if danger.as_ref().is_some_and(|(s, _, _)| *s >= sev) {
            continue;
        }
        let reason = if v.reason.is_empty() {
            format!("危险操作（{}）", p.name)
        } else {
            v.reason
        };
        danger = Some((sev, v.verdict, reason));
        if sev >= 2 {
            break; // 已经是最严的 deny，后面不必再看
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

    // 2.5 资源规则：抽出命中 → 匹配 → 取最严，折成一个 Decision。
    let res = match resource_decision(resources, &extract_resources(decls, params)) {
        None | Some((ResourceMode::Allow, _)) => None,
        Some((ResourceMode::Ask, r)) => Some(Decision::AskUser {
            reason: if r.is_empty() { ASK_DEFAULT.to_string() } else { r },
            danger: false,
        }),
        Some((ResourceMode::Risky, r)) => Some(Decision::AskUser {
            reason: if r.is_empty() { "资源规则命中风险".to_string() } else { r },
            danger: true,
        }),
        Some((ResourceMode::Deny, r)) => Some(Decision::Deny(r)),
    };

    // 3. 合并：danger deny 压过一切；danger risky 升级 / 合并为危险询问；
    //    safe 则走黑白名单的结论；资源规则再取最严。
    let normal = merge_resource(normal, res);

    match danger {
        Some((_, verdict, reason)) if verdict == "deny" => Decision::Deny(reason),
        Some((_, _, dr)) => match normal {
            Decision::Execute => Decision::AskUser {
                reason: dr,
                danger: true,
            },
            Decision::AskUser { reason, .. } => {
                let reason = if reason.is_empty() || reason == ASK_DEFAULT {
                    dr
                } else {
                    format!("{dr}；{reason}")
                };
                Decision::AskUser {
                    reason,
                    danger: true,
                }
            }
            // 黑白名单不产生拒绝，这一支走不到；真走到了也以 danger 为准
            Decision::Deny(r) => Decision::Deny(r),
        },
        None => normal,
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

    // ── 黑白名单：只产 Execute / AskUser，不产 Deny ──────────────────────

    const PASS: &str = r#"function check(p) return "pass" end"#;
    const DENY: &str = r#"function check(p) return "deny: 不在白名单" end"#;

    fn guard(name: &str, tool: &str, script: &str) -> Policy {
        Policy {
            name: name.to_string(),
            tool: tool.to_string(),
            kind: "blacklist".to_string(),
            script: script.to_string(),
        }
    }

    fn chains(blacklist: Vec<Policy>, whitelist: Vec<Policy>) -> Chains {
        Chains {
            blacklist,
            whitelist,
        }
    }

    /// 黑名单：全票 pass 才放行（空的也放行，等于「没有额外限制」）。
    #[test]
    fn blacklist_all_pass_executes() {
        let c = chains(vec![guard("a", "fs.write_file", PASS)], vec![]);
        assert_eq!(
            evaluate(&c, &[], "fs.write_file", true, &json!({})),
            Decision::Execute
        );
        let empty = Chains::default();
        assert_eq!(
            evaluate(&empty, &[], "fs.write_file", true, &json!({})),
            Decision::Execute
        );
    }

    /// 黑名单：任一 deny → 转人工（**不是拒绝**），取第一个 deny 的原因。
    #[test]
    fn blacklist_any_deny_asks_with_first_reason() {
        let c = chains(
            vec![
                guard("a", "fs.write_file", DENY),
                guard("b", "fs.write_file", r#"function check(p) return "deny: 第二条" end"#),
            ],
            vec![],
        );
        assert_eq!(
            evaluate(&c, &[], "fs.write_file", true, &json!({})),
            Decision::AskUser {
                reason: "不在白名单".to_string(),
                danger: false
            }
        );
    }

    /// 白名单：任一 pass 就放行，其余规则（哪怕 deny）不干扰。
    #[test]
    fn whitelist_any_pass_executes() {
        let c = chains(
            vec![],
            vec![
                guard("a", "fs.write_file", DENY),
                guard("b", "fs.write_file", PASS),
            ],
        );
        assert_eq!(
            evaluate(&c, &[], "fs.write_file", false, &json!({})),
            Decision::Execute
        );
    }

    /// 白名单：全 deny → 询问（取第一个 deny 的原因）；无规则 → 询问「需确认」。
    #[test]
    fn whitelist_all_deny_or_empty_asks() {
        let c = chains(
            vec![],
            vec![
                guard("a", "fs.write_file", DENY),
                guard("b", "fs.write_file", r#"function check(p) return "deny: 第二条" end"#),
            ],
        );
        assert_eq!(
            evaluate(&c, &[], "fs.write_file", false, &json!({})),
            Decision::AskUser {
                reason: "不在白名单".to_string(),
                danger: false
            }
        );

        let c = chains(vec![], vec![]);
        assert_eq!(
            evaluate(&c, &[], "fs.write_file", false, &json!({})),
            Decision::AskUser {
                reason: "需确认".to_string(),
                danger: false
            }
        );
    }

    // ── danger：唯一的拒绝来源 ────────────────────────────────────────────

    const DENY_DELETE: &str = r#"function check(p) return "deny: 不许删库" end"#;

    /// danger deny **压过 whitelist 的 pass** —— 拒绝只来自 danger，且优先于一切。
    #[test]
    fn danger_deny_overrides_whitelist_pass() {
        let c = chains(vec![], vec![guard("a", "fs.write_file", PASS)]);
        let rules = vec![danger("no-delete", "fs.write_file", DENY_DELETE)];
        assert_eq!(
            evaluate(&c, &rules, "fs.write_file", false, &json!({})),
            Decision::Deny("不许删库".to_string())
        );
    }

    /// danger 多条取最严：deny 压 risky，参数顺序无关。
    #[test]
    fn danger_multiple_rules_take_the_severest() {
        let risky = danger("rm", "fs.run_command", RISKY_RM);
        let deny = danger("no-delete", "fs.run_command", DENY_DELETE);
        let params = json!({"command": "rm -rf /"});

        for rules in [vec![risky.clone(), deny.clone()], vec![deny.clone(), risky.clone()]] {
            assert!(
                matches!(
                    evaluate(&Chains::default(), &rules, "fs.run_command", true, &params),
                    Decision::Deny(_)
                ),
                "deny 应当压过 risky"
            );
        }
    }

    /// danger risky 与黑名单的询问合并成一条危险询问（原因相加、标 danger）。
    #[test]
    fn danger_risky_merges_with_guard_ask() {
        let c = chains(vec![guard("a", "fs.run_command", DENY)], vec![]);
        let rules = vec![danger("rm", "fs.run_command", RISKY_RM)];
        let d = evaluate(
            &c,
            &rules,
            "fs.run_command",
            true,
            &json!({"command": "rm -rf /"}),
        );
        match d {
            Decision::AskUser { reason, danger } => {
                assert!(danger, "必须标成危险询问");
                assert!(reason.contains("递归删除"), "要带 danger 的原因: {reason}");
                assert!(reason.contains("不在白名单"), "要带 guard 的原因: {reason}");
            }
            other => panic!("应当合并为危险询问，实际: {other:?}"),
        }
    }

    /// guard 返回 `ask`（老脚本）→ 归 deny → 询问，不会更宽松。
    #[test]
    fn legacy_guard_ask_degrades_to_question() {
        let c = chains(
            vec![guard("a", "fs.write_file", r#"function check(p) return "ask" end"#)],
            vec![],
        );
        assert!(matches!(
            evaluate(&c, &[], "fs.write_file", true, &json!({})),
            Decision::AskUser { danger: false, .. }
        ));
    }

    // ── 资源规则 ──────────────────────────────────────────────────────────

    use crate::sop::spec::{ResourceAccess, ResourceDecl, ResourceMode, ResourceRule};

    fn decl(param: &str, access: ResourceAccess) -> ResourceDecl {
        ResourceDecl {
            param: param.to_string(),
            kind: "path".to_string(),
            access,
        }
    }

    fn rule(matches: &[&str], access: &[ResourceAccess], mode: ResourceMode) -> ResourceRule {
        ResourceRule {
            match_: matches.iter().map(|s| s.to_string()).collect(),
            access: access.to_vec(),
            mode,
            reason: String::new(),
        }
    }

    #[test]
    fn glob_semantics() {
        assert!(glob_match("doc/**", "doc/a.md"));
        assert!(glob_match("doc/**", "doc/x/y.md"));
        assert!(!glob_match("doc/*.md", "doc/x/y.md"));
        assert!(glob_match("doc/*.md", "doc/a.md"));
        assert!(glob_match("**/*.env", "a/b/.env"));
        assert!(glob_match("**/*.env", ".env"));
        assert!(!glob_match("doc/**", "docs/a.md"));
    }

    #[test]
    fn extract_resources_from_nested_param() {
        let decls = vec![decl("path", ResourceAccess::Update)];
        let hits = extract_resources(&decls, &json!({"path": "doc/a.md"}));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].value, "doc/a.md");

        // 嵌套 a.b
        let decls = vec![decl("a.b", ResourceAccess::Read)];
        let hits = extract_resources(&decls, &json!({"a": {"b": "x"}}));
        assert_eq!(hits[0].value, "x");

        // 缺失 / 非字符串 → 不产生 hit
        assert!(extract_resources(&decls, &json!({"a": {"b": 1}})).is_empty());
        assert!(extract_resources(&decls, &json!({})).is_empty());
    }

    /// 资源规则 deny → 直接拒绝（第二个拒绝来源）。
    #[test]
    fn resource_deny_is_a_denial() {
        let r = vec![rule(&["doc/**"], &[ResourceAccess::Update], ResourceMode::Deny)];
        let d = vec![decl("path", ResourceAccess::Update)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &[],
            "fs.write_file",
            true,
            &json!({"path": "doc/a.md"}),
            &r,
            &d,
        );
        assert!(matches!(got, Decision::Deny(_)));
    }

    /// 资源规则 ask / risky 只产询问（risky 标 danger）。
    #[test]
    fn resource_ask_and_risky_are_questions() {
        let d = vec![decl("path", ResourceAccess::Update)];
        let ask = vec![rule(&["doc/**"], &[], ResourceMode::Ask)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &[],
            "fs.write_file",
            true,
            &json!({"path": "doc/a.md"}),
            &ask,
            &d,
        );
        assert!(matches!(got, Decision::AskUser { danger: false, .. }));

        let risky = vec![rule(&["doc/**"], &[], ResourceMode::Risky)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &[],
            "fs.write_file",
            true,
            &json!({"path": "doc/a.md"}),
            &risky,
            &d,
        );
        assert!(matches!(got, Decision::AskUser { danger: true, .. }));
    }

    /// access 过滤：读操作不命中「只禁写」的规则。
    #[test]
    fn resource_access_filters() {
        let r = vec![rule(&["doc/**"], &[ResourceAccess::Update], ResourceMode::Deny)];
        let d = vec![decl("path", ResourceAccess::Read)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &[],
            "fs.read_file",
            true,
            &json!({"path": "doc/a.md"}),
            &r,
            &d,
        );
        assert_eq!(got, Decision::Execute);
    }

    /// 无资源声明 → 规则不生效。
    #[test]
    fn no_decls_no_resource_hit() {
        let r = vec![rule(&["doc/**"], &[], ResourceMode::Deny)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &[],
            "fs.write_file",
            true,
            &json!({"path": "doc/a.md"}),
            &r,
            &[],
        );
        assert_eq!(got, Decision::Execute);
    }

    /// 资源 deny 与 danger risky 取最严 → deny。
    #[test]
    fn resource_deny_beats_danger_risky() {
        let r = vec![rule(&["doc/**"], &[], ResourceMode::Deny)];
        let d = vec![decl("path", ResourceAccess::Update)];
        let danger_rules = vec![danger("rm", "fs.run_command", RISKY_RM)];
        let got = evaluate_with_resources(
            &Chains::default(),
            &danger_rules,
            "fs.run_command",
            true,
            &json!({"command": "rm -rf /", "path": "doc/a.md"}),
            &r,
            &d,
        );
        assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
    }
}
