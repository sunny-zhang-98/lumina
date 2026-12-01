//! 流程（flow）域的类型定义。
//!
//! **结构体统一用 SeaORM 实体**（`repositories::flow::entity`）当 DTO，不再另建一套。
//! 这里只放不属于表结构的纯类型：节点类型枚举 `StepType`。
//!
//! 数据访问全量走 SeaORM（见 README 的硬性规定）。

use serde::{Deserialize, Serialize};

/// 节点类型。字符串存 DB，`StepType::parse` 反解析。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepType {
    /// 切换会话的工作模式（放行策略）。
    ///
    /// 之前叫 `switch_role` —— 那时角色是会话级可切的东西。角色即流之后，
    /// 会话里的角色锁死了，能切的只有「用哪套放行策略」，于是换成这个。
    SwitchMode,
    /// 发一条指令并跑完一轮消息循环
    SendCommand,
    /// 用户对话：推下游卡片，等用户点选
    UserTalk,
    /// 清理当前场景段：把最后一条 `scene` 之后、未打标记的消息全部标成「删除」。
    ///
    /// 只标 `action='exclude'`，**不动物理数据**。已经标过 `keep` 的（自保持消息）
    /// 不会被碰 —— 所以「摘要节点产出保持消息 + 本节点收尾」是一个天然的组合。
    Prune,
    /// 直接调一个工具：固定参数、不问审批、不起 LLM 循环，结果落一条消息后往下推进。
    ///
    /// 与 `send_command` 的分水岭：后者要跑一整轮消息循环（有 LLM、有工具、有 token），
    /// 本节点只是「按流程规定机械地跑一次工具」，确定性、可预期、不花钱。
    ToolCall,
}

impl StepType {
    pub fn as_str(&self) -> &'static str {
        match self {
            StepType::SwitchMode => "switch_mode",
            StepType::SendCommand => "send_command",
            StepType::UserTalk => "user_talk",
            StepType::Prune => "prune",
            StepType::ToolCall => "tool_call",
        }
    }

    pub fn parse(s: &str) -> Option<StepType> {
        match s {
            "switch_mode" => Some(StepType::SwitchMode),
            "send_command" => Some(StepType::SendCommand),
            "user_talk" => Some(StepType::UserTalk),
            "prune" => Some(StepType::Prune),
            "tool_call" => Some(StepType::ToolCall),
            _ => None,
        }
    }
}
