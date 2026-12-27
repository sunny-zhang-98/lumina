//! 流程引擎：**无状态推进** + 执行器注册表。
//!
//! 三种节点：`user_talk` / `send_command` / `tool_call`；
//! 连接目标 = `(scene, node)`，`scene` 省略 = 当前 scene，`node` 省略 = 目标 scene 的 entry；
//! `user_talk` 是唯一的安全停点（对话态），用户点卡片才推进；
//! 跨 scene 切换由连接表达，不触发额外收尾动作。

pub mod executor;

use crate::sop::spec::{Next, StepNode, StepType};
use crate::AppState;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

pub use executor::{ExecutorRegistry, StepExecutor};

/// 解析后的下一步：已经带上了确定的目标 scene 和目标节点。
#[derive(Debug, Clone)]
pub struct ResolvedNext {
    pub scene: String,
    pub node: Uuid,
}

impl ResolvedNext {
    pub fn resolve(
        next: &Next,
        current_scene: &str,
        entry_by_scene: &HashMap<String, Uuid>,
    ) -> Option<Self> {
        let scene = next
            .scene
            .clone()
            .unwrap_or_else(|| current_scene.to_string());
        let node = match next.node {
            Some(id) => id,
            None => *entry_by_scene.get(&scene)?,
        };
        Some(Self { scene, node })
    }
}

