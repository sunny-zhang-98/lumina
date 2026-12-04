//! 信任度：用户对「这一轮可以跑多久」的授权档位。
//!
//! # 为什么是一个**对**数，而不是一个数
//!
//! 每一档同时决定 `budget_tokens`（思考预算）与 `max_tokens`（输出上限）。
//! Anthropic Messages API 要求 `budget_tokens < max_tokens`，所以这两个数
//! 天生是一对，档位表是它们的**唯一真相源**，调用方不许单独改其中一个。
//!
//! # 一个容易误读的事实
//!
//! 当前 provider（DeepSeek 的 Anthropic 兼容端点）**忽略 `budget_tokens`**
//! ——官方文档原文是 `Supported (budget_tokens is ignored)`。也就是说在这台
//! provider 上真正起作用的只有 `max_tokens`，`budget_tokens` 是发出去就没用的。
//!
//! 那为什么还要维护它？**为了可移植性。** 换到真 Anthropic 端点时
//! `budget < max_tokens` 是硬校验，违反直接 400。这对数是照着那个约束设计的，
//! 不是因为 DeepSeek 需要它。别看到「DeepSeek 不看」就把不变式拆了。
//!
//! # 未经验证的顶档
//!
//! DeepSeek 没有公开 `max_tokens` 的上限。所以 `LLM_MAX_OUTPUT_TOKENS`
//! 给了一个**保守的运行时上限**（默认 32768），所有档位在 `resolve` 里被它钳制。
//! 默认值下第 5 档会退化成与第 4 档等价——**这是故意的**：没实测过的顶档
//! 在运维显式放行前应当是惰性的，而不是拿一个可能 400 的值去赌对话能跑通。
//!
//! 抬高上限前先实测（记下第一个报 400 的值）：
//!
//! ```bash
//! curl -sS -X POST "$BASE/v1/messages" \
//!   -H "x-api-key: $LLM_API_KEY" -H "anthropic-version: 2023-06-01" \
//!   -H 'content-type: application/json' \
//!   -d '{"model":"deepseek-v4-pro","max_tokens":65536,"messages":[{"role":"user","content":"hi"}]}'
//! ```
//!
//! 把验证过的值填进 `LLM_MAX_OUTPUT_TOKENS`。**做过这一步，第 5 档才有意义。**

use serde::Serialize;

/// 用户没表过态时用的档位。
pub const DEFAULT_LEVEL: u8 = 3;

/// 钳制后 `budget_tokens` 的下限，避免出现 0（部分端点会拒）。
const MIN_BUDGET: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TrustSpec {
    pub level: u8,
    /// 中文档位名，直接给前端展示
    pub label: &'static str,
    pub emoji: &'static str,
    /// 思考预算 → `ThinkingConfig::Enabled`
    pub budget_tokens: u32,
    /// 输出上限 → `AnthropicRequest`
    pub max_tokens: u32,
}

/// 五档。预算一律取输出上限的一半，保证 `budget < max_tokens`。
pub const TRUST_LEVELS: [TrustSpec; 5] = [
    TrustSpec {
        level: 1,
        label: "保守",
        emoji: "🌱",
        budget_tokens: 2_048,
        max_tokens: 4_096,
    },
    TrustSpec {
        level: 2,
        label: "谨慎",
        emoji: "🍃",
        budget_tokens: 4_096,
        max_tokens: 8_192,
    },
    TrustSpec {
        level: 3,
        label: "标准",
        emoji: "⚖️",
        budget_tokens: 8_192,
        max_tokens: 16_384,
    },
    TrustSpec {
        level: 4,
        label: "宽松",
        emoji: "🚀",
        budget_tokens: 16_384,
        max_tokens: 32_768,
    },
    TrustSpec {
        level: 5,
        label: "全力",
        emoji: "🔥",
        budget_tokens: 32_768,
        max_tokens: 65_536,
    },
];

