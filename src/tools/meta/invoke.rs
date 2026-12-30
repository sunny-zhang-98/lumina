//! `tool.invoke`：执行另一个工具。
//!
//! 展开成功的话，内层调用在 `loop` 入口就变成一次普通调用，照常走白名单 +
//! 策略链；走到这里说明**没展开成功**（缺 `name` / 名字查不到），由校验报错。
//!
//! 两条路径的放行表都来自按当前 scene 合并的 `sop_config`。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.invoke".into(),
        chinese_name: "执行工具".into(),
        group: "元.工具".into(),
        description: "执行一个工具。参数用 tool.detail 查到的 schema 构造。\
目标工具是否放行由当前场景决定；被拒绝时不要换别的工具绕过，把原因告诉用户。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "工具名，与 tool.list 列出的写法一致（下划线），如 fs_read_file"
                },
                "params": {
                    "type": "object",
                    "description": "该工具的参数对象，直接作为它的输入"
                }
            },
            "required": ["name"]
        }),
        tpl: Default::default(),
        resources: Vec::new(),
        write: false,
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
        Err("tool.invoke 需要会话上下文，请通过 agent loop 调用".into())
    }

    /// **不该被走到**：`loop` 已在落库前把每个 `tool.invoke` 展开成内层工具的
    /// 普通调用，执行段拿到的是内层工具本身。走到这里说明展开漏了 ——
    /// 与其模拟一遍执行（那会绕开审批），不如直接报错。
    async fn execute_with(&self, input: Value, _ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let name = input
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        Err(format!(
            "tool.invoke 应在 agent loop 入口展开为普通调用，不应被直接执行（目标 `{name}`）"
        ))
    }
}
