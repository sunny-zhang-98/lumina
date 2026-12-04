//! `tool.detail`：查一个工具的完整定义（含参数 schema）。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.detail".into(),
        chinese_name: "查询工具详情".into(),
        group: "元.工具".into(),
        description: "查一个工具的完整参数定义（JSON Schema）。\
先用 tool.list 找到名字，再用这个看它要什么参数。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "工具名，用 tool.list 里列出的写法（下划线，如 fs_read_file）"
                }
            },
            "required": ["name"]
        }),
        params_html: String::new(),
        params_text: String::new(),
        result_html: String::new(),
    }
}

pub struct ToolDetail;

#[async_trait]
impl Tool for ToolDetail {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, _input: Value) -> Result<String, String> {
        Err("tool.detail 需要执行者上下文，请通过 agent loop 调用".into())
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        let name = input
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            return Err("缺少 name 参数".into());
        }
        match ctx.registry.lookup_by_api_name(name) {
            Some(t) => {
                let d = t.def();
                let v = serde_json::json!({
                    "name": crate::tools::to_api_name(&d.name),
                    "chinese_name": d.chinese_name,
                    "description": d.description,
                    "parameters": d.parameters,
                });
                Ok(ToolOutcome::text(
                    serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()),
                ))
            }
            None => Ok(ToolOutcome::text(format!(
                "没有名为 `{name}` 的工具。用 tool.list 看看有哪些。"
            ))),
        }
    }
}
