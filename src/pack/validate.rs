//! 包校验：单包内的静态检查（不含跨包引用，跨包在解析闭包时查）。

use super::spec::{PolicyKind, PolicyPackSpec, ToolPackSpec};

/// 校验工具包。返回全部错误；空 = 通过。
pub fn validate_tool_pack(pack: &ToolPackSpec) -> Vec<String> {
    let mut errs = Vec::new();
    check_common(pack.name.as_str(), pack.api_version, pack.extends.as_slice(), pack.remove.as_slice(), &mut errs);
    if pack.tools.is_empty() {
        errs.push(format!("工具包 `{}` 的 tools 为空（至少放行一个工具）", pack.name));
    }
    errs
}

/// 校验策略包。返回全部错误；空 = 通过。
pub fn validate_policy_pack(pack: &PolicyPackSpec) -> Vec<String> {
    let mut errs = Vec::new();
    check_common(pack.name.as_str(), pack.api_version, pack.extends.as_slice(), pack.remove.as_slice(), &mut errs);
    if pack.policies.is_empty() {
        errs.push(format!("策略包 `{}` 的 policies 为空（至少定义一条策略）", pack.name));
    }
    for (key, def) in &pack.policies {
        if def.tool.trim().is_empty() {
            errs.push(format!("策略包 `{}` 的策略 `{key}` 缺 tool", pack.name));
        }
        if def.script.trim().is_empty() {
            errs.push(format!("策略包 `{}` 的策略 `{key}` 的 script 为空", pack.name));
        }
        for (i, case) in def.cases.iter().enumerate() {
            let ok = match def.kind {
                PolicyKind::Danger => matches!(case.expect.as_str(), "safe" | "risky"),
                PolicyKind::Blacklist | PolicyKind::Whitelist => {
                    matches!(case.expect.as_str(), "pass" | "ask" | "deny")
                }
            };
            if !ok {
                let expect_ok = if def.kind == PolicyKind::Danger {
                    "safe / risky"
                } else {
                    "pass / ask / deny"
                };
                errs.push(format!(
                    "策略包 `{}` 的策略 `{key}` 第 {} 条用例 expect 非法: `{}`（{} 只认 {expect_ok}）",
                    pack.name,
                    i + 1,
                    case.expect,
                    kind_name(def.kind),
                ));
            }
        }
    }
    errs
}

fn kind_name(kind: PolicyKind) -> &'static str {
    match kind {
        PolicyKind::Danger => "danger",
        PolicyKind::Blacklist => "blacklist",
        PolicyKind::Whitelist => "whitelist",
    }
}

fn check_common(
    name: &str,
    api_version: u32,
    extends: &[String],
    remove: &[String],
    errs: &mut Vec<String>,
) {
    if name.trim().is_empty() {
        errs.push("包名（name）为空".to_string());
    }
    if api_version != 2 {
        errs.push(format!("包 `{name}` 不支持的 apiVersion: {api_version}（只认 2）"));
    }
    for e in extends {
        if e.trim().is_empty() {
            errs.push(format!("包 `{name}` 的 extends 里有空名字"));
        }
        if e == name {
            errs.push(format!("包 `{name}` 不能继承自己"));
        }
    }
    for r in remove {
        if r.trim().is_empty() {
            errs.push(format!("包 `{name}` 的 remove 里有空名字"));
        }
    }
}
