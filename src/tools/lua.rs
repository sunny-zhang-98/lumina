//! 策略脚本执行：一段 Lua 定义 `check(params)`，返回一个字符串。
//!
//! - guard（黑白名单）：`"pass"` / `"deny"`，可带原因 `"deny: 原因"`。
//!   **`deny` 只表示「不放行」**，由裁决层翻成「转人工询问」——它不产生拒绝。
//! - danger：`"safe"` / `"risky"` / `"deny"`，可带原因 `"risky: 原因"`。
//!     `deny` 是**唯一的拒绝来源**。
//!
//! 出错、超指令数、返回值不认识 → 一律按不通过处理（安全优先）：
//! guard 归 `deny`（→ 询问），danger 归 `risky`（→ 询问）。

use mlua::{Lua, Value as LuaValue};
use serde_json::Value;

/// 单次执行的指令数上限，超过视为超时（可复现，不受机器性能影响）。
const MAX_INSTRUCTIONS: u32 = 2_000_000;

/// 一次判定的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// 归一后的判定词：guard 为 pass/deny，danger 为 safe/risky/deny。
    pub verdict: String,
    pub reason: String,
}

/// 判定严重度，用于同一条链上取最严：`deny > risky > safe`。
pub fn severity(verdict: &str) -> u8 {
    match verdict {
        "deny" => 2,
        "risky" => 1,
        _ => 0,
    }
}

/// JSON → Lua table。
fn json_to_lua(lua: &Lua, v: &Value) -> mlua::Result<LuaValue> {
    Ok(match v {
        Value::Null => LuaValue::Nil,
        Value::Bool(b) => LuaValue::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => LuaValue::Integer(i),
            None => LuaValue::Number(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => LuaValue::String(lua.create_string(s)?),
        Value::Array(a) => {
            let t = lua.create_table()?;
            for (i, item) in a.iter().enumerate() {
                t.set(i + 1, json_to_lua(lua, item)?)?;
            }
            LuaValue::Table(t)
        }
        Value::Object(o) => {
            let t = lua.create_table()?;
            for (k, item) in o {
                t.set(k.as_str(), json_to_lua(lua, item)?)?;
            }
            LuaValue::Table(t)
        }
    })
}

/// 跑一段脚本并拿到原始判定串。
fn run(script: &str, params: &Value) -> Result<String, String> {
    let lua = Lua::new();
    lua.load(script)
        .set_name("policy")
        .exec()
        .map_err(|e| format!("脚本加载失败: {e}"))?;

    let check: mlua::Function = lua
        .globals()
        .get("check")
        .map_err(|_| "脚本未定义 function check(params)".to_string())?;

    let arg = json_to_lua(&lua, params).map_err(|e| format!("参数转换失败: {e}"))?;

    let budget = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(MAX_INSTRUCTIONS));
    lua.set_hook(
        mlua::HookTriggers::new().every_nth_instruction(10_000),
        move |_lua, _debug| {
            if budget.fetch_sub(10_000, std::sync::atomic::Ordering::Relaxed) <= 10_000 {
                return Err(mlua::Error::RuntimeError("脚本执行超过指令上限".into()));
            }
            Ok(mlua::VmState::Continue)
        },
    );

    let ret: LuaValue = check.call(arg).map_err(|e| format!("脚本执行失败: {e}"))?;
    match ret {
        LuaValue::String(s) => Ok(s.to_string_lossy().to_string()),
        other => Err(format!("返回值不是字符串: {other:?}")),
    }
}

/// 解析 `"deny: 原因"` 形式。
fn split(raw: &str) -> (String, String) {
    let raw = raw.trim();
    match raw.split_once(':') {
        Some((v, r)) => (v.trim().to_lowercase(), r.trim().to_string()),
        None => (raw.to_lowercase(), String::new()),
    }
}

/// 执行 guard 策略：返回 pass / deny。`ask`、非法结果、出错一律归为 deny。
///
/// 注意 `deny` 的语义**只是「不放行」**：裁决层会把它翻成「转人工询问」，
/// 不会直接拒绝执行（拒绝只来自 danger 的 `deny`）。
pub fn run_guard(script: &str, params: &Value) -> Verdict {
    match run(script, params) {
        Ok(raw) => {
            let (v, reason) = split(&raw);
            if matches!(v.as_str(), "pass" | "deny") {
                Verdict { verdict: v, reason }
            } else {
                Verdict {
                    verdict: "deny".into(),
                    reason: format!("策略返回值非法: {raw}"),
                }
            }
        }
        Err(e) => Verdict {
            verdict: "deny".into(),
            reason: e,
        },
    }
}

/// 执行 danger 策略：返回 safe / risky / deny，非法结果与出错都归为 risky。
pub fn run_danger(script: &str, params: &Value) -> Verdict {
    match run(script, params) {
        Ok(raw) => {
            let (v, reason) = split(&raw);
            if matches!(v.as_str(), "safe" | "risky" | "deny") {
                Verdict { verdict: v, reason }
            } else {
                Verdict {
                    verdict: "risky".into(),
                    reason: format!("策略返回值非法: {raw}"),
                }
            }
        }
        Err(e) => Verdict {
            verdict: "risky".into(),
            reason: e,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guard_pass_and_reason() {
        let v = run_guard("function check(p) return 'pass' end", &json!({}));
        assert_eq!(v.verdict, "pass");
        let v = run_guard(
            "function check(p) if p.command then return 'deny: 禁止删除' end return 'pass' end",
            &json!({"command": "rm -rf /"}),
        );
        assert_eq!(v.verdict, "deny");
        assert_eq!(v.reason, "禁止删除");
    }

    /// guard 的合法取值只有 pass / deny —— `ask` 是旧协议，现在归为非法值，
    /// 与其它非法值一样落到 `deny`（→ 转人工询问），不会更宽松。
    #[test]
    fn guard_ask_is_treated_as_deny() {
        let v = run_guard("function check(p) return 'ask' end", &json!({}));
        assert_eq!(v.verdict, "deny");
        assert!(!v.reason.is_empty(), "非法值要说明原因");
    }

    #[test]
    fn errors_fail_closed() {
        assert_eq!(
            run_guard("function check(p) error('x') end", &json!({})).verdict,
            "deny"
        );
        assert_eq!(run_guard("x = 1", &json!({})).verdict, "deny");
        assert_eq!(
            run_guard("function check(p) return 1 end", &json!({})).verdict,
            "deny"
        );
        assert_eq!(
            run_guard("function check(p) return 'weird' end", &json!({})).verdict,
            "deny"
        );
        assert_eq!(
            run_danger("function check(p) return 'nb' end", &json!({})).verdict,
            "risky"
        );
        assert_eq!(
            run_danger("function check(p) error('x') end", &json!({})).verdict,
            "risky"
        );
    }

    /// danger 有三个合法值；`deny` 是**唯一的拒绝来源**。
    #[test]
    fn danger_accepts_three_verdicts() {
        for v in ["safe", "risky", "deny: 不许删库"] {
            let got = run_danger(&format!("function check(p) return '{v}' end"), &json!({}));
            let want = v.split(':').next().unwrap();
            assert_eq!(got.verdict, want);
        }
        let got = run_danger("function check(p) return 'deny: 不许删库' end", &json!({}));
        assert_eq!(got.reason, "不许删库");
    }

    #[test]
    fn instruction_budget() {
        let v = run_guard("function check(p) while true do end end", &json!({}));
        assert_eq!(v.verdict, "deny");
    }

    #[test]
    fn severity_order() {
        assert!(severity("deny") > severity("risky"));
        assert!(severity("risky") > severity("safe"));
    }
}
