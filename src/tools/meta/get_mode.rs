//! `flow.get_mode`：报告当前工作模式，以及每个工具在这个模式下是免确认还是需确认。
//!
//! 为什么需要它：工作模式只影响**放行**，不进系统提示词 —— 模型看不到自己处在
//! 什么模式下，于是会出现「明明某个工具免确认，还是先解释一大堆再调用」，或者
//! 反过来「以为是免确认，直接就把危险操作发出去了」。
//!
//! 两种触发方式：
//! - 流程里的 `switch_mode` 节点切完之后，主动播一条调用对（见
//!   `flow::executor::SwitchModeExecutor`）；
//! - 模型自己随时调。
//!
//! 数据全部来自 `ToolContext.mode`，**不读库、不查 SOP 文件** —— 元工具只报
//! 「本轮真正生效的那份」，不重新推导一遍策略（那样两边算出来不一致时，
//! 模型会被自己看到的假象误导）。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "flow.get_mode".into(),
        chinese_name: "查询当前工作模式".into(),
        group: "元.工具".into(),
        description: "查当前工作模式：模式名、哪些工具免确认、哪些需要用户点头、\
哪些未授权。流程切换模式后会自动调用一次，其余时候也可以随时主动查。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {}
        }),
        params_html: String::new(),
        params_text: String::new(),
        result_html: String::new(),
    }
}

pub struct FlowGetMode;

#[async_trait]
impl Tool for FlowGetMode {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    /// 裸执行拿不到 `ToolContext`，也就拿不到模式 —— 明确报错，
    /// 好过回一句「当前没有模式」让模型以为真的没配。
    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("flow.get_mode 需要执行者上下文，请通过 agent loop 调用".into())
    }

    async fn execute_with(&self, _input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let Some(mode) = ctx.mode() else {
            return Ok(ToolOutcome::text(
                "当前会话没有工作模式：除角色直接授权的工具外，其余工具一律不可用。".to_string(),
            ));
        };

        let name = if mode.name.trim().is_empty() {
            "（未命名）"
        } else {
            mode.name.as_str()
        };

        // 报给模型的一律是 **API 名**（下划线），和 `tool.list` / `tool_use` 一致；
        // 表里的 key 是内部名（带点），只在内部查表用，不往外抛。
        let mut auto: Vec<String> = Vec::new();
        let mut ask: Vec<String> = Vec::new();
        for (tool, is_auto) in &mode.tool_auto_run {
            let api = crate::tools::to_api_name(tool);
            if *is_auto {
                auto.push(api);
            } else {
                ask.push(api);
            }
        }
        // 名字排序：同一份模式每次报出来的顺序必须一致，否则模型会把它
        // 当成「变了」，白花一轮去重新理解。
        auto.sort_unstable();
        ask.sort_unstable();

        let mut out = format!("当前模式：{name}\n");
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

        // 危险策略是**全局的**、不归某个模式 —— 但要报，因为它才是真正会让
        // 免确认工具被拦下来的那层，不说清楚模型会以为「免确认 = 一定放行」。
        let mut danger_tools: Vec<String> = mode
            .global_danger
            .iter()
            .map(|p| crate::tools::to_api_name(&p.tool))
            .filter(|t| !t.is_empty())
            .collect();
        danger_tools.sort_unstable();
        danger_tools.dedup();
        if !danger_tools.is_empty() {
            out.push_str(&format!(
                "危险策略覆盖：{}（命中会强制转人工确认）\n",
                danger_tools.join("、")
            ));
        }

        out.push_str(
            "说明：不在上面两张表里的工具，本模式下未授权，调用会被拒绝。\
免确认只表示不用用户点头，命中危险策略仍会转人工。",
        );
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
    use crate::models::agent_types::ModeConfig;

    fn ctx_with(mode: Option<ModeConfig>) -> ToolContext {
        let live = std::sync::Arc::new(crate::agent::hub::SessionLive::default());
        live.set_mode(mode);
        ToolContext::new(
            "s".to_string(),
            "t".to_string(),
            live,
            Default::default(),
            Default::default(),
            Default::default(),
            false,
        )
    }

    /// 没有模式时要明说「没有」，不能含糊成空字符串。
    #[tokio::test]
    async fn reports_absent_mode() {
        let out = FlowGetMode
            .execute_with(serde_json::json!({}), &ctx_with(None))
            .await
            .unwrap();
        assert!(
            out.content.contains("没有工作模式"),
            "实际: {}",
            out.content
        );
    }

    /// 三张表都要出现：免确认 / 需确认 / 未授权说明。
    #[tokio::test]
    async fn splits_auto_and_ask() {
        let mut mode = ModeConfig {
            name: "只读".into(),
            ..Default::default()
        };
        mode.tool_auto_run.insert("fs.list_dir".into(), true);
        mode.tool_auto_run.insert("fs.read_file".into(), true);
        mode.tool_auto_run.insert("fs.run_command".into(), false);

        let out = FlowGetMode
            .execute_with(serde_json::json!({}), &ctx_with(Some(mode)))
            .await
            .unwrap();
        assert!(out.content.contains("当前模式：只读"), "{}", out.content);
        // 排序后在报错里也是这个顺序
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

    /// 危险策略要单独报 —— 「免确认」不等于「一定放行」，这句话不说清楚，
    /// 模型会把免确认理解成可以随便调。
    #[tokio::test]
    async fn mentions_danger_coverage() {
        let mut mode = ModeConfig {
            name: "宽松".into(),
            ..Default::default()
        };
        mode.tool_auto_run.insert("fs.run_command".into(), true);
        mode.global_danger.push(crate::agent::policy::Policy {
            name: "rm".into(),
            tool: "fs.run_command".into(),
            kind: "danger".into(),
            script: "function check(p) return 'safe' end".into(),
        });

        let out = FlowGetMode
            .execute_with(serde_json::json!({}), &ctx_with(Some(mode)))
            .await
            .unwrap();
        assert!(
            out.content.contains("危险策略覆盖：fs_run_command"),
            "{}",
            out.content
        );
        assert!(
            out.content.contains("命中会强制转人工确认"),
            "{}",
            out.content
        );
    }

    /// 报给模型的是 API 名（下划线），不是内部名（带点）—— 模型拿内部名去
    /// `tool_use` 会直接查不到工具。
    #[tokio::test]
    async fn reports_api_names() {
        let mut mode = ModeConfig {
            name: "只读".into(),
            ..Default::default()
        };
        mode.tool_auto_run.insert("gitlab.create_issue".into(), true);
        mode.tool_auto_run.insert("fs.read_file".into(), false);
        mode.global_danger.push(crate::agent::policy::Policy {
            name: "rm".into(),
            tool: "fs.run_command".into(),
            kind: "danger".into(),
            script: "function check(p) return 'safe' end".into(),
        });

        let out = FlowGetMode
            .execute_with(serde_json::json!({}), &ctx_with(Some(mode)))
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
            out.content.contains("危险策略覆盖：fs_run_command"),
            "{}",
            out.content
        );
        assert!(!out.content.contains('.'), "不应出现内部名: {}", out.content);
    }

    /// 模式名空着（YAML 里漏写）时给占位，不要报出一行「当前模式：」。
    #[tokio::test]
    async fn empty_name_gets_placeholder() {
        let mode = ModeConfig::default();
        let out = FlowGetMode
            .execute_with(serde_json::json!({}), &ctx_with(Some(mode)))
            .await
            .unwrap();
        assert!(
            out.content.contains("当前模式：（未命名）"),
            "{}",
            out.content
        );
    }
}
