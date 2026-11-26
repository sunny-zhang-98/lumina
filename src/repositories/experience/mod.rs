//! 经验系统的数据访问层。
//!
//! 表名都带 `exp_` 前缀，避开主系统的 `sessions` 等表。主键是自增 `int`。
//! 全层走 SeaORM：一张表（或一组表）一个子模块，业务查询直接挂在实体模块里，
//! 不另设 repository 抽象。
//!
//! - [`conclusion`]：结论主表 + 标签（结论直接挂目标）
//! - [`goal`] / [`idea`]：目标 / 灵感
//! - [`dag`]：DAG 防环纯算法
//! - [`tag`]：共享标签表

pub mod capital;
pub mod conclusion;
pub mod dag;
pub mod goal;
pub mod idea;
pub mod tag;