// 不变式钉死在编译期：改坏这张表就构建不过，不会等到线上才发现。
// （const block 里的 assert! 自 Rust 1.57 起是硬编译错误。）
const _: () = {
    let mut i = 0;
    while i < TRUST_LEVELS.len() {
        assert!(TRUST_LEVELS[i].budget_tokens < TRUST_LEVELS[i].max_tokens);
        i += 1;
    }
};

/// 解析档位，并按 provider 的实际上限钳制。
///
/// - `level` 为 `None` 或越界一律回落 [`DEFAULT_LEVEL`]：前端传了脏数据
///   不该让整场对话失败。
/// - `ceiling` 是 provider 的输出上限，`0` 表示不设限。
///
/// 钳制之后**必须重建 `budget_tokens`**，否则不变式会被打破：
/// 把 `max_tokens` 压到 4096 而留着 32768 的预算，就又是这次要修的那个病。
pub fn resolve(level: Option<u8>, ceiling: u32) -> TrustSpec {
    let mut spec = *TRUST_LEVELS
        .iter()
        .find(|s| Some(s.level) == level)
        .unwrap_or(&TRUST_LEVELS[(DEFAULT_LEVEL - 1) as usize]);

    if ceiling > 0 && spec.max_tokens > ceiling {
        spec.max_tokens = ceiling;
        // `max_tokens / 2 < max_tokens` 对任何 `max_tokens >= 2` 成立，
        // 所以钳制之后不变式依然由构造保证。
        spec.budget_tokens = spec.budget_tokens.min(spec.max_tokens / 2).max(MIN_BUDGET);
    }

    spec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_table_invariant() {
        for spec in TRUST_LEVELS.iter() {
            assert!(
                spec.budget_tokens < spec.max_tokens,
                "第 {} 档（{}）破坏了 budget < max_tokens：{} vs {}",
                spec.level,
                spec.label,
                spec.budget_tokens,
                spec.max_tokens
            );
        }
    }

    #[test]
    fn resolve_defaults_and_rejects_garbage() {
        let default = resolve(Some(DEFAULT_LEVEL), 0);
        assert_eq!(default.level, DEFAULT_LEVEL);
        // None 与越界都回落默认档
        assert_eq!(resolve(None, 0).level, DEFAULT_LEVEL);
        assert_eq!(resolve(Some(0), 0).level, DEFAULT_LEVEL);
        assert_eq!(resolve(Some(9), 0).level, DEFAULT_LEVEL);
        // 合法档位原样解析
        assert_eq!(resolve(Some(1), 0).level, 1);
        assert_eq!(resolve(Some(5), 0).level, 5);
    }

    #[test]
    fn resolve_clamps_and_keeps_invariant() {
        for ceiling in [0u32, 1_024, 4_096, 16_384, 32_768, 100_000] {
            for level in 1..=5u8 {
                let spec = resolve(Some(level), ceiling);
                assert!(
                    spec.budget_tokens < spec.max_tokens,
                    "ceiling={ceiling} level={level} 破坏不变式：{} vs {}",
                    spec.budget_tokens,
                    spec.max_tokens
                );
                if ceiling > 0 {
                    assert!(
                        spec.max_tokens <= ceiling,
                        "ceiling={ceiling} level={level} 没被钳住"
                    );
                }
            }
        }
    }

    #[test]
    fn resolve_top_level_degrades_under_default_ceiling() {
        // 默认上限 32768 下，第 5 档应当退化成与第 4 档等价 —— 这是有意的。
        let l4 = resolve(Some(4), 32_768);
        let l5 = resolve(Some(5), 32_768);
        assert_eq!(l4.max_tokens, l5.max_tokens);
    }

    #[test]
    fn labels_are_non_empty_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for spec in TRUST_LEVELS.iter() {
            assert!(!spec.label.is_empty(), "第 {} 档没有中文名", spec.level);
            assert!(seen.insert(spec.label), "档位名重复：{}", spec.label);
        }
    }
}
