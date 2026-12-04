//! `tool.request`：申请把某个工具加进**本角色**的白名单（永久）。
//!
//! 与 `tool.invoke` 的分工：`invoke` 是「这一次能不能做」，`request` 是
//! 「以后能不能直接看见这个工具」。后者改的是角色数据，所以必须走审批 ——
//! 模型不该能自己给自己扩权。
//!
//! 落地方式留待下一步（需要角色白名单的读写 + 审批结果回写），当前先在
//! 这里把工具定义立住，调用时给出明确提示。

use crate::tools::{Tool, ToolContext, ToolDef, ToolOutcome};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "tool.request".into(),
        chinese_name: "申请添加工具".into(),
        group: "元.工具".into(),
        description: "申请把某个工具加入当前角色的工具列表（永久生效）。\
需要用户确认。适用场景：你发现手头的工具做不了这件事，而 tool.list 里有更合适的。"
            .into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "工具名，与 tool.list 列出的写法一致（下划线），如 fs_read_file"
                },
                "reason": {
                    "type": "string",
                    "description": "为什么要加它 —— 用户靠这句话判断要不要同意"
                }
            },
            "required": ["name", "reason"]
        }),
        params_html: String::new(),
        params_text: String::new(),
        result_html: String::new(),
    }
}

pub struct ToolRequest {
    pub sea_db: sea_orm::DatabaseConnection,
}

#[async_trait]
impl Tool for ToolRequest {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let _ = &self.sea_db;
        let name = input
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            return Err("缺少 name 参数".into());
        }
        Err(format!(
            "tool.request 尚未接入审批流（目标工具 `{name}`）。请先把这件事告诉用户。"
        ))
    }

    async fn execute_with(&self, input: Value, ctx: &ToolContext) -> Result<ToolOutcome, String> {
        // 至少先校验这个工具真的存在 —— 申请一个不存在的东西没有意义
        let name = input
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !name.is_empty() && ctx.registry.lookup_by_api_name(name).is_none() {
            return Ok(ToolOutcome::text(format!(
                "没有名为 `{name}` 的工具，无法申请。"
            )));
        }
        self.execute(input).await.map(ToolOutcome::text)
    }
}
