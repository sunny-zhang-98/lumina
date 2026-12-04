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
    ///
    /// **只切模式 + 写一条自己的切换消息**，不负责分段。以前它顺带写 `scene`，
    /// 于是「想分一段」就必须顺手切个模式，两件事被绑死。现在分成两个节点。
    SwitchMode,
    /// 开新场景段：写一条 `scene` 记录，**不切模式**。
    ///
    /// `scene` 记录是消息列表的分隔线，也是 prune 的分段边界（一段 = 最后一条
    /// `scene` 之后的全部消息）。把它独立出来，流程作者才能「只分段、不动权限」。
    Scene,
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
    pub fn parse(s: &str) -> Option<StepType> {
        match s {
            "switch_mode" => Some(StepType::SwitchMode),
            "scene" => Some(StepType::Scene),
            "send_command" => Some(StepType::SendCommand),
            "user_talk" => Some(StepType::UserTalk),
            "prune" => Some(StepType::Prune),
            "tool_call" => Some(StepType::ToolCall),
            _ => None,
        }
    }

    /// 存回 `sop.yaml` / `flow_steps.type` 的字符串。必须与 `parse` 严格互逆。
    pub fn as_str(self) -> &'static str {
        match self {
            StepType::SwitchMode => "switch_mode",
            StepType::Scene => "scene",
            StepType::SendCommand => "send_command",
            StepType::UserTalk => "user_talk",
            StepType::Prune => "prune",
            StepType::ToolCall => "tool_call",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 六个类型必须能和字符串互相还原 —— 漏一个就是「文件里写得出来、
    /// 加载时认不出来」，而这类错误在运行期只表现为「未知节点类型」。
    #[test]
    fn parse_and_as_str_round_trip() {
        const ALL: [StepType; 6] = [
            StepType::SwitchMode,
            StepType::Scene,
            StepType::SendCommand,
            StepType::UserTalk,
            StepType::Prune,
            StepType::ToolCall,
        ];
        for ty in ALL {
            assert_eq!(
                StepType::parse(ty.as_str()),
                Some(ty),
                "{} 没能还原",
                ty.as_str()
            );
        }
        assert_eq!(StepType::parse("nope"), None);
    }

    /// `scene` 与 `switch_mode` 是两个不同的节点类型 —— 这条钉住它们被分开这件事。
    #[test]
    fn scene_is_not_switch_mode() {
        assert_ne!(StepType::parse("scene"), StepType::parse("switch_mode"));
        assert_eq!(StepType::parse("scene"), Some(StepType::Scene));
    }
}
