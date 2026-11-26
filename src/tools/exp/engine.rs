//! 经验系统的推荐引擎。移植自经验系统的 `search.js`，逻辑等价。
//!
//! 三步：文本匹配（bigram/unigram Jaccard）→ 匹配行动 → BFS 扩一层 →
//! 收集结论（图路径分 0.7 + 结论自身文本分 0.3）。纯计算，DB 数据由调用方
//! 一次性载入传入，便于单测。

use std::collections::HashSet;

/// 文本 → bigram 集合。
fn bigrams(text: &str) -> HashSet<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut set = HashSet::new();
    for w in chars.windows(2) {
        set.insert(w.iter().collect::<String>());
    }
    set
}

/// 文本 → 单字集合。
fn unigrams(text: &str) -> HashSet<char> {
    text.chars().collect()
}

/// 两个集合的 Jaccard 相似度。
fn set_jaccard<T: Eq + std::hash::Hash>(a: &HashSet<T>, b: &HashSet<T>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.iter().filter(|x| b.contains(x)).count();
    inter as f64 / (a.len() + b.len() - inter) as f64
}

/// bigram 与单字的加权 Jaccard（0.7 / 0.3）。
fn combined_jaccard(query: &str, text: &str) -> f64 {
    if query.is_empty() || text.is_empty() {
        return 0.0;
    }
    let bigram_score = set_jaccard(&bigrams(query), &bigrams(text));
    let unigram_score = set_jaccard(&unigrams(query), &unigrams(text));
    bigram_score * 0.7 + unigram_score * 0.3
}

/// 一条实体的匹配分：标题 1.0 + 描述 0.3 + 标签 0.7，上限 1.0。
pub fn match_score(query: &str, title: &str, description: &str, tags: &[String]) -> f64 {
    let title_score = combined_jaccard(query, title);
    let desc_score = combined_jaccard(query, description) * 0.3;
    let tag_text = tags.join(" ");
    let tag_score = combined_jaccard(query, &tag_text) * 0.7;
    (title_score + desc_score + tag_score).min(1.0)
}

