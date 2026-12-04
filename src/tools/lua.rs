//! 策略脚本执行：一段 Lua 定义 `check(params)`，返回一个字符串。
//!
//! - guard：`"pass"` / `"ask"` / `"deny"`，可带原因 `"deny: 原因"`。
//! - danger：`"safe"` / `"risky"`，可带原因 `"risky: 原因"`。
//!
//! 出错、超指令数、返回值不认识 → 一律按不通过处理（安全优先）。

use mlua::{Lua, Value as LuaValue};
use serde_json::Value;

/// 单次执行的指令数上限，超过视为超时（可复现，不受机器性能影响）。
const MAX_INSTRUCTIONS: u32 = 2_000_000;

/// 一次判定的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// 归一后的判定词：guard 为 pass/ask/deny，danger 为 safe/risky。
    pub verdict: String,
    pub reason: String,
}

/// 判定严重度，用于 guard 链取最严：deny > ask > pass。
pub fn severity(verdict: &str) -> u8 {
    match verdict {
        "deny" => 2,
        "ask" => 1,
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

/// 执行 guard 策略：返回 pass / ask / deny，非法结果归为 deny。
pub fn run_guard(script: &str, params: &Value) -> Verdict {
    match run(script, params) {
        Ok(raw) => {
            let (v, reason) = split(&raw);
            if matches!(v.as_str(), "pass" | "ask" | "deny") {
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

/// 执行 danger 策略：返回 safe / risky，非法结果与出错都归为 risky。
pub fn run_danger(script: &str, params: &Value) -> Verdict {
    match run(script, params) {
        Ok(raw) => {
            let (v, reason) = split(&raw);
            if matches!(v.as_str(), "safe" | "risky") {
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
    }

    #[test]
    fn instruction_budget() {
        let v = run_guard("function check(p) while true do end end", &json!({}));
        assert_eq!(v.verdict, "deny");
    }

    #[test]
    fn severity_order() {
        assert!(severity("deny") > severity("ask"));
        assert!(severity("ask") > severity("pass"));
    }
}
