//! 场景运行时配置：把「SOP + 场景」摊成 `SopConfig`。
//!
//! 从 `main.rs` 搬进来 —— 它是 agent 领域的知识（裁决链怎么拼、danger 是全局的），
//! 不该住在入口文件里。
//!
//! # 干什么
//!
//! - `tool_auto_run`：场景能力快照里每个工具的 `auto_run`（授权表）
//! - `tool_policies`：blacklist / whitelist 链，**只**来自场景引用（场景 → 策略名）
//! - `global_danger`：**全部** `kind=danger` 的策略，与场景无关、不需要被场景引用
//!
//! # 不干什么
//!
//! - 场景 persona（场景人物设定）**不**拼进系统提示词，由 `flow.get_scene`
//!   返回给模型（见 `tools/meta/get_scene.rs`）。

use crate::agent::policy::{Chains, Policy};
use crate::sop::PolicyKind;
use crate::AppState;
use std::collections::HashMap;

/// 从 SOP 的某个场景构造运行时配置。
///
/// scene 的能力 = 继承展开后的工具引用 + 策略引用。
/// system_prompt 只含 SOP 自身的人格，不含场景 persona。
///
/// 等价于把「栈」当作一次隐式的 `extends` 展开：栈底先，栈顶后。
pub(crate) fn build(
    state: &AppState,
    name: &str,
    scene: &str,
) -> Option<crate::models::agent_types::SopConfig> {
    build_stack(state, name, &[scene.to_string()])
}

/// 场景栈版本：栈上每个场景的能力叠加（底 → 顶，同名工具上层覆盖）。
///
/// `stack` 为空 = 没有场景能力（只剩 SOP 级的东西）。
pub(crate) fn build_stack(
    state: &AppState,
    name: &str,
    stack: &[String],
) -> Option<crate::models::agent_types::SopConfig> {
    use crate::models::agent_types::SopConfig;

    let sop = state.sops.get(name)?;
    let scenes = sop.scenes_map();
    let cap = crate::sop::scene_stack::merge_scene_stack(stack, &scenes);

    let system_prompt = sop.spec.prompt.layout.clone();

    let mut tool_auto_run: HashMap<String, bool> = HashMap::new();
    for (tool, grant) in &cap.tools {
        tool_auto_run.insert(tool.clone(), grant.auto_run);
    }

    let mut tool_policies: HashMap<String, Chains> = HashMap::new();
    let mut global_danger: Vec<Policy> = Vec::new();

    // 工具声明的资源字段：内置工具 / lua 工具都从 `ToolDef.resources` 来。
    let mut tool_resources: HashMap<String, Vec<crate::sop::spec::ResourceDecl>> = HashMap::new();
    for (tool_name, _) in &cap.tools {
        if let Some(t) = state.registry.get(tool_name) {
            let def = t.def();
            if !def.resources.is_empty() {
                tool_resources.insert(tool_name.clone(), def.resources.clone());
            }
        }
    }
    let resources = cap.resources.clone();

    /// 非 danger 策略才按场景引用走（danger 是全局的，不能由场景引用）。
    fn policy_to_chain(
        key: &str,
        def: &crate::sop::PolicySpec,
        tool_policies: &mut HashMap<String, Chains>,
    ) {
        let p = Policy {
            name: if def.chinese_name.trim().is_empty() {
                key.to_string()
            } else {
                def.chinese_name.clone()
            },
            tool: def.tool.clone(),
            kind: match def.kind {
                PolicyKind::Danger => "danger",
                PolicyKind::Blacklist => "blacklist",
                PolicyKind::Whitelist => "whitelist",
            }
            .to_string(),
            script: def.script.clone(),
        };
        match def.kind {
            PolicyKind::Danger => {
                eprintln!("⚠️ 策略 `{key}` 是 danger，场景不能引用，已忽略");
            }
            PolicyKind::Blacklist => tool_policies
                .entry(def.tool.clone())
                .or_default()
                .blacklist
                .push(p),
            PolicyKind::Whitelist => tool_policies
                .entry(def.tool.clone())
                .or_default()
                .whitelist
                .push(p),
        }
    }

    // danger 是全局的：本 SOP 里所有 `kind=danger` 的策略都参与裁决，与场景无关、
    // 不需要（也不能）被场景引用。按策略自身的 `tool` 字段匹配当前工具。
    for (key, def) in &sop.policies {
        if def.kind == PolicyKind::Danger {
            global_danger.push(Policy {
                name: if def.chinese_name.trim().is_empty() {
                    key.clone()
                } else {
                    def.chinese_name.clone()
                },
                tool: def.tool.clone(),
                kind: "danger".to_string(),
                script: def.script.clone(),
            });
        }
    }

    // 场景直接引用的策略（blacklist / whitelist）
    for pname in &cap.policies {
        if let Some(def) = sop.policies.get(pname) {
            policy_to_chain(pname, def, &mut tool_policies);
        }
    }
    // 工具绑定的策略（blacklist / whitelist）
    for grant in cap.tools.values() {
        for pname in &grant.policies {
            if let Some(def) = sop.policies.get(pname) {
                policy_to_chain(pname, def, &mut tool_policies);
            }
        }
    }

    Some(SopConfig {
        system_prompt,
        tool_auto_run,
        tool_policies,
        global_danger,
        resources,
        resource_default: cap
            .resource_default
            .unwrap_or(crate::sop::spec::ResourceMode::Ask),
        tool_resources,
        default_model_id: sop.spec.default_model.clone(),
        meta_tools: sop.spec.meta_tools,
        enable_invoke: sop.spec.enable_invoke,
        enable_request: sop.spec.enable_request,
    })
}
