//! 状态取值的**共用**规则：逐 key 的优先级、截断、以及分类。
//!
//! 这套规则有两个消费者，而且它们必须永远一致：
//!
//! * **注入**（[`crate::agent::state`]）—— 每轮拼 `<环境状态>` 块塞给 LLM
//! * **探测**（`POST /api/plugins/{id}/state-probe`）—— 面板上的「现在取一次」
//!
//! 面板的全部意义就是「让你看到模型看到的东西」。两边各写一套的话，迟早会分叉，
//! 而分叉的表现是**面板说 42、模型看到的是旧值** —— 这种 bug 没有任何症状，
//! 只会让人开始不信任面板。所以优先级与截断只在这里定义一次。
//!
//! # 总量上限为什么不在这里
//!
//! 注入侧的总量上限是按**渲染后的行**算的（一行 = 状态名 + 值 + 描述），因为它
//! 要限制的是最终那块文本；探测侧是按**序列化后的值**算的，因为它要限制的是
//! JSON 响应体积。两者量的不是同一个东西，硬塞进一个函数只会让其中一边失真。
//! 所以只有 `MAX_STATE_TOTAL_BYTES` 这个数字是共用的，量法各归各的。

use crate::plugins::protocol::MAX_STATE_VALUE_BYTES;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// 逐 key 的取值结果。
///
/// `values` 用 `BTreeMap` 而不是 `HashMap`：输出要**逐字节稳定**（同一批 key
/// 每次都拼出同样的顺序），否则面板上每次刷新值的排列都在跳。
#[derive(Debug, Clone, Default)]
pub struct KeyResolution {
    /// 真正拿到值的 key（已按 key 排序）。值是**原始 JSON**，只在超长时被换成
    /// 一个说明性的字符串（见 [`Self::truncated`]）。
    pub values: BTreeMap<String, Value>,
    /// 值来自实时 `state.get`
    pub live_keys: Vec<String>,
    /// 值来自插件推送的 `state.update` 快照（可能略旧）
    pub snapshot_keys: Vec<String>,
    /// 两个来源都没有 —— 此刻拿不到值
    pub missing: Vec<String>,
    /// 值超过 [`MAX_STATE_VALUE_BYTES`]、已被替换成截断说明的 key
    pub truncated: Vec<String>,
}

impl KeyResolution {
    /// 「这个 key 的值是实时取到的吗」。注入侧用它决定要不要标「快照」。
    pub fn is_live(&self, key: &str) -> bool {
        self.live_keys.iter().any(|k| k == key)
    }

    /// 「这个 key 的值来自快照吗」。
    pub fn is_snapshot(&self, key: &str) -> bool {
        self.snapshot_keys.iter().any(|k| k == key)
    }
}

/// 逐 key 决定用哪个值：**实时值 > 快照 > 缺失**。
///
/// `null` 一律当作「没有这个值」，而不是「值是 null」—— 协议里缺 key 与 `null`
/// 是同一个意思（「此刻没有值」），而且让 `null` 继续往下落到快照上，正是想要的：
/// 插件刚把自己的状态清空时，用上一次推来的快照比直接报「不可用」更有用。
///
/// `keys` 里不存在于任一来源的 key 会进 [`KeyResolution::missing`]；插件**多返回**
/// 的 key 会被忽略（问什么答什么，多余的不进上下文）。
pub fn resolve_keys(
    live: HashMap<String, Value>,
    snapshot: HashMap<String, Value>,
    keys: &[String],
) -> KeyResolution {
    let mut res = KeyResolution::default();

    let mut sorted: Vec<&String> = keys.iter().collect();
    sorted.sort_unstable();
    sorted.dedup();

    for key in sorted {
        if let Some(v) = live.get(key).filter(|v| !v.is_null()) {
            res.values.insert(key.clone(), truncate_to_value(v));
            res.live_keys.push(key.clone());
            if is_oversized(v) {
                res.truncated.push(key.clone());
            }
        } else if let Some(v) = snapshot.get(key).filter(|v| !v.is_null()) {
            res.values.insert(key.clone(), truncate_to_value(v));
            res.snapshot_keys.push(key.clone());
            if is_oversized(v) {
                res.truncated.push(key.clone());
            }
        } else {
            res.missing.push(key.clone());
        }
    }

    res
}

fn is_oversized(value: &Value) -> bool {
    serialized_len(value) > MAX_STATE_VALUE_BYTES
}

fn serialized_len(value: &Value) -> usize {
    serde_json::to_string(value).map(|s| s.len()).unwrap_or(0)
}

