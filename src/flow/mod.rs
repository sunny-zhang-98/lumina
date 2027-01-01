//! 流程引擎：**无状态推进** + 执行器注册表。
//!
//! 三种节点：`user_talk` / `send_command` / `tool_call`；
//! 连接目标 = `(scene, node)`，`scene` 省略 = 当前 scene，`node` 省略 = 目标 scene 的 entry；
//! `user_talk` 是唯一的安全停点（对话态），用户点卡片才推进；
//! 跨 scene 切换由连接表达，不触发额外收尾动作。

pub mod executor;

use crate::agent::hub::SessionLive;
use crate::repositories::flow::FrameRepository;
use crate::repositories::message;
use crate::repositories::session::SessionRepository;
use crate::sop::LoadedSop;
use crate::util::{require_str, trim_opt};
use crate::AppState;
use crate::sop::spec::{Next, StepNode, StepType};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

pub use executor::{ExecutorRegistry, StepExecutor};

/// 场景栈操作种类。API `POST /api/flows/scene` 的 `op` 字段。
///
/// 四种语义只有「怎么改栈」不同，改完的收尾（写 scene 记录、落位置、播报
/// `flow.get_scene`、推进流程）是同一套 —— 所以只有一个入口 `scene_op`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneOp {
    /// 压入（当前场景留在栈里，能力叠加）
    Push,
    /// 弹出栈顶，回到上一层
    Pop,
    /// 替换栈顶
    Replace,
    /// 清空栈只留这个场景
    Reset,
    /// 弹到这个场景：把它上方的层全弹掉，它成为栈顶
    #[serde(rename = "pop_to")]
    PopTo,
}

impl SceneOp {
    pub fn name(self) -> &'static str {
        match self {
            SceneOp::Push => "push",
            SceneOp::Pop => "pop",
            SceneOp::Replace => "replace",
            SceneOp::Reset => "reset",
            SceneOp::PopTo => "pop_to",
        }
    }
}

/// 把 `Next.op` 里存的字符串还原成 `SceneOp`。手画连线 / 未知值 → `None`。
pub fn parse_op(op: Option<&str>) -> Option<SceneOp> {
    match op {
        Some("push") => Some(SceneOp::Push),
        Some("replace") => Some(SceneOp::Replace),
        Some("reset") => Some(SceneOp::Reset),
        _ => None,
    }
}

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

