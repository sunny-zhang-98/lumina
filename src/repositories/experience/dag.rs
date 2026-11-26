//! DAG 防环检测（纯算法，与 DB 无关，可单测）。
//!
//! 依赖边语义：`goal_id` 依赖 `depends_on_id`（`goal_id → depends_on_id`）。
//! 插入边 `(goal, depends_on)` 前，若 `depends_on` 的依赖链里已能到达 `goal`，
//! 则新边会让图成环，拒绝。

use std::collections::{HashMap, HashSet};

/// 邻接表：`goal_id -> 它依赖的 depends_on_id 列表`。
pub type Edges = HashMap<i32, Vec<i32>>;

/// 从边集合构造邻接表。
pub fn build_adj(edges: &[(i32, i32)]) -> Edges {
    let mut adj: Edges = HashMap::new();
    for &(goal, dep) in edges {
        adj.entry(goal).or_default().push(dep);
    }
    adj
}

/// 判断从 `start` 出发，沿依赖边能否到达 `target`。
fn reaches(adj: &Edges, start: i32, target: i32) -> bool {
    let mut stack = vec![start];
    let mut seen = HashSet::new();
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        if !seen.insert(node) {
            continue;
        }
        if let Some(nexts) = adj.get(&node) {
            stack.extend(nexts.iter().copied());
        }
    }
    false
}

/// 插入边 `(goal, depends_on)` 是否会成环。
///
/// 成环条件：`depends_on` 沿依赖链已能到达 `goal`（加上新边即构成回路）；
/// 或 `goal == depends_on`（自指）。
pub fn would_cycle(edges: &[(i32, i32)], goal: i32, depends_on: i32) -> bool {
    if goal == depends_on {
        return true;
    }
    let adj = build_adj(edges);
    reaches(&adj, depends_on, goal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_loop_is_cycle() {
        assert!(would_cycle(&[], 1, 1));
    }

    #[test]
    fn simple_chain_ok() {
        // 2 依赖 1：2 -> 1
        assert!(!would_cycle(&[(2, 1)], 3, 2));
    }

    #[test]
    fn direct_cycle_detected() {
        // 已有 2 -> 1，再加 1 -> 2 会成环
        assert!(would_cycle(&[(2, 1)], 1, 2));
    }

    #[test]
    fn indirect_cycle_detected() {
        // 已有 3 -> 2 -> 1，再加 1 -> 3 会成环
        assert!(would_cycle(&[(3, 2), (2, 1)], 1, 3));
    }

    #[test]
    fn diamond_no_cycle() {
        // 4 -> 2, 4 -> 3, 2 -> 1, 3 -> 1；再加 3 -> 2 不成环
        assert!(!would_cycle(&[(4, 2), (4, 3), (2, 1), (3, 1)], 3, 2));
    }
}