/// 超长的值换成**一个字符串**，内容照 [`truncate_text`] 截断并注明原长。
///
/// 为什么不直接截字符串：截出来的片段不是合法 JSON，面板拿到 `{"a":` 只会更困惑。
/// 换成字符串至少是合法值，而且面板能照常显示、`view_html` 也能照常拿到数据。
/// 为什么不原样返回：那就等于没有上限，一个插件推 10 MB 状态能把面板和响应撑爆。
fn truncate_to_value(value: &Value) -> Value {
    if !is_oversized(value) {
        return value.clone();
    }
    let text = serde_json::to_string(value).unwrap_or_else(|_| "null".to_string());
    Value::String(truncate_text(&text))
}

/// 按**字符边界**截断，别把一个 UTF-8 字符切成两半。
///
/// 注入侧（渲染成一整块文本）与探测侧（返回 JSON）共用这一份，免得两处的
/// 「已截断，原长 N 字节」写法不一致。
pub fn truncate_text(text: &str) -> String {
    if text.len() <= MAX_STATE_VALUE_BYTES {
        return text.to_string();
    }
    let mut end = MAX_STATE_VALUE_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…（已截断，原长 {} 字节）", &text[..end], text.len())
}

/// 施加总量上限：从**靠后的 key** 开始丢，直到总量进得去。
///
/// 返回被丢掉的 key（已排序）。从后往前丢是因为 key 有序，于是「谁被丢」是确定的
/// —— 不能每次刷新丢的不一样，那样面板会显得在随机闪烁。
///
/// 只给探测端点用，理由见模块文档。
pub fn apply_total_cap(res: &mut KeyResolution, limit: usize) -> Vec<String> {
    let total: usize = res
        .values
        .iter()
        .map(|(k, v)| k.len() + serialized_len(v))
        .sum();
    if total <= limit {
        return Vec::new();
    }

    let mut used = 0usize;
    let mut omitted = Vec::new();
    let mut keep = true;
    // BTreeMap 的迭代顺序即 key 顺序，所以这里是确定的
    for (k, v) in res.values.iter() {
        let size = k.len() + serialized_len(v);
        if keep && used + size <= limit {
            used += size;
        } else {
            keep = false;
            omitted.push(k.clone());
        }
    }

    for k in &omitted {
        res.values.remove(k);
    }
    // 被丢掉的 key 不能再声称「有值」，否则面板会显示一个空行而不是「未取到」
    res.live_keys.retain(|k| !omitted.contains(k));
    res.snapshot_keys.retain(|k| !omitted.contains(k));
    res.truncated.retain(|k| !omitted.contains(k));
    res.missing.extend(omitted.iter().cloned());
    res.missing.sort_unstable();

    omitted
}