pub fn wants_input(step: &StepNode) -> bool {
    step.r#type == StepType::SendCommand
        && step
            .config
            .get("attach_input")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

pub fn entry_by_scene(sop: &LoadedSop) -> HashMap<String, Uuid> {
    sop.scenes
        .iter()
        .map(|(name, s)| (name.clone(), s.spec.entry))
        .collect()
}

/// `user_talk` 节点的退出卡片列表。非 `user_talk` 返回空。
pub fn step_choices(scene: &str, step: &StepNode, sop: &LoadedSop) -> Vec<serde_json::Value> {
    if step.r#type != StepType::UserTalk {
        return Vec::new();
    }
    let entry_map = entry_by_scene(sop);
    step.next
        .iter()
        .enumerate()
        .filter_map(|(i, next)| {
            let resolved = ResolvedNext::resolve(next, scene, &entry_map)?;
            let label = sop.step_title(resolved.node);
            let ty = sop
                .step_in(&resolved.scene, resolved.node)
                .map(|n| n.r#type)
                .unwrap_or(StepType::UserTalk);
            Some(serde_json::json!({
                "target_scene": resolved.scene,
                "target_step_id": resolved.node,
                "label": label,
                "type": ty,
                "title": label,
                "op": next.op,
                "next_index": i,
            }))
        })
        .collect()
}

/// 按 `step_id` 反查它所在的 `(scene, step)`。找不到返回 `None`。
fn locate_by_step(sop: &LoadedSop, id: Uuid) -> Option<(String, StepNode)> {
    let (scene_name, step) = sop.locate_step(id)?;
    Some((scene_name, step.clone()))
}

impl SessionLive {
    /// 本会话当前活跃分支（`None` = 没有）。
    async fn branch(&self) -> Option<Uuid> {
        SessionRepository::active_branch(&self.app().sea_db, self.session_id)
            .await
            .ok()
            .flatten()
    }

    /// 本会话绑定的 SOP。名字从 `self.sop_name` 读（load 时已从库读齐）。
    fn sop(&self) -> Option<Arc<LoadedSop>> {
        let name = self.sop_name.read().unwrap().clone()?;
        self.app().sops.get(&name)
    }

    /// 当前所在位置：`(scene, step)`。空场景的 step 是 `None`。
    ///
    /// 位置优先按 `step_id` 反查 scene；空场景没有节点 → 用当前分支历史里
    /// 最后一条 scene 记录定位 scene（无状态，不落表）。
    pub async fn current(&self) -> Result<Option<(String, Option<StepNode>)>, String> {
        let Some(sop) = self.sop() else {
            return Ok(None);
        };
        let step_id =
            SessionRepository::step_id(&self.app().sea_db, self.session_id)
                .await
                .map_err(|e| e.to_string())?;
        if let Some((scene_name, step)) = step_id.and_then(|id| locate_by_step(&sop, id)) {
            return Ok(Some((scene_name, Some(step))));
        }
        // 位置指向的节点不在 scene 里（scene 被改成空 / 删了节点）：退回入口。
        // 没有可用节点：先看当前分支最后进的是哪个 scene（空场景靠它定位）。
        let branch = self.branch().await;
        if let Ok(Some(key)) =
            message::last_scene_key(&self.app().sea_db, self.session_id, branch)
                .await
        {
            if let Some(scene) = sop.scene(&key) {
                if scene.spec.steps.is_empty() {
                    return Ok(Some((key, None)));
                }
            }
        }
        let entry_scene = sop.entry_scene();
        if entry_scene.spec.steps.is_empty() {
            return Ok(Some((sop.spec.entry_scene.clone(), None)));
        }
        let entry = entry_scene.spec.entry;
        let step = entry_scene
            .spec
            .steps
            .iter()
            .find(|s| s.id == entry)
            .cloned()
            .ok_or_else(|| format!("scene `{}` 的 entry 不存在", sop.spec.entry_scene))?;
        Ok(Some((sop.spec.entry_scene.clone(), Some(step))))
    }

    /// 会话开局：进入入口场景并**把流程跑起来**。
    ///
    /// `create_session` 只写下了 `sessions.step_id` 这个座标 —— 入口若是
    /// `send_command` / `tool_call` 就永远停在那儿，没人驱动它。
    pub async fn start(&self) -> Result<(), String> {
        let Some(sop) = self.sop() else {
            return Ok(());
        };
        let scene = sop.spec.entry_scene.clone();
        self.enter_with_stack(&scene, vec![scene.clone()], "start")
            .await
    }

    /// 场景栈操作的**唯一入口**。
    ///
    /// `scene` 只有 `Pop` 不需要（目标是栈里下一层）；其余三种必须给。
    pub async fn scene_op(&self, op: SceneOp, scene: Option<&str>) -> Result<(), String> {
        self.ensure_scene_stack().await;
        let mut stack = self.scene_stack();
        let old_top = stack.last().cloned();
        let linked_scene: Option<String> =
            matches!(op, SceneOp::Push | SceneOp::Replace | SceneOp::Reset)
                .then(|| trim_opt(scene))
                .flatten()
                .map(str::to_string);
        let scene = match op {
            SceneOp::Pop => {
                if stack.len() <= 1 {
                    return Err("场景栈已在栈底，不能再弹出".to_string());
                }
                stack.pop();
                stack.last().cloned().ok_or("场景栈为空")?
            }
            SceneOp::PopTo => {
                let s = require_str( scene, format!("`{}` 必须带 scene", op.name()))?;
                let pos = stack
                    .iter()
                    .rposition(|x| x == s)
                    .ok_or_else(|| format!("场景 `{s}` 不在栈里，不能弹到它"))?;
                if pos == stack.len() - 1 {
                    return Err(format!("场景 `{s}` 已经是栈顶"));
                }
                stack.truncate(pos + 1);
                s.to_string()
            }
            _ => {
                let s = require_str( scene, format!("`{}` 必须带 scene", op.name()),)?;
                // `inherit_only` 的场景只能被 `extends` 继承，不能入栈。
                if let Some(sop) = self.sop() {
                    if sop.scene(s).is_some_and(|sc| sc.spec.inherit_only) {
                        return Err(format!( "场景 `{s}` 只允许用于继承，不能入栈（{}）", op.name()));
                    }
                }
                match op {
                    SceneOp::Push => stack.push(s.to_string()),
                    // 空栈时 replace 等价于 push（没有可替换的栈顶）
                    SceneOp::Replace => match stack.last_mut() {
                        Some(top) => *top = s.to_string(),
                        None => stack.push(s.to_string()),
                    },
                    SceneOp::Reset => stack = vec![s.to_string()],
                    SceneOp::Pop | SceneOp::PopTo => unreachable!(),
                }
                s.to_string()
            }
        };
        // 进新场景前，给当前节点补一条指向它的跨场景出口（Pop / PopTo 不补）。
        // 只在确实换了场景时补：旧栈顶 == 新场景就不用（比如重复 push 同一场景）。
        if let Some(target) = linked_scene.as_deref() {
            if old_top.as_deref() != Some(target) {
                self.link_current_to_scene(target, op.name()).await;
            }
        }
        self.enter_with_stack(&scene, stack, op.name()).await
    }

    /// 给当前所在节点补一条指向 `target` 场景的跨场景出口，带上产生它的
    /// 栈操作名（下次点这张卡片走过去时按 op 重放栈）。
    ///
    /// 失败**不阻断**切场景：连线只是让流程图能连上，掉线不影响运行。
    async fn link_current_to_scene(&self, target: &str, op: &str) {
        let Ok(Some((from_scene, Some(cur)))) = self.current().await else {
            return;
        };
        if from_scene == target {
            return;
        }
        let Some(sop_name) = self.sop_name.read().unwrap().clone() else {
            return;
        };
        if let Err(e) = self
            .app()
            .sops
            .link_to_scene(&sop_name, cur.id, target, Some(op))
        {
            eprintln!("⚠️ 写跨场景连线失败（不影响切场景）: {e}");
        }
    }

    /// 栈为空时从最后一条 scene 记录的快照重建；场景已删则过滤，空则用入口场景。
    async fn ensure_scene_stack(&self) {
        if !self.scene_stack().is_empty() {
            return;
        }
        let Some(sop) = self.sop() else {
            return;
        };
        let branch = self.branch().await;
        let restored = match message::last_scene_stack(
            &self.app().sea_db,
            self.session_id,
            branch,
        )
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("⚠️ 读 scene 栈快照失败（退回入口场景）: {e}");
                    None
                }
            };
        let stack: Vec<String> = restored
            .unwrap_or_default()
            .into_iter()
            .filter(|s| sop.scene(s).is_some())
            .collect();
        let stack = if stack.is_empty() {
            vec![sop.spec.entry_scene.clone()]
        } else {
            stack
        };
        self.set_scene_stack(stack);
    }

    /// 四个栈操作的公共部分：写 scene 记录、落位置、写栈、播报 `flow.get_scene`、推进。
    async fn enter_with_stack(
        &self,
        scene: &str,
        stack: Vec<String>,
        op: &str,
    ) -> Result<(), String> {
        let Some(sop) = self.sop() else {
            return Err("当前会话没有绑定 SOP".to_string());
        };
        let Some(loaded) = sop.scene(scene) else {
            return Err(format!("scene 不存在: {scene}"));
        };
        let entry = if loaded.spec.steps.is_empty() {
            // 空场景：没有节点可落。位置写成 nil，只切 scene。
            Uuid::nil()
        } else {
            let entry = loaded.spec.entry;
            if loaded.spec.steps.iter().all(|s| s.id != entry) {
                return Err(format!("scene `{scene}` 的 entry 不存在"));
            }
            entry
        };

        let title = loaded
            .spec
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| scene.to_string());
        let msg = message::create_scene(
            &self.app().sea_db,
            self.session_id,
            entry,
            &title,
            scene,
            op,
            &stack,
        )
        .await
        .map_err(|e| format!("写 scene 记录失败: {e}"))?;
        let _ = self.app().user_message_tx.send(crate::UserMessageNotice {
            session_id: self.session_id,
            message: serde_json::to_value(&msg).unwrap_or(serde_json::Value::Null),
        });

        self.commit_position(entry).await?;

        // 切完场景：把整个栈记下来（栈顶 = 当前），并把能力摊开给模型看 —— 能力只影响
        // **放行**，不进系统提示词；不主动播一次，模型就不知道自己换了场景，
        // 会白解释一通，或者把需确认的当成免确认直接发出去。
        self.set_scene_stack(stack);
        if let Err(e) = crate::flow::executor::call_tool_once(
            &self.app(),
            self.session_id,
            None,
            "flow.get_scene",
            serde_json::json!({}),
        )
        .await
        {
            // 失败**不阻断流程**：这只是一条信息公告，场景已经切成功了。
            eprintln!("⚠️ 切换场景后播报 flow.get_scene 失败（不影响流程推进）: {e}");
        }

        self.drive(None).await
    }

    /// 用户在 `user_talk` 的退出卡片里选一个目标。
    ///
    /// `entry` 是那条出口的 `Next`：它有 `op`（`push` / `replace` / `reset`）
    /// 就按这个操作把栈重放一遍（目标 = `target.scene`），否则不动栈。
    /// 栈不存盘，现场按当前 SOP 推导。
    pub async fn choose_next(&self, target: ResolvedNext, entry: Option<&Next>) -> Result<(), String> {
        let Some(sop) = self.sop() else {
            return Err("当前会话没有绑定 SOP".to_string());
        };
        let Some(scene) = sop.scene(&target.scene) else {
            return Err(format!("scene 不存在: {}", target.scene));
        };
        if scene.spec.steps.iter().all(|s| s.id != target.node) {
            return Err(format!("目标节点不存在: {}", target.node));
        }
        self.commit_position(target.node).await?;
        // 按出口记下的 op 重放栈：(push / replace / reset, target.scene)。
        let op = entry.and_then(|n| parse_op(n.op.as_deref()));
        if let Some(op) = op {
            self.ensure_scene_stack().await;
            let mut stack = self.scene_stack();
            match op {
                SceneOp::Push => stack.push(target.scene.clone()),
                SceneOp::Replace => match stack.last_mut() {
                    Some(top) => *top = target.scene.clone(),
                    None => stack.push(target.scene.clone()),
                },
                SceneOp::Reset => stack = vec![target.scene.clone()],
                _ => {}
            }
            self.set_scene_stack(stack);
        }
        self.drive(None).await
    }

    /// 用户在 `send_command(attach_input)` 停点上提交一句话。
    pub async fn submit_input(&self, text: String) -> Result<(), String> {
        let Some((_, Some(cur))) = self.current().await? else {
            return Err("流程没有当前位置".to_string());
        };
        if !wants_input(&cur) {
            return Err("当前节点不需要用户输入".to_string());
        }
        let text = text.trim();
        if text.is_empty() {
            return Err("输入不能为空".to_string());
        }
        self.drive(Some(text.to_string())).await
    }

    async fn broadcast(&self, scene: &str, step: &StepNode, sop: &LoadedSop) {
        // 场景栈不在这里写：`enter_with_stack` 已经按 op 写好整条栈。
        // （这里以前调 `set_scene` 把栈重置成 [scene] —— push 之后栈就塌成一层，
        //  表现成「push 变成了 replace」。）
        let choices = step_choices(scene, step, sop);
        self.emit_state(true, Some(scene), Some(step), None, choices);
    }

    /// 从当前位置一路推到 `user_talk` / `attach_input` / 无下游。
    pub async fn drive(&self, mut input: Option<String>) -> Result<(), String> {
        loop {
            let Some((scene_name, step)) = self.current().await? else {
                return Err("流程没有当前位置".to_string());
            };
            let Some(sop) = self.sop() else {
                return Err("会话没有绑定 SOP".to_string());
            };
            let Some(step) = step else {
                // 空场景：没有节点可执行，停在这。
                self.emit_state(true, Some(&scene_name), None, None, Vec::new());
                return Ok(());
            };
            let entry_map = entry_by_scene(&sop);

            if step.r#type == StepType::UserTalk {
                self.broadcast(&scene_name, &step, &sop).await;
                return Ok(());
            }

            let step_input = match (wants_input(&step), input.take()) {
                (true, Some(text)) => serde_json::json!({ "input": text }),
                (true, None) => {
                    self.broadcast(&scene_name, &step, &sop).await;
                    return Ok(());
                }
                (false, _) => serde_json::Value::Null,
            };

            let Some(ex) = self.app().executor_registry.get(step.r#type) else {
                return Err(format!("没有注册执行器: {:?}", step.r#type));
            };
            let nexts = ex
                .execute(&self.app(), self.session_id, &scene_name, &step, &step_input)
                .await?;

            let Some(first) = nexts.first() else {
                self.emit_state(false, None, None, None, Vec::new());
                return Ok(());
            };
            let Some(resolved) = ResolvedNext::resolve(first, &scene_name, &entry_map) else {
                return Err("连线目标无法解析".to_string());
            };

            self.commit_position(resolved.node).await?;

            self.emit_state( true, Some(&resolved.scene), None, Some(resolved.node), Vec::new());
        }
    }
}
