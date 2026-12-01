//! `tool.invoke`：执行另一个工具。
//!
//! 这是**路径 B** 的入口：内层工具不走角色白名单 + 角色策略链，
//! 走的是工作模式的放行策略。为什么单独一条路径：
//!
//! - 角色白名单回答的是「模型直接看得见哪些工具」。
//! - 元工具一旦暴露，模型就能触达白名单外的工具，需要另一套「此刻允许它做什么」
//!   的规则 —— 那正是工作模式。
//!
//! 两条路径互不叠加：内层工具**不**再过一遍角色策略链（否则同一件事被两套规则
//! 管着，出错时根本说不清是谁拦的）。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome, ToolRunner};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.invoke".into(),
        chinese_name: "执行工具".into(),
        group: "元.工具".into(),
        description: "执行一个工具。参数用 tool.detail 查到的 schema 构造。\
目标工具是否放行由当前工作模式决定；被拒绝时不要换别的工具绕过，把原因告诉用户。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "工具内部名，带点，如 fs.read_file"
                },
                "params": {
                    "type": "object",
                    "description": "该工具的参数对象，直接作为它的输入"
                }
            },
            "required": ["name"]
        }),
        params_html: String::new(),
        params_text: String::new(),
        result_html: String::new(),
    }
}

pub struct ToolInvoke;

#[async_trait]
impl Tool for ToolInvoke {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("tool.invoke 需要执行者上下文，请通过 agent loop 调用".into())
    }

    async fn execute_with(
        &self,
        input: Value,
        _ctx: &ToolContext,
        runner: &(dyn ToolRunner),
    ) -> Result<ToolOutcome, String> {
        let name = input.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            return Err("缺少 name 参数".into());
        }
        // 自己调自己会让「一层审批」变成无限套娃：每层都要审批，而内层工具的
        // tool_use_id 只能复用外层那一个，落库会串。直接拒掉。
        if name == "tool.invoke" {
            return Err("tool.invoke 不能调用自己".into());
        }
        let params = input
            .get("params")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));

        match runner.invoke(name, params).await {
            // 原样往上交：`content` 进模型上下文，`render` / `display_name`
            // 让前端把这张卡按内层工具渲染。压成字符串的话，插件的自定义
            // 视图和结果模板就全丢了，用户只看到一坨文字。
            Ok(outcome) => Ok(outcome),
            // **必须走 `Err`**：走 `Ok` 会被外层当成执行成功，`is_error` 变
            // `false`，卡片显示「已确认」—— 一次拒绝被记成成功，用户无从察觉。
            // 内层工具名不用塞进这里：外层从 `tool.invoke` 的入参 `name` 就能拿到。
            Err(e) => Err(e),
        }
    }
}
