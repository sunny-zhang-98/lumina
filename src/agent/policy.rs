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
//! - `resource`（资源规则）：场景内联，按工具声明的资源字段抽值 → glob 匹配。
//!   **顺序优先**：对某个命中自上而下扫规则，第一条命中就生效；都不命中则用
//!   场景的 `resource_default`（缺省 `ask`）。规则表为空 → 资源层不生效。
//!   一次调用抽出多个命中时，各命中独立裁决，再按 `deny > risky > ask > allow`
//!   取最严 —— 防止一个路径放行掩盖另一个路径被拒绝。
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

/// 用 `globset` 编译一条 glob（`*` 不跨 `/`、`**` 跨目录）。
fn compile_glob(pat: &str) -> Option<globset::GlobMatcher> {
    globset::GlobBuilder::new(pat)
        .literal_separator(true)
        .build()
        .ok()
        .map(|g| g.compile_matcher())
}

/// 一条资源规则是否命中某个 hit。
///
/// `access` 为空 = 该种类的全部操作；否则要求 hit.access 在列表里。
/// `match_` 用 glob（`*` 不跨 `/`，`**` 跨目录）：无 `!` 前缀的为正向 glob，
/// 有 `!` 前缀的为排除 glob。判定 = 至少一个正向命中 **且** 无排除命中。
/// 全是排除 glob 的规则永不命中。
fn rule_matches(rule: &ResourceRule, hit: &ResourceHit) -> bool {
    if !rule.access.is_empty() && !rule.access.contains(&hit.access) {
        return false;
    }
    let mut positive = false;
    for pat in &rule.match_ {
        if let Some(neg) = pat.strip_prefix('!') {
            if compile_glob(neg).is_some_and(|g| g.is_match(&hit.value)) {
                return false;
            }
        } else if compile_glob(pat).is_some_and(|g| g.is_match(&hit.value)) {
            positive = true;
        }
    }
    positive
}

/// 对一次调用的所有资源命中做裁决。
///
/// - `rules` 为空 → `None`（资源层不生效，等价不限制）。
/// - 每个命中：顺序扫规则，**第一条命中就生效**；都不命中 → `default_mode`。
/// - 跨命中取 `severity()` 最大者。
pub fn resource_decision(
    rules: &[ResourceRule],
    hits: &[ResourceHit],
    default_mode: ResourceMode,
) -> Option<(ResourceMode, String)> {
    if rules.is_empty() {
        return None;
    }
    let mut best: Option<(ResourceMode, String)> = None;
    for hit in hits {
        let decided = rules
            .iter()
            .find(|r| rule_matches(r, hit))
            .map(|r| (r.mode, r.reason.clone()))
            .unwrap_or((default_mode, String::new()));
        let better = best
            .as_ref()
            .is_none_or(|(m, _)| decided.0.severity() > m.severity());
        if better {
            best = Some(decided);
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
    evaluate_with_resources(chains, danger_rules, tool, auto_run, params, &[], &[], ResourceMode::Ask)
}

/// 同 `evaluate`，额外带上场景资源规则、工具资源声明、资源默认档位。
pub fn evaluate_with_resources(
    chains: &Chains,
    danger_rules: &[Policy],
    tool: &str,
    auto_run: bool,
    params: &Value,
    resources: &[ResourceRule],
    decls: &[ResourceDecl],
    resource_default: ResourceMode,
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

    // 2.5 资源规则：抽出命中 → 顺序优先裁决（都不命中用默认档位）→ 折成一个 Decision。
    let res = match resource_decision(resources, &extract_resources(decls, params), resource_default) {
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
#[path = "policy/tests.rs"]
mod tests;