fn wants_input(step: &StepNode) -> bool {
    step.r#type == StepType::SendCommand
        && step
            .config
            .get("attach_input")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

/// 推进引擎。**只持有注册表** —— 会话状态、进度全在 DB 里。
#[derive(Clone)]
pub struct FlowEngine {
    pub registry: Arc<ExecutorRegistry>,
}

impl FlowEngine {
    pub fn new() -> Self {
        Self {
            registry: Arc::new(ExecutorRegistry::new()),
        }
    }

    async fn sop_of_session(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Option<Arc<crate::sop::LoadedSop>> {
        let name = crate::repositories::session::SessionRepository::sop_name(&state.sea_db, session_id)
            .await
            .ok()
            .flatten()?;
        state.sops.get(&name)
    }

    fn entry_by_scene(sop: &crate::sop::LoadedSop) -> HashMap<String, Uuid> {
        sop.scenes
            .iter()
            .map(|(name, s)| (name.clone(), s.spec.entry))
            .collect()
    }

    /// 当前所在位置：`(scene, step)`。
    pub async fn current(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
    ) -> Result<Option<(String, StepNode)>, String> {
        let Some(sop) = self.sop_of_session(state, session_id).await else {
            return Ok(None);
        };
        let step_id =
            crate::repositories::session::SessionRepository::step_id(&state.sea_db, session_id)
                .await
                .map_err(|e| e.to_string())?;
        if let Some(id) = step_id {
            if let Some(scene_name) = sop.scene_of_step(id) {
                if let Some(scene) = sop.scene(scene_name) {
                    if let Some(step) = scene.spec.steps.iter().find(|s| s.id == id) {
                        return Ok(Some((scene_name.to_string(), step.clone())));
                    }
                }
            }
        }
        let entry_scene = sop.entry_scene();
        let entry = entry_scene.spec.entry;
        let step = entry_scene
            .spec
            .steps
            .iter()
            .find(|s| s.id == entry)
            .cloned()
            .ok_or_else(|| format!("scene `{}` 的 entry 不存在", sop.spec.entry_scene))?;
        Ok(Some((sop.spec.entry_scene.clone(), step)))
    }

    /// 进入某个 scene（人从导航选择）。
    pub async fn enter_scene(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        scene: &str,
    ) -> Result<(), String> {
        let Some(sop) = self.sop_of_session(state, session_id).await else {
            return Err("当前会话没有绑定 SOP".to_string());
        };
        let Some(loaded) = sop.scene(scene) else {
            return Err(format!("scene 不存在: {scene}"));
        };
        let entry = loaded.spec.entry;
        if loaded.spec.steps.iter().all(|s| s.id != entry) {
            return Err(format!("scene `{scene}` 的 entry 不存在"));
        }

        let title = loaded
            .spec
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| scene.to_string());
        let msg = crate::repositories::message::create_scene(
            &state.sea_db,
            session_id,
            entry,
            &title,
        )
        .await
        .map_err(|e| format!("写 scene 记录失败: {e}"))?;
        let _ = state.user_message_tx.send(crate::UserMessageNotice {
            session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        crate::repositories::flow::FrameRepository::commit_position(&state.sea_db, session_id, entry)
            .await
            .map_err(|e| e.to_string())?;
        self.drive(state, session_id, None).await
    }

    /// 用户在 `user_talk` 的退出卡片里选一个目标。
    pub async fn choose_next(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        target: ResolvedNext,
    ) -> Result<(), String> {
        let Some(sop) = self.sop_of_session(state, session_id).await else {
            return Err("当前会话没有绑定 SOP".to_string());
        };
        let Some(scene) = sop.scene(&target.scene) else {
            return Err(format!("scene 不存在: {}", target.scene));
        };
        if scene.spec.steps.iter().all(|s| s.id != target.node) {
            return Err(format!("目标节点不存在: {}", target.node));
        }
        crate::repositories::flow::FrameRepository::commit_position(
            &state.sea_db,
            session_id,
            target.node,
        )
        .await
        .map_err(|e| e.to_string())?;
        self.drive(state, session_id, None).await
    }

    /// 用户在 `send_command(attach_input)` 停点上提交一句话。
    pub async fn submit_input(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        text: String,
    ) -> Result<(), String> {
        let Some((_, cur)) = self.current(state, session_id).await? else {
            return Err("流程没有当前位置".to_string());
        };
        if !wants_input(&cur) {
            return Err("当前节点不需要用户输入".to_string());
        }
        let text = text.trim();
        if text.is_empty() {
            return Err("输入不能为空".to_string());
        }
        self.drive(state, session_id, Some(text.to_string())).await
    }

    async fn broadcast(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        scene: &str,
        step: &StepNode,
        sop: &crate::sop::LoadedSop,
    ) {
        let entry_map = Self::entry_by_scene(sop);
        let mut choices = Vec::new();
        if step.r#type == StepType::UserTalk {
            for next in &step.next {
                let Some(resolved) = ResolvedNext::resolve(next, scene, &entry_map) else {
                    continue;
                };
                let label = sop
                    .scene(&resolved.scene)
                    .and_then(|s| s.spec.steps.iter().find(|n| n.id == resolved.node))
                    .map(|n| n.title.clone())
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| resolved.node.to_string().chars().take(8).collect());
                let ty = sop
                    .scene(&resolved.scene)
                    .and_then(|s| s.spec.steps.iter().find(|n| n.id == resolved.node))
                    .map(|n| n.r#type)
                    .unwrap_or(StepType::UserTalk);
                choices.push(serde_json::json!({
                    "target_scene": resolved.scene,
                    "target_step_id": resolved.node,
                    "label": label,
                    "type": ty,
                    "title": label,
                }));
            }
        }
        let _ = state.flow_state_tx.send((
            session_id,
            serde_json::json!({
                "running": true,
                "scene": scene,
                "current_step": step,
                "choices": choices,
                "error": null,
            }),
        ));
    }

    /// 从当前位置一路推到 `user_talk` / `attach_input` / 无下游。
    pub async fn drive(
        &self,
        state: &Arc<AppState>,
        session_id: Uuid,
        mut input: Option<String>,
    ) -> Result<(), String> {
        loop {
            let Some((scene_name, step)) = self.current(state, session_id).await? else {
                return Err("流程没有当前位置".to_string());
            };
            let Some(sop) = self.sop_of_session(state, session_id).await else {
                return Err("会话没有绑定 SOP".to_string());
            };
            let entry_map = Self::entry_by_scene(&sop);

            if step.r#type == StepType::UserTalk {
                self.broadcast(state, session_id, &scene_name, &step, &sop).await;
                return Ok(());
            }

            let step_input = match (wants_input(&step), input.take()) {
                (true, Some(text)) => serde_json::json!({ "input": text }),
                (true, None) => {
                    self.broadcast(state, session_id, &scene_name, &step, &sop).await;
                    return Ok(());
                }
                (false, _) => serde_json::Value::Null,
            };

            let Some(ex) = self.registry.get(step.r#type) else {
                return Err(format!("没有注册执行器: {:?}", step.r#type));
            };
            let nexts = ex
                .execute(state, session_id, &scene_name, &step, &step_input)
                .await?;

            let Some(first) = nexts.first() else {
                let _ = state
                    .flow_state_tx
                    .send((session_id, serde_json::json!({ "running": false })));
                return Ok(());
            };
            let Some(resolved) = ResolvedNext::resolve(first, &scene_name, &entry_map) else {
                return Err("连线目标无法解析".to_string());
            };

            crate::repositories::flow::FrameRepository::commit_position(
                &state.sea_db,
                session_id,
                resolved.node,
            )
            .await
            .map_err(|e| e.to_string())?;

            let _ = state.flow_state_tx.send((
                session_id,
                serde_json::json!({
                    "running": true,
                    "scene": resolved.scene,
                    "current_step_id": resolved.node,
                }),
            ));
        }
    }
}

impl Default for FlowEngine {
    fn default() -> Self {
        Self::new()
    }
}
