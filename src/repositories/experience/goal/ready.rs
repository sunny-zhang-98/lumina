//! 目标「就绪」判定（纯算法，与 DB 无关，可单测）。
//!
//! 一个目标「现在可以动手」必须同时满足：
//!
//! 1. 状态是 `open` / `doing`（`done` / `dropped` 不参与）
//! 2. 它的**直接子目标全部 `done`**（没有子目标视为满足）
//! 3. 它自己的依赖全部 `done`
//! 4. 它**祖先链**上的目标，依赖也全部 `done`（否则父目标被卡死，做了也白做）
//!
//! 第 2 条就是「隐式依赖」：父目标依赖它的所有子目标，不需要写进 `exp_goal_deps`。
//! 子目标全完成、只差把父目标自己的状态翻成 `done` 的那种，标 `finish_only`（收尾项）。
//!
//! **`dropped` 与 `done` 等价**：放弃了的目标算「结了」，既不挡别人的依赖，也不挡父目标。

use serde::Serialize;
use std::collections::HashMap;

/// 判定只需要这三个字段（`goal::list` 结果的最小投影）。
#[derive(Clone, Debug)]
pub struct GoalLite {
    pub id: i32,
    pub parent_id: Option<i32>,
    pub status: String,
}

/// 可执行项。
#[derive(Clone, Debug, Serialize)]
pub struct ReadyItem {
    pub id: i32,
    /// true = 子目标已全完成，只剩把它自己的状态翻成 `done`
    pub finish_only: bool,
    /// 祖先链（从顶到父，不含自身）
    pub ancestors: Vec<i32>,
}

/// 被阻塞项：缺什么一并给出，好在前端列出来。
#[derive(Clone, Debug, Serialize)]
pub struct BlockedItem {
    pub id: i32,
    /// 还没完成的前置依赖（自身 + 祖先链上的）
    pub missing_deps: Vec<i32>,
    /// 还没完成的直接子目标
    pub pending_children: Vec<i32>,
    /// 祖先链（从顶到父，不含自身）
    pub ancestors: Vec<i32>,
}

/// 一次全量判定的结果。
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub ready: Vec<ReadyItem>,
    pub blocked: Vec<BlockedItem>,
}

/// 只有这两个状态才可能「可执行」。
fn is_active(status: &str) -> bool {
    status == "open" || status == "doing"
}

