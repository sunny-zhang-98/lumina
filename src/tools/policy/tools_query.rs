//! `policy.list_tools`：让 AI 查「现在有哪些工具可用」。
//!
//! 工具名会随插件上下线变化（客户端插件 `host` 连着才有 `fs.*` 等），
//! AI 光靠系统提示里的静态清单会过时。这个工具直接读注册表，拿的是**当下**的真相。

use super::PolicyCtx;
use crate::tools::{Tool, ToolDef, ToolTpl};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::LazyLock;

fn def() -> ToolDef {
    ToolDef {
        name: "policy.list_tools".into(),
        chinese_name: "列出工具".into(),
        group: "策略.管理".into(),
        description: "列出当前**已注册**的全部工具（内部名、中文名、分组、描述）。\
写策略前先查这里：策略的 tool 字段必须填这里出现的工具名，否则永不生效。\
插件离线时它的工具不会出现在结果里。".into(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "group": {
                    "type": "string",
                    "description": "可选，按分组前缀过滤，如 \"文件\" 或 \"文件.读\"。省略则返回全部。"
                }
            }
        }),
        tpl: ToolTpl {
            args: Some(
                r#"<div style="display:flex;align-items:center;gap:8px;font-size:.8rem"><span style="color:var(--ds-text-dim)">查询已注册工具</span></div>"#
                    .into(),
            ),
            ..Default::default()
        },
    }
}

pub struct ListTools(pub(crate) PolicyCtx);

#[async_trait]
impl Tool for ListTools {
    fn def(&self) -> &ToolDef {
        static D: LazyLock<ToolDef> = LazyLock::new(def);
        &D
    }

    async fn execute(&self, input: Value) -> Result<String, String> {
        let filter = input
            .get("group")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let names = self.0.registry.all_names();
        if names.is_empty() {
            return Ok("当前没有任何已注册工具。".into());
        }
        let mut out = String::new();
        let mut n = 0;
        for name in names {
            let Some(tool) = self.0.registry.get(&name) else {
                continue;
            };
            let d = tool.def();
            if !filter.is_empty() && !d.group.starts_with(&filter) {
                continue;
            }
            n += 1;
            out.push_str(&format!(
                "- {}  （{}）分组={} \n  {}\n",
                d.name, d.chinese_name, d.group, d.description
            ));
        }
        if n == 0 {
            return Ok(format!("分组前缀 `{filter}` 下没有工具。"));
        }
        Ok(format!("共 {n} 个工具：\n{out}"))
    }
}
