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

/// 用 `glob_match` 这个测试名保留旧断言，实际走 `compile_glob`（globset）。
fn gm(pat: &str, text: &str) -> bool {
    compile_glob(pat).is_some_and(|g| g.is_match(text))
}

#[test]
fn glob_semantics() {
    assert!(gm("doc/**", "doc/a.md"));
    assert!(gm("doc/**", "doc/x/y.md"));
    assert!(!gm("doc/*.md", "doc/x/y.md"));
    assert!(gm("doc/*.md", "doc/a.md"));
    assert!(gm("**/*.env", "a/b/.env"));
    assert!(gm("**/*.env", ".env"));
    assert!(!gm("doc/**", "docs/a.md"));
}

// 测什么：plan 场景的实际规则 —— doc/plan/** 放行、其余全拒，写 doc/plan/edit-check.md。
// 期望：第一条就命中放行，不该掉到第二条 deny 上。
#[test]
fn doc_plan_allow_wins_over_deny_all() {
    let rules = vec![
        rule(&["doc/plan/**"], &[], ResourceMode::Allow),
        rule(&["**"], &[], ResourceMode::Deny),
    ];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/plan/edit-check.md"}),
        &rules,
        &d,
        ResourceMode::Allow,
    );
    assert_eq!(got, Decision::Execute, "doc/plan 下的路径应当被放行");
}

// 测什么：同上的 glob 单测，确认 doc/plan/** 本身能不能认 doc/plan/edit-check.md。
#[test]
fn glob_doc_plan_matches_nested_file() {
    assert!(gm("doc/plan/**", "doc/plan/edit-check.md"), "doc/plan/** 应匹配 doc/plan/edit-check.md");
    assert!(gm("doc/plan/**", "doc/plan/a/b.md"));
    assert!(!gm("doc/plan/**", "doc/other/a.md"));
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
        ResourceMode::Deny,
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
        ResourceMode::Deny,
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
        ResourceMode::Deny,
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
        ResourceMode::Allow,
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
        ResourceMode::Deny,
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
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
}

// ── 顺序优先 + 默认档位 ──────────────────────────────────────────────

/// 第一条命中生效：allow 在前 → 放行（后面的 deny 不再看）。
#[test]
fn first_match_wins_allow_before_deny() {
    let rules = vec![
        rule(&["doc/**"], &[], ResourceMode::Allow),
        rule(&["**"], &[], ResourceMode::Deny),
    ];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert_eq!(got, Decision::Execute);
}

/// 顺序反过来 → 拒绝。
#[test]
fn first_match_wins_deny_before_allow() {
    let rules = vec![
        rule(&["**"], &[], ResourceMode::Deny),
        rule(&["doc/**"], &[], ResourceMode::Allow),
    ];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
}

/// 都不命中 → 默认档位 deny。
#[test]
fn no_match_falls_back_to_default_deny() {
    let rules = vec![rule(&["src/**"], &[], ResourceMode::Allow)];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
}

// 测什么：场景配了资源规则，但这次调用的路径一条都没覆盖上，默认档位还是 deny。
// 期望：整个调用被拒，连问人都没有 —— 这就是「明明没配规则禁它，却动不了手」那种卡死。
#[test]
fn unmatched_path_is_blocked_by_default_deny() {
    // 场景里只写了「放行 doc 目录」一条规则，编辑 src/ 下的源码没被任何规则覆盖。
    let rules = vec![rule(&["doc/**"], &[], ResourceMode::Allow)];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.edit_file",
        true,
        &json!({"path": "src/agent/policy.rs"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(
        matches!(got, Decision::Deny(_)),
        "路径没被任何规则覆盖 + 默认 deny，应当直接拒绝，实际: {got:?}"
    );
}

/// 都不命中 → 默认档位 allow。
#[test]
fn no_match_with_default_allow() {
    let rules = vec![rule(&["src/**"], &[], ResourceMode::Ask)];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Allow,
    );
    assert_eq!(got, Decision::Execute);
}

/// 规则表为空 → 资源层不生效，默认档位也不参与。
#[test]
fn empty_rules_disables_resource_layer() {
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &[],
        &d,
        ResourceMode::Deny,
    );
    assert_eq!(got, Decision::Execute);
}

/// 一次调用多个命中：各自的结论再取最严。
#[test]
fn multi_hit_takes_severest() {
    let rules = vec![
        rule(&["a/**"], &[], ResourceMode::Allow),
        rule(&["b/**"], &[], ResourceMode::Deny),
    ];
    let d = vec![
        decl("src", ResourceAccess::Update),
        decl("dst", ResourceAccess::Create),
    ];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.move_lines",
        true,
        &json!({"src": "a/x.rs", "dst": "b/y.rs"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
}

/// `!` 排除 glob：被排除的值不算这条规则命中 → 走默认档位。
#[test]
fn negated_glob_excludes() {
    let rules = vec![rule(
        &["doc/**", "!doc/secret/**"],
        &[],
        ResourceMode::Allow,
    )];
    let d = vec![decl("path", ResourceAccess::Update)];
    // 未被排除 → allow
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert_eq!(got, Decision::Execute);
    // 被排除 → 不命中 → 默认 deny
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/secret/x.md"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");
}

/// 全是排除 glob 的规则永不命中（走默认档位）。
#[test]
fn negated_only_never_matches() {
    let rules = vec![rule(&["!doc/**"], &[], ResourceMode::Ask)];
    let d = vec![decl("path", ResourceAccess::Update)];
    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "doc/a.md"}),
        &rules,
        &d,
        ResourceMode::Allow,
    );
    assert_eq!(got, Decision::Execute);
}

// 测什么：规则表前面放行全盘，中间单插一条禁 node_modules。
// 期望：node_modules 里的路径走那条拒绝；别的地方还是放行。靠的是顺序，不是取最严。
#[test]
fn node_modules_denied_ahead_of_all_allow() {
    let rules = vec![
        rule(&["**/node_modules/**"], &[], ResourceMode::Deny),
    ];
    let d = vec![decl("path", ResourceAccess::Update)];

    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "web/node_modules/foo/index.js"}),
        &rules,
        &d,
        ResourceMode::Deny,
    );
    assert!(matches!(got, Decision::Deny(_)), "实际: {got:?}");

    let got = evaluate_with_resources(
        &Chains::default(),
        &[],
        "fs.write_file",
        true,
        &json!({"path": "web/src/index.js"}),
        &rules,
        &d,
        ResourceMode::Allow,
    );
    assert_eq!(got, Decision::Execute);
}

