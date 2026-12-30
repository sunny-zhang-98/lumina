//! `flow.get_scene`：报告当前所在场景，以及这个场景下每个工具是免确认还是需确认。
//!
//! 为什么需要它：场景能力只影响**放行**，不进系统提示词 —— 模型看不到自己处在
//! 什么场景下，于是会出现「明明某个工具免确认，还是先解释一大堆再调用」，或者
//! 反过来「以为是免确认，直接就把危险操作发出去了」。
//!
//! 两种触发方式：
//! - 流程 `scene_op` 切完场景后，主动播一条调用对（见 `FlowEngine::scene_op`）；
//! - 模型自己随时调。
//!
//! 数据来自 `ToolContext`：场景名取 `SessionLive.scene`，能力表取本轮裁决用的
//! `whitelist`（就是 `sop_config` 按 scene 现算的那份），**不重新推导一遍策略**——
//! 那样两边算出来不一致时，模型会被自己看到的假象误导。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "flow.get_scene".into(),
        chinese_name: "查询当前场景能力".into(),
        group: "元.工具".into(),
        description: "查当前所在场景：场景名、哪些工具免确认、哪些需要用户点头、\
哪些未授权。流程切场景后会自动调用一次，其余时候也可以随时主动查。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {}
        }),
        tpl: Default::default(),
        resources: Vec::new(),
        write: false,
    }
}

pub struct FlowGetScene;

#[async_trait]
impl Tool for FlowGetScene {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("flow.get_scene 需要执行者上下文，请通过 agent loop 调用".into())
    }

    async fn execute_with(&self, _input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let stack = ctx.scene_stack();
        let Some(scene) = stack.last().cloned() else {
            return Ok(ToolOutcome::text(
                "当前会话没有所在场景：除直接授权的工具外，其余工具一律不可用。".to_string(),
            ));
        };

        // 报给模型的一律是 **API 名**（下划线），和 `tool.list` / `tool_use` 一致。
        let mut auto: Vec<String> = Vec::new();
        let mut ask: Vec<String> = Vec::new();
        for (tool, is_auto) in &ctx.whitelist {
            let api = crate::tools::to_api_name(tool);
            if *is_auto {
                auto.push(api);
            } else {
                ask.push(api);
            }
        }
        // 名字排序：同一份场景每次报出来的顺序必须一致，否则模型会把它
        // 当成「变了」，白花一轮去重新理解。
        auto.sort_unstable();
        ask.sort_unstable();

        let mut out = format!("当前场景：{scene}\n");
        if stack.len() > 1 {
            out.push_str(&format!("场景栈（底 → 顶）：{}\n", stack.join(" ← ")));
        }
        out.push_str(&format!(
            "免确认（{} 个）：{}\n",
            auto.len(),
            join_or_none(&auto)
        ));
        out.push_str(&format!(
            "需确认（{} 个）：{}\n",
            ask.len(),
            join_or_none(&ask)
        ));
        out.push_str(
            "说明：不在上面两张表里的工具，本场景未授权，调用会被拒绝。\
免确认只表示不用用户点头，命中危险策略仍会转人工。",
        );

        // 场景 persona（人物设定）不拼进系统提示词，由这里交给模型。
        let persona: Option<String> = ctx
            .live
            .sop_name
            .read()
            .unwrap()
            .clone()
            .and_then(|n| ctx.sops.as_ref()?.get(&n))
            .and_then(|sop| {
                sop.scene(&scene)
                    .and_then(|s| s.spec.persona.clone())
                    .map(|p| p.layout)
            })
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        if let Some(persona) = persona {
            out.push_str("\n\n【本场景人格】\n");
            out.push_str(&persona);
        }

        Ok(ToolOutcome::text(out))
    }
}

/// 逗号连接；空表给一个明确的占位，别留一行空白让人以为是漏了。
fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "（无）".to_string()
    } else {
        items.join("、")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn ctx_with(scene: Option<&str>, whitelist: HashMap<String, bool>) -> ToolContext {
        let live = std::sync::Arc::new(crate::agent::hub::SessionLive::default());
        live.set_scene(scene.map(str::to_string));
        ToolContext::new(
            "s".to_string(),
            "t".to_string(),
            live,
            Default::default(),
            Default::default(),
            whitelist,
            false,
        )
    }

    /// 没有场景时要明说「没有」，不能含糊成空字符串。
    #[tokio::test]
    async fn reports_absent_scene() {
        let out = FlowGetScene
            .execute_with(serde_json::json!({}), &ctx_with(None, HashMap::new()))
            .await
            .unwrap();
        assert!(
            out.content.contains("没有所在场景"),
            "实际: {}",
            out.content
        );
    }

    /// 三张表都要出现：免确认 / 需确认 / 未授权说明。
    #[tokio::test]
    async fn splits_auto_and_ask() {
        let mut wl = HashMap::new();
        wl.insert("fs.list_dir".to_string(), true);
        wl.insert("fs.read_file".to_string(), true);
        wl.insert("fs.run_command".to_string(), false);

        let out = FlowGetScene
            .execute_with(serde_json::json!({}), &ctx_with(Some("编码"), wl))
            .await
            .unwrap();
        assert!(out.content.contains("当前场景：编码"), "{}", out.content);
        assert!(
            out.content.contains("fs_list_dir、fs_read_file"),
            "{}",
            out.content
        );
        assert!(
            out.content.contains("需确认（1 个）：fs_run_command"),
            "{}",
            out.content
        );
        assert!(out.content.contains("未授权"), "{}", out.content);
    }

    /// 报给模型的是 API 名（下划线），不是内部名（带点）—— 模型拿内部名去
    /// `tool_use` 会直接查不到工具。
    #[tokio::test]
    async fn reports_api_names() {
        let mut wl = HashMap::new();
        wl.insert("gitlab.create_issue".to_string(), true);
        wl.insert("fs.read_file".to_string(), false);

        let out = FlowGetScene
            .execute_with(serde_json::json!({}), &ctx_with(Some("只读"), wl))
            .await
            .unwrap();
        assert!(
            out.content.contains("免确认（1 个）：gitlab_create_issue"),
            "{}",
            out.content
        );
        assert!(
            out.content.contains("需确认（1 个）：fs_read_file"),
            "{}",
            out.content
        );
        assert!(
            !out.content.contains('.'),
            "不应出现内部名: {}",
            out.content
        );
    }
}
