//! `default.tool_calls`：查某个工具在历史对话里的真实调用参数。
//!
//! 用途：参考真实参数长什么样，或挑几条当测试输入。
//! 数据来自 `messages` 表里的 tool_use block，按时间从新到旧，最多 30 条。

use crate::tools::{Tool, ToolDef, ToolTpl};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

/// 一次最多回多少条，避免把上下文撑爆。
const LIMIT: u64 = 30;

fn def() -> ToolDef {
    ToolDef {
        name: "default.tool_calls".into(),
        chinese_name: "查历史调用参数".into(),
        group: "通用.查询".into(),
        description: "查某个工具在历史对话里被调用时的真实参数，按时间从新到旧，最多 30 条。\
tool 填内部名（如 fs.run_command）。用于参考真实参数长什么样，或挑几条当测试输入。\
返回每条带时间戳和所属会话 id。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "description": "工具内部名，带点，如 fs.run_command、fs.read_file"
                }
            },
            "required": ["tool"]
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">查询</span><span>{{ tool }}</span><span style="color:var(--ds-text-dim)">的历史调用参数</span></div>"#
                    .into(),
            ),
            args_label: Some("查询 {{ tool }} 的历史调用参数".into()),
            ..Default::default()
        },
        resources: Vec::new(),
        write: false,
    }
}

pub struct HistoryToolCalls {
    pub sea_db: sea_orm::DatabaseConnection,
}

#[async_trait]
impl Tool for HistoryToolCalls {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let tool = input
            .get("tool")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if tool.is_empty() {
            return Err("缺少 tool 参数".into());
        }
        let rows = crate::repositories::message::recent_tool_calls(&self.sea_db, tool, LIMIT)
            .await
            .map_err(|e| e.to_string())?;
        if rows.is_empty() {
            return Ok(format!("没有找到 `{tool}` 的历史调用记录。"));
        }
        let mut out = format!("`{tool}` 最近 {} 条调用参数（新 → 旧）：\n", rows.len());
        for r in rows {
            let params = serde_json::to_string(&r.params).unwrap_or_default();
            out.push_str(&format!(
                "- {} | 会话 {} | {}\n",
                r.created_at.format("%Y-%m-%d %H:%M:%S"),
                r.session_id,
                params
            ));
        }
        Ok(out)
    }
}
