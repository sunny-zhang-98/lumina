//! 一轮对话的配置视图：角色配置、工作模式、裁决表。
//!
//! [`RoundPolicy::load`] **每轮都要调一次**，不能挪出循环。工作模式会在会话
//! 中途被切换，「切完立即生效」是这个设计的全部意义。

use crate::models::agent_types::{ModeConfig, SopConfig};
use crate::tools::ToolRegistry;
use sea_orm::EntityTrait;
use serde_json::Value;
use uuid::Uuid;

use super::env::RunEnv;

/// 会话行的运行时开关，一次查询取回。
///
/// 走 entity 而非 `Session` DTO：DTO 里没有 `mode_id` / `state_selection`。
pub struct SessionSnapshot {
    /// 优先级：`RunSpec` 已解析的 > 库里现读。
    pub sop_name: Option<String>,
    /// `None` = 跟随角色默认。
    pub mode_id: Option<Uuid>,
    /// `None` = 跟随角色默认。
    pub state_selection: Option<Vec<String>>,
}

impl SessionSnapshot {
    pub async fn load(env: &RunEnv) -> Self {
        // 读失败当作「什么都没设」：走角色默认，是安全的一侧。
        let row = crate::repositories::session::entity::Entity::find_by_id(env.spec.session_id)
            .one(&env.state.sea_db)
            .await
            .ok()
            .flatten();

        Self {
            sop_name: env
                .spec
                .sop_name
                .clone()
                .or_else(|| row.as_ref().and_then(|s| s.sop_name.clone())),
            mode_id: row.as_ref().and_then(|s| s.mode_id),
            state_selection: row
                .as_ref()
                .and_then(|s| s.state_selection.clone())
                .and_then(|v| serde_json::from_value(v).ok()),
        }
    }

    /// 会话覆盖优先，没有就用角色默认。
    pub fn state_selection(&self, role: &Option<SopConfig>) -> Vec<String> {
        self.state_selection
            .clone()
            .unwrap_or_else(|| role_states(role))
    }
}

fn role_states(sop_config: &Option<SopConfig>) -> Vec<String> {
    sop_config
        .as_ref()
        .map(|c| c.state_selection.clone())
        .unwrap_or_default()
}

/// 一轮对话的配置视图。
///
/// `role` 只用于**下发**（tools 数组、system prompt）；`effective` 只用于
/// **裁决**（白名单 + 策略链），角色叠加工作模式，同名以模式为准。
pub struct RoundPolicy<'a> {
    pub role: &'a Option<SopConfig>,
    pub effective: Option<SopConfig>,
    /// 本轮生效的工作模式。`None` = 会话没有模式。
    ///
    /// 单独留一份是因为 `effective` 是**合并后**的放行表（模式 + 角色的工具
    /// 混在一起，分不出谁是谁），而 `flow.get_mode` 要如实报「当前模式是什么、
    /// 它额外放行了哪些」—— 合并后的表回答不了。
    pub mode: Option<ModeConfig>,
}

impl<'a> RoundPolicy<'a> {
    /// **每轮调一次，不要缓存。** `effective` 每轮重建、绝不写回 `role`。
    pub fn load(env: &'a RunEnv, snap: &SessionSnapshot) -> Self {
        let mode = load_mode(
            &env.state.sops,
            snap.sop_name.as_deref(),
            snap.mode_id,
            &env.spec.sop_config,
        );
        let effective = merged(&env.spec.sop_config, mode.as_ref());
        Self { role: &env.spec.sop_config, effective, mode }
    }
}

/// 模型能看见哪些工具，只在这里决定。
///
/// 白名单照旧；角色开了元工具再追加 —— 它们不在白名单里，靠开关决定。
pub fn tool_list(registry: &ToolRegistry, sop_config: &Option<SopConfig>) -> Vec<Value> {
    let mut out = match sop_config {
        Some(config) => registry.to_anthropic_tools_filtered(&config.tool_auto_run),
        None => registry.to_anthropic_tools(),
    };
    let meta = crate::tools::meta::api_names(sop_config.as_ref());
    if !meta.is_empty() {
        out.extend(registry.to_anthropic_tools_filtered(&meta));
    }
    out
}

/// 返回副本而非就地改：写回会让上一轮模式的工具残留。
///
/// 只给裁决用；下发永远用原始角色配置 —— 模式里的工具靠 `tool.list` 被发现、
/// 按名字调用。
fn merged(sop_config: &Option<SopConfig>, mode: Option<&ModeConfig>) -> Option<SopConfig> {
    let mut config = sop_config.clone();
    if let (Some(c), Some(m)) = (config.as_mut(), mode) {
        c.merge_mode(m);
    }
    config
}

/// 从 SOP 定义组装工作模式的运行时形态。**不查库** —— `sop_name` / `mode_id`
/// 由调用方从 [`SessionSnapshot`] 传入。
///
/// 读不到就返回 `None`，那时策略一律拒绝，是安全的一侧。
fn load_mode(
    sops: &crate::sop::SopRegistry,
    sop_name: Option<&str>,
    session_mode_id: Option<Uuid>,
    sop_config: &Option<SopConfig>,
) -> Option<ModeConfig> {
    // 会话级覆盖优先，没有就用角色的默认模式。
    let mode_id = session_mode_id.or_else(|| sop_config.as_ref().and_then(|c| c.mode_id))?;

    // 模式定义来自会话绑定的那份 SOP，不查 `work_modes` 表。
    let sop = sops.get(sop_name?)?;
    let mode = sop.spec.modes.get(&mode_id)?;

    // 策略链：模式里只写策略名，脚本到顶层 `policies` 库里查。
    let mut tool_policies: std::collections::HashMap<String, crate::agent::policy::Chains> =
        Default::default();
    for (tool, names) in &mode.policies {
        let mut chains = crate::agent::policy::Chains::default();
        for name in names {
            let Some(def) = sop.spec.policies.get(name) else {
                // 名字拼错在校验期已拦；运行期兜底跳过，不让整轮跑挂。
                continue;
            };
            let p = crate::agent::policy::Policy {
                name: if def.name.is_empty() { name.clone() } else { def.name.clone() },
                tool: def.tool.clone(),
                kind: def.kind.clone(),
                script: def.script.clone(),
            };
            match def.kind.as_str() {
                "blacklist" => chains.blacklist.push(p),
                "whitelist" => chains.whitelist.push(p),
                _ => {}
            }
        }
        tool_policies.insert(tool.clone(), chains);
    }

    // danger 只来自本 SOP 文件，不叠加数据库 —— 策略只有 `sop.yaml` 一个真源。
    // 按策略自身的 `tool` 匹配，不需要在模式里绑定。
    let mut global_danger: Vec<crate::agent::policy::Policy> = Vec::new();

    for (key, def) in &sop.spec.policies {
        if def.kind != "danger" {
            continue;
        }
        global_danger.push(crate::agent::policy::Policy {
            name: if def.name.is_empty() { key.clone() } else { def.name.clone() },
            tool: def.tool.clone(),
            kind: def.kind.clone(),
            script: def.script.clone(),
        });
    }

    Some(ModeConfig {
        name: mode.name.clone(),
        // spec 里是保序的 `IndexMap`，运行时只做查表，转成 `HashMap` 即可。
        tool_auto_run: mode.auto_run.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        tool_policies,
        global_danger,
    })
}
