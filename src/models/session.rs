use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// 当前看哪条分支；NULL = 根分支。
    pub active_branch_id: Option<Uuid>,
    /// 窗口起点：这一轮（1-based）以及更早的，整轮排除；0 = 不排除。
    pub win_from: i32,
    /// 简写终点：起点之后到这一轮（含，1-based）压成简写；再往后保留原文。
    pub win_summarize: i32,
    /// 绑定的 SOP 名；NULL = 纯对话会话。
    pub sop_name: Option<String>,
    /// 当前所在节点 id；NULL = 还没进入流程。
    pub step_id: Option<Uuid>,
}

/// 列表页用的会话条目：在原 `Session` 之上附带聚合出来的展示信息。
///
/// 单独一个 DTO 而不是塞进 `Session`，是因为 `Session` 还被 `get_session`、
/// 创建会话等路径复用 —— 那些路径不需要（也不该为）统计字段付代价。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionListItem {
    #[serde(flatten)]
    pub session: Session,
    /// 分支数。**根分支不建行，所以永远是 1 + 真分叉数**，不是 COUNT 原值。
    pub branch_count: i64,
    /// 会话总 token 消耗 = 四条 usage 字段之和。0 表示「没拿到 usage」，不是「没消耗」。
    pub total_tokens: i64,
    /// 输入侧三个分项（会话内求和）。前端用它们算缓存命中率：
    /// `cache_read / (input + cache_read + cache_creation)`，与 `UsageMeter.vue` 同口径。
    /// 三者全 0 时前端显示 `—`（没发生过输入 ≠ 命中率 0）。
    pub input_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub cache_creation_input_tokens: i64,
    /// 会话内所有调用的输出总量。前端拿它算「输入产出比」= 输出 ÷ 输入侧总量。
    pub output_tokens: i64,
    /// 绑定 SOP 的 `title`（文件里的正经名字）。`sop_name` 为空、或 SOP
    /// 加载失败 / 已被删时为空 —— 前端回落到 `sop_name` 显示。
    #[serde(default)]
    pub sop_title: Option<String>,
    /// 内存态标记，二选一：`running`（loop 在跑，必然已在 live 里）/ `live`
    /// （内存里有这个会话的运行时状态，但没在跑）/ `None`（都没有）。
    /// 纯内存态，不落库，仓储不填 —— 由 API 层按 `RunManager` 现查。
    #[serde(default)]
    pub state: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub session_id: Uuid,
    /// `user` / `assistant` / `scene`。`scene` 只做展示，不进 LLM 对话。
    pub role: String,
    pub content: Vec<serde_json::Value>,
    /// 产生这条消息的流程节点 id（`switch_mode` 节点）。`None` = 不是流程节点产生的。
    ///
    /// 存节点不存模式 id：同一模式可能挂在多个节点上，只有节点区分得出
    /// 「这一次在干什么」。要模式是谁，按它去 `sop.yaml` 反查 `config.mode_id`。
    pub step_id: Option<Uuid>,
    pub model_id: Option<String>,
    pub created_at: DateTime<Utc>,
    /// 生成本条 assistant 消息那**一次** LLM 调用的 token 用量。
    /// 其余 role 恒为 0；provider 没报也是 0（「没拿到」≠「没消耗」）。
    ///
    /// 会话累计 = 这些列按 session_id 求和。口径见
    /// [`crate::models::agent_types::TokenUsage`]：input 与 cache_read 互斥，四者相加才是总消耗。
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub cache_creation_input_tokens: i64,
    // ── 消息标记 + 分支（本次新增）──
    /// 标记：keep / summarize / exclude；NULL = 没标记（等价 keep）。
    pub action: Option<String>,
    /// summarize 生成的简写文本。
    pub summarize_text: Option<String>,
    /// 属于哪条分支；NULL = 根分支。
    pub branch: Option<Uuid>,
}