/// 全量判定。`edges` 语义同 `dag.rs`：`(goal, depends_on)`。
pub fn compute(goals: &[GoalLite], edges: &[(i32, i32)]) -> Report {
    let by_id: HashMap<i32, &GoalLite> = goals.iter().map(|g| (g.id, g)).collect();

    // 父 → 直接子目标（只收父存在的边）
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for g in goals {
        if let Some(p) = g.parent_id {
            children.entry(p).or_default().push(g.id);
        }
    }
    // goal → 它依赖谁
    let mut deps: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(g, d) in edges {
        deps.entry(g).or_default().push(d);
    }

    // done 与 dropped 对齐：放弃的目标跟完成一样算「结了」，不再挡依赖 / 挡父目标
    let done = |id: i32| -> bool { by_id.get(&id).is_some_and(|g| g.status == "done" || g.status == "dropped") };

    // 祖先链，从顶到父（不含自身）。parent 成环时靠计数兜底退出。
    let ancestors_of = |id: i32| -> Vec<i32> {
        let mut out = Vec::new();
        let mut cur = by_id.get(&id).and_then(|g| g.parent_id);
        let mut guard = goals.len() + 1;
        while let Some(c) = cur {
            if guard == 0 {
                break;
            }
            guard -= 1;
            let Some(g) = by_id.get(&c) else { break };
            out.push(g.id);
            cur = g.parent_id;
        }
        out.reverse();
        out
    };

    let mut ready = Vec::new();
    let mut blocked = Vec::new();

    for g in goals {
        if !is_active(&g.status) {
            continue;
        }
        let anc = ancestors_of(g.id);

        // 自身 + 祖先链的未完成依赖（去重，保持发现顺序）
        let mut missing_deps: Vec<i32> = Vec::new();
        for id in std::iter::once(g.id).chain(anc.iter().copied()) {
            for &d in deps.get(&id).into_iter().flatten() {
                if !done(d) && !missing_deps.contains(&d) {
                    missing_deps.push(d);
                }
            }
        }

        // 直接子目标还没做完的
        let kids = children.get(&g.id);
        let pending_children: Vec<i32> = kids
            .into_iter()
            .flatten()
            .copied()
            .filter(|&c| !done(c))
            .collect();

        if missing_deps.is_empty() && pending_children.is_empty() {
            ready.push(ReadyItem {
                id: g.id,
                finish_only: kids.is_some_and(|c| !c.is_empty()),
                ancestors: anc,
            });
        } else {
            blocked.push(BlockedItem {
                id: g.id,
                missing_deps,
                pending_children,
                ancestors: anc,
            });
        }
    }

    Report { ready, blocked }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(id: i32, parent: Option<i32>, status: &str) -> GoalLite {
        GoalLite {
            id,
            parent_id: parent,
            status: status.to_string(),
        }
    }

    fn ready_ids(r: &Report) -> Vec<i32> {
        let mut v: Vec<i32> = r.ready.iter().map(|i| i.id).collect();
        v.sort();
        v
    }

    #[test]
    fn lone_goal_is_ready() {
        let r = compute(&[g(1, None, "open")], &[]);
        assert_eq!(ready_ids(&r), vec![1]);
        assert!(!r.ready[0].finish_only);
    }

    #[test]
    fn done_and_dropped_excluded() {
        let r = compute(&[g(1, None, "done"), g(2, None, "dropped")], &[]);
        assert!(r.ready.is_empty());
        assert!(r.blocked.is_empty());
    }

    #[test]
    fn dropped_dep_counts_as_settled() {
        // 2 依赖 1，但 1 已放弃 → 2 可执行
        let r = compute(&[g(1, None, "dropped"), g(2, None, "open")], &[(2, 1)]);
        assert_eq!(ready_ids(&r), vec![2]);
    }

    #[test]
    fn dropped_child_counts_as_settled() {
        // 2 是 1 的子目标，2 已放弃 → 1 变收尾项
        let r = compute(&[g(1, None, "open"), g(2, Some(1), "dropped")], &[]);
        assert_eq!(ready_ids(&r), vec![1]);
        assert!(r.ready.iter().any(|i| i.id == 1 && i.finish_only));
    }

    #[test]
    fn dropped_ancestor_dep_counts_as_settled() {
        // 3 是 1 的子目标；1 依赖 9，9 已放弃 → 3 可执行
        let r = compute(
            &[g(1, None, "open"), g(3, Some(1), "open"), g(9, None, "dropped")],
            &[(1, 9)],
        );
        assert_eq!(ready_ids(&r), vec![3]);
    }

    #[test]
    fn unmet_dep_blocks() {
        // 2 依赖 1
        let r = compute(&[g(1, None, "open"), g(2, None, "open")], &[(2, 1)]);
        assert_eq!(ready_ids(&r), vec![1]);
        assert_eq!(r.blocked.len(), 1);
        assert_eq!(r.blocked[0].id, 2);
        assert_eq!(r.blocked[0].missing_deps, vec![1]);
    }

    #[test]
    fn done_dep_unblocks() {
        let r = compute(&[g(1, None, "done"), g(2, None, "open")], &[(2, 1)]);
        assert_eq!(ready_ids(&r), vec![2]);
    }

    #[test]
    fn parent_waits_for_children() {
        // 2、3 是 1 的子目标
        let r = compute(
            &[g(1, None, "open"), g(2, Some(1), "open"), g(3, Some(1), "done")],
            &[],
        );
        assert_eq!(ready_ids(&r), vec![2]);
        let b = r.blocked.iter().find(|b| b.id == 1).unwrap();
        assert_eq!(b.pending_children, vec![2]);
    }

    #[test]
    fn parent_all_children_done_is_finish_only() {
        let r = compute(
            &[g(1, None, "open"), g(2, Some(1), "done"), g(3, Some(1), "done")],
            &[],
        );
        assert_eq!(ready_ids(&r), vec![1]);
        assert!(r.ready.iter().any(|i| i.id == 1 && i.finish_only));
    }

    #[test]
    fn ancestor_dep_blocks_descendant() {
        // 3 是 1 的子目标；1 依赖 9（未完成）→ 3 也不能动手
        let r = compute(
            &[g(1, None, "open"), g(3, Some(1), "open"), g(9, None, "doing")],
            &[(1, 9)],
        );
        assert_eq!(ready_ids(&r), vec![9]);
        let b = r.blocked.iter().find(|b| b.id == 3).unwrap();
        assert_eq!(b.missing_deps, vec![9]);
    }

    #[test]
    fn deepest_leaf_ready_via_chain() {
        // 1 ← 2 ← 3（嵌套），1 依赖 4（done）→ 3 可执行
        let r = compute(
            &[
                g(1, None, "open"),
                g(2, Some(1), "open"),
                g(3, Some(2), "open"),
                g(4, None, "done"),
            ],
            &[(1, 4)],
        );
        assert_eq!(ready_ids(&r), vec![3]);
        assert_eq!(r.ready[0].ancestors, vec![1, 2]);
    }

    #[test]
    fn ancestor_chain_cycle_terminates() {
        // 坏的父子环（1↔2）不能死循环
        let r = compute(&[g(1, Some(2), "open"), g(2, Some(1), "open")], &[]);
        assert_eq!(r.ready.len() + r.blocked.len(), 2);
    }
}