// ── 测试 ──────────────────────────────────────────────────────────────────
//
// 全是纯函数：不碰 socket、不碰 DB。`state.rs` 现有的测试只覆盖渲染与截断，
// **没有覆盖「实时 > 快照 > 缺失」这个优先级** —— 所以这里必须把它钉死，
// 否则把 `collect_one` 接过来就是裸奔。

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn map(pairs: &[(&str, Value)]) -> HashMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn live_value_wins_over_snapshot() {
        let res = resolve_keys(
            map(&[("cursor", json!(42))]),
            map(&[("cursor", json!(1))]),
            &keys(&["cursor"]),
        );
        assert_eq!(res.values["cursor"], json!(42));
        assert_eq!(res.live_keys, vec!["cursor"]);
        assert!(res.snapshot_keys.is_empty(), "有实时值时不该同时算快照");
    }

    #[test]
    fn snapshot_fills_only_the_missing_keys() {
        let res = resolve_keys(
            map(&[("a", json!(1))]),
            map(&[("a", json!(99)), ("b", json!(2))]),
            &keys(&["a", "b", "c"]),
        );
        assert_eq!(res.values["a"], json!(1));
        assert_eq!(res.values["b"], json!(2));
        assert_eq!(res.live_keys, vec!["a"]);
        assert_eq!(res.snapshot_keys, vec!["b"]);
        assert_eq!(res.missing, vec!["c"]);
    }

    /// `null` 与「缺 key」是同一个意思，而且要让位给快照。
    #[test]
    fn null_is_treated_as_absent_and_falls_through_to_snapshot() {
        let res = resolve_keys(
            map(&[("a", Value::Null), ("b", Value::Null)]),
            map(&[("a", json!("上次的值"))]),
            &keys(&["a", "b"]),
        );
        assert_eq!(res.values["a"], json!("上次的值"));
        assert_eq!(res.snapshot_keys, vec!["a"]);
        assert_eq!(res.missing, vec!["b"]);
    }

    #[test]
    fn plugin_returning_extra_keys_is_ignored() {
        let res = resolve_keys(
            map(&[("a", json!(1)), ("多余", json!("别进来"))]),
            HashMap::new(),
            &keys(&["a"]),
        );
        assert_eq!(res.values.len(), 1);
        assert!(!res.values.contains_key("多余"));
    }

    /// 同一批 key 每次都要拼出同样的顺序 —— 面板靠它不闪。
    #[test]
    fn keys_are_sorted_for_stable_output() {
        let unsorted = keys(&["c", "a", "b"]);
        let res = resolve_keys(
            map(&[("a", json!(1)), ("b", json!(2)), ("c", json!(3))]),
            HashMap::new(),
            &unsorted,
        );
        let order: Vec<&String> = res.values.keys().collect();
        assert_eq!(order, vec!["a", "b", "c"]);
        assert_eq!(res.live_keys, vec!["a", "b", "c"]);
    }

    #[test]
    fn duplicate_keys_are_deduped() {
        let res = resolve_keys(map(&[("a", json!(1))]), HashMap::new(), &keys(&["a", "a"]));
        assert_eq!(res.values.len(), 1);
        assert_eq!(res.live_keys, vec!["a"]);
    }

    #[test]
    fn small_value_is_left_alone() {
        let res = resolve_keys(map(&[("a", json!("短"))]), HashMap::new(), &keys(&["a"]));
        assert_eq!(res.values["a"], json!("短"));
        assert!(res.truncated.is_empty());
    }

    #[test]
    fn oversized_value_is_truncated_and_flagged() {
        let big = "x".repeat(MAX_STATE_VALUE_BYTES + 100);
        let res = resolve_keys(map(&[("a", json!(big))]), HashMap::new(), &keys(&["a"]));

        let Value::String(text) = &res.values["a"] else {
            panic!("截断后应当仍是字符串，实际是 {:?}", res.values["a"]);
        };
        assert!(text.contains("已截断"), "实际是: {text}");
        assert_eq!(res.truncated, vec!["a"]);
        assert_eq!(res.live_keys, vec!["a"], "截断不等于取不到值");
    }

    /// 截断必须落在字符边界上，否则产出的是非法 UTF-8。
    ///
    /// 两种宽度的字符都试：3 字节的汉字和 4 字节的 emoji。上限
    /// ([`MAX_STATE_VALUE_BYTES`]) 是 1024，能被 4 整除、不能被 3 整除，
    /// 所以 4 字节那种更容易踩到边界上。
    #[test]
    fn truncation_lands_on_a_char_boundary() {
        for ch in ['中', '😀'] {
            let text = ch.to_string().repeat(MAX_STATE_VALUE_BYTES / 3 + 1);
            let out = truncate_text(&text);
            assert!(out.contains("已截断"), "实际是: {out}");
            // 能在结果上安全地按字符遍历，就说明没把某个字符切成两半
            out.char_indices().for_each(drop);
        }
    }

    // ── 总量上限（只给探测端点用） ────────────────────────────────────────

    #[test]
    fn total_cap_omits_trailing_keys_in_sorted_order() {
        let mut res = resolve_keys(
            map(&[
                ("a", json!("x".repeat(50))),
                ("b", json!("y".repeat(50))),
                ("c", json!("z".repeat(50))),
            ]),
            HashMap::new(),
            &keys(&["a", "b", "c"]),
        );
        let omitted = apply_total_cap(&mut res, 120);

        assert_eq!(omitted, vec!["c"]);
        assert!(res.values.contains_key("a") && res.values.contains_key("b"));
        assert!(!res.values.contains_key("c"));
        // 被丢掉的 key 要落到 missing，面板才知道是「没取到」而不是「值是空的」
        assert_eq!(res.missing, vec!["c"]);
        assert!(!res.live_keys.contains(&"c".to_string()));
    }

    #[test]
    fn total_cap_no_op_when_it_fits() {
        let mut res = resolve_keys(map(&[("a", json!(1))]), HashMap::new(), &keys(&["a"]));
        assert!(apply_total_cap(&mut res, MAX_STATE_VALUE_BYTES * 4).is_empty());
        assert!(res.values.contains_key("a"));
    }

    /// 一个值本身就超上限时，先被单值截断、再进总量 —— 不能死循环也不能全丢光。
    #[test]
    fn total_cap_after_single_value_truncation_is_stable() {
        let big = "x".repeat(MAX_STATE_VALUE_BYTES * 2);
        let mut res = resolve_keys(map(&[("a", json!(big))]), HashMap::new(), &keys(&["a"]));
        let omitted = apply_total_cap(&mut res, MAX_STATE_VALUE_BYTES * 4);
        assert!(omitted.is_empty(), "截断后单个值已经进得去了");
        assert!(res.values.contains_key("a"));
    }
}
